using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using System.Threading.Channels;
using System.Threading.Tasks;
using Microsoft.Extensions.Hosting;
using Microsoft.Extensions.Logging;
using Shoko.Abstractions.Config;
using Shoko.Abstractions.Connectivity.Services;
using Shoko.Abstractions.Connectivity.Suspensions;
using Shoko.Abstractions.Core.Services;
using Shoko.Abstractions.Metadata.Anidb;
using Shoko.Abstractions.Metadata.Anidb.Enums;
using Shoko.Abstractions.Metadata.Anidb.Services;
using Shoko.Abstractions.Metadata;
using Shoko.Abstractions.Metadata.Enums;
using Shoko.Abstractions.Metadata.Events;
using Shoko.Abstractions.Metadata.Services;
using Shoko.Abstractions.Metadata.Shoko;
using Sonoko.Plugin.Core;

namespace Sonoko.Plugin.Shoko;

/// <summary>What started a walk, for the log and the page.</summary>
public enum WalkTrigger
{
    /// <summary>A series was added to the collection.</summary>
    Import,

    /// <summary>Shoko refreshed an anime in the collection from AniDB.</summary>
    Refresh,

    /// <summary>An anime the plugin asked for arrived; the walk continues from it.</summary>
    Arrival,

    /// <summary><c>POST /fetch</c> from Sonoko.</summary>
    Fetch,

    /// <summary>The backfill action.</summary>
    Backfill,
}

/// <summary>One walk, as the page lists it.</summary>
/// <param name="At">When (UTC).</param>
/// <param name="Trigger">What started it.</param>
/// <param name="Aid">Where it started.</param>
/// <param name="Title">That anime's title.</param>
/// <param name="DryRun">Whether nothing was queued on purpose.</param>
/// <param name="Queued">Anime handed to Shoko (or that would have been, in a dry run).</param>
/// <param name="Deferred">Anime held back while AniDB is suspended.</param>
/// <param name="AlreadyCached">Anime Shoko had, fresh.</param>
/// <param name="AlreadyRequested">Anime asked for recently.</param>
/// <param name="OverLimit">Anime left out by <c>max_per_import</c>.</param>
/// <param name="Followed">Followed edges by type.</param>
/// <param name="Skipped">Skipped edges by type.</param>
public sealed record WalkRecord(
    DateTime At,
    WalkTrigger Trigger,
    int Aid,
    string? Title,
    bool DryRun,
    IReadOnlyList<int> Queued,
    IReadOnlyList<int> Deferred,
    int AlreadyCached,
    int AlreadyRequested,
    IReadOnlyList<int> OverLimit,
    string Followed,
    string Skipped);

/// <summary>
///   The plugin's engine (design bible, companion plugin "Behaviour"). Listens to Shoko's series events and AniDB ban
///   events, walks the franchise relations of each imported or refreshed anime, and asks Shoko's own AniDB queue to
///   fetch the related anime it lacks. Event handlers only enqueue; one background loop does the work, so Shoko's
///   import is never slowed down.
/// </summary>
public sealed class FranchiseFetcher(
    ILogger<FranchiseFetcher> logger,
    ISystemService systemService,
    IMetadataService metadataService,
    IAnidbService anidbService,
    ISuspensionService suspensionService,
    ConfigurationProvider<SonokoConfig> configurationProvider,
    ShokoCatalog catalog,
    LedgerStore ledgerStore,
    TimeProvider timeProvider) : IHostedService, IDisposable
{
    private const int RecentLimit = 200;

    private readonly Channel<Work> _work = Channel.CreateUnbounded<Work>(new UnboundedChannelOptions { SingleReader = true });
    private readonly SemaphoreSlim _gate = new(1, 1);
    private readonly LinkedList<WalkRecord> _recent = new();
    private readonly CancellationTokenSource _stopping = new();
    private Task _loop = Task.CompletedTask;
    private Task _saver = Task.CompletedTask;
    private int _isSubscribed;
    private int _dirty;
    private DateTime _lastPrune = DateTime.MinValue;

    /// <summary>Every anime the plugin asked for.</summary>
    public RequestLedger Ledger { get; } = new();

    /// <summary>When the backfill last finished (UTC).</summary>
    public DateTime? LastBackfillAt { get; private set; }

    /// <summary>Whether the backfill is running now.</summary>
    public bool IsBackfillRunning { get; private set; }

    /// <summary>Walks waiting in the queue.</summary>
    public int QueueLength => _work.Reader.CanCount ? _work.Reader.Count : 0;

    /// <summary>
    ///   Whether Shoko has suspended the AniDB metadata provider (a ban, rate limit, maintenance…). Requests are then
    ///   deferred: Shoko would only hold them in its queue, and a ban is the moment to ask for less, not more.
    ///   Shoko 6.0 reports bans through <see cref="ISuspensionService"/>; the older <c>IAnidbService.BanOccurred</c> is obsolete.
    /// </summary>
    public bool IsPaused => AnidbSuspensions().Any(status => status.IsSuspended);

    /// <summary>When Shoko expects the AniDB suspension to end, if it says.</summary>
    public DateTime? PausedUntil => AnidbSuspensions().Where(status => status.IsSuspended).Max(status => status.ResumesAt);

    /// <summary>Why AniDB is suspended, for the status page.</summary>
    public IReadOnlyList<string> PauseReasons
        => AnidbSuspensions().Where(status => status.IsSuspended)
            .SelectMany(status => status.Suspensions.Select(suspension => $"{status.Provider.Name}: {suspension.Kind}{(string.IsNullOrEmpty(suspension.Reason) ? "" : " (" + suspension.Reason + ")")}"))
            .ToList();

    /// <summary>The latest walks, newest first.</summary>
    public IReadOnlyList<WalkRecord> Recent
    {
        get
        {
            lock (_recent)
                return _recent.ToList();
        }
    }

    /// <inheritdoc />
    public Task StartAsync(CancellationToken cancellationToken)
    {
        if (Interlocked.Exchange(ref _isSubscribed, 1) == 1)
            return Task.CompletedTask;

        metadataService.SeriesAdded += OnSeriesAdded;
        metadataService.SeriesUpdated += OnSeriesUpdated;
        metadataService.SeriesRemoved += OnSeriesRemoved;
        suspensionService.SuspensionChanged += OnSuspensionChanged;
        Ledger.Changed += OnLedgerChanged;

        _loop = Task.Run(() => RunAsync(_stopping.Token), CancellationToken.None);
        _saver = Task.Run(() => SaveLoopAsync(_stopping.Token), CancellationToken.None);
        return Task.CompletedTask;
    }

    /// <inheritdoc />
    public async Task StopAsync(CancellationToken cancellationToken)
    {
        if (Interlocked.Exchange(ref _isSubscribed, 0) == 0)
            return;

        metadataService.SeriesAdded -= OnSeriesAdded;
        metadataService.SeriesUpdated -= OnSeriesUpdated;
        metadataService.SeriesRemoved -= OnSeriesRemoved;
        suspensionService.SuspensionChanged -= OnSuspensionChanged;
        Ledger.Changed -= OnLedgerChanged;

        await _stopping.CancelAsync();
        _work.Writer.TryComplete();
        try
        {
            await Task.WhenAll(_loop, _saver).WaitAsync(cancellationToken);
        }
        catch (OperationCanceledException)
        {
        }

        SaveNow();
    }

    /// <inheritdoc />
    public void Dispose()
    {
        _stopping.Dispose();
        _gate.Dispose();
    }

    /// <summary>Queues a walk for <c>POST /fetch</c>: the anime itself and its filtered neighbours.</summary>
    public void EnqueueFetch(int aid) => _work.Writer.TryWrite(new Work(WorkKind.Walk, aid, WalkTrigger.Fetch));

    /// <summary>
    ///   Walks every series in the collection, oldest first (bible step 5). Runs on the caller's thread, one walk at a
    ///   time between the event-driven ones.
    /// </summary>
    public async Task BackfillAsync(IProgress<decimal> progress, CancellationToken token)
    {
        await WaitForReadyAsync(token);
        var series = metadataService.GetAllShokoSeries().OrderBy(item => item.AnidbAnimeID).Select(item => item.AnidbAnimeID).Distinct().ToList();
        logger.LogInformation("[Sonoko] Backfill started: {Count} series to walk.", series.Count);
        IsBackfillRunning = true;
        var queued = 0;
        try
        {
            for (var i = 0; i < series.Count; i++)
            {
                token.ThrowIfCancellationRequested();
                await _gate.WaitAsync(token);
                try
                {
                    queued += (await WalkAsync(new WalkStart(series[i]), WalkTrigger.Backfill, includeSeed: false, token))?.Queued.Count ?? 0;
                }
                finally
                {
                    _gate.Release();
                }

                progress.Report(series.Count == 0 ? 100 : 100m * (i + 1) / series.Count);
                if (i % 100 == 99)
                    logger.LogInformation("[Sonoko] Backfill: {Done} of {Count} series walked, {Queued} anime queued so far.", i + 1, series.Count, queued);
            }

            LastBackfillAt = timeProvider.GetUtcNow().UtcDateTime;
            Interlocked.Exchange(ref _dirty, 1);
            logger.LogInformation("[Sonoko] Backfill finished: {Count} series walked, {Queued} anime queued.", series.Count, queued);
        }
        finally
        {
            IsBackfillRunning = false;
        }
    }

    /// <summary>The franchise graph around <paramref name="aid"/>, with the settings' relation types unless overridden.</summary>
    public FranchiseGraph Graph(int aid, int? sideDepth, bool? alternativeVersion)
    {
        var config = configurationProvider.Load(copy: false);
        var policy = config.ToWalkPolicy();
        if (sideDepth is { } depth)
            policy = policy with { SideDepth = Math.Clamp(depth, 0, 3) };
        if (alternativeVersion is { } alt)
        {
            var types = policy.Types.ToHashSet();
            if (alt)
                types.Add(Relation.AlternativeVersion);
            else
                types.Remove(Relation.AlternativeVersion);
            policy = policy with { Types = types };
        }

        return FranchiseGraphBuilder.Build(aid, catalog, policy with { MaxNodes = 300 }, Ledger);
    }

    // ---- Shoko events: read the event, enqueue, return. Never throw, never block. -------------------------------

    private void OnSeriesAdded(object? sender, SeriesInfoUpdatedEventArgs e)
    {
        try
        {
            switch (e.SeriesInfo)
            {
                case IShokoSeries series:
                    _work.Writer.TryWrite(new Work(WorkKind.Walk, series.AnidbAnimeID, WalkTrigger.Import));
                    break;
                case IAnidbAnime anime:
                    _work.Writer.TryWrite(new Work(WorkKind.Stored, anime.AnidbID, WalkTrigger.Arrival));
                    break;
            }
        }
        catch (Exception exception)
        {
            logger.LogError(exception, "[Sonoko] Could not read a series-added event.");
        }
    }

    private void OnSeriesUpdated(object? sender, SeriesInfoUpdatedEventArgs e)
    {
        try
        {
            // Only AniDB data refreshes matter: Shoko-series updates are user data, and image-only updates change no
            // relation.
            if (e.SeriesInfo is IAnidbAnime anime && (e.Reason & (UpdateReason.Added | UpdateReason.Updated)) != 0)
                _work.Writer.TryWrite(new Work(WorkKind.Stored, anime.AnidbID, WalkTrigger.Refresh));
        }
        catch (Exception exception)
        {
            logger.LogError(exception, "[Sonoko] Could not read a series-updated event.");
        }
    }

    private void OnSeriesRemoved(object? sender, SeriesInfoUpdatedEventArgs e)
    {
        try
        {
            if (e.SeriesInfo is IAnidbAnime anime)
                _work.Writer.TryWrite(new Work(WorkKind.Removed, anime.AnidbID, WalkTrigger.Refresh));
        }
        catch (Exception exception)
        {
            logger.LogError(exception, "[Sonoko] Could not read a series-removed event.");
        }
    }

    private void OnSuspensionChanged(object? sender, SuspensionChangedEventArgs e)
    {
        try
        {
            if (!AnidbSuspensions().Any(status => status.Provider.ID == e.Current.Provider.ID))
                return;
            if (!e.Previous.IsSuspended && e.Current.IsSuspended)
                logger.LogWarning("[Sonoko] {Provider} is suspended ({Kinds}) until {ResumesAt}: new requests are deferred.",
                    e.Current.Provider.Name, string.Join(", ", e.Current.Suspensions.Select(suspension => suspension.Kind)), e.Current.ResumesAt?.ToString("u") ?? "it is lifted");
            else if (e.Previous.IsSuspended && !e.Current.IsSuspended)
            {
                logger.LogInformation("[Sonoko] {Provider} is no longer suspended: handing deferred requests to Shoko.", e.Current.Provider.Name);
                _work.Writer.TryWrite(new Work(WorkKind.FlushDeferred, 0, WalkTrigger.Refresh));
            }
        }
        catch (Exception exception)
        {
            logger.LogError(exception, "[Sonoko] Could not read a suspension event.");
        }
    }

    private IReadOnlyList<SuspensionStatus> AnidbSuspensions()
    {
        try
        {
            return suspensionService.GetForSource(MetadataSource.AniDB) ?? [];
        }
        catch (Exception)
        {
            return [];
        }
    }

    private void OnLedgerChanged(object? sender, EventArgs e) => Interlocked.Exchange(ref _dirty, 1);

    // ---- The loop ---------------------------------------------------------------------------------------------------

    private async Task RunAsync(CancellationToken token)
    {
        try
        {
            await WaitForReadyAsync(token);
            await FlushDeferredAsync(token);

            await foreach (var work in _work.Reader.ReadAllAsync(token))
            {
                await _gate.WaitAsync(token);
                try
                {
                    await HandleAsync(work, token);
                    PruneNowAndThen();
                }
                catch (Exception exception) when (exception is not OperationCanceledException)
                {
                    logger.LogError(exception, "[Sonoko] Handling {Kind} for anime {Aid} failed.", work.Kind, work.Aid);
                }
                finally
                {
                    _gate.Release();
                }
            }
        }
        catch (OperationCanceledException)
        {
        }
        catch (Exception exception)
        {
            logger.LogError(exception, "[Sonoko] The worker stopped.");
        }
    }

    private readonly TaskCompletionSource _ready = new(TaskCreationOptions.RunContinuationsAsynchronously);
    private int _starting;

    /// <summary>Waits until Shoko has started, then loads the ledger and the relation index (once).</summary>
    private async Task WaitForReadyAsync(CancellationToken token)
    {
        if (Interlocked.Exchange(ref _starting, 1) == 0)
        {
            try
            {
                await WaitForShokoAsync(token);
                var file = ledgerStore.Load();
                Ledger.Load(file.Entries);
                LastBackfillAt = file.LastBackfillAt;
                var started = timeProvider.GetTimestamp();
                var count = catalog.LoadAll(null, token);
                logger.LogInformation("[Sonoko] Ready: {Anime} cached AniDB anime, {Edges} relations indexed in {Elapsed:N0} ms; {Waiting} requests still waiting from before.",
                    count, catalog.Index.EdgeCount, timeProvider.GetElapsedTime(started).TotalMilliseconds, Ledger.Waiting().Count);
                _ready.TrySetResult();
            }
            catch (Exception exception)
            {
                _ready.TrySetException(exception);
                throw;
            }
        }

        await _ready.Task.WaitAsync(token);
    }

    private async Task WaitForShokoAsync(CancellationToken token)
    {
        if (systemService.IsStarted)
            return;
        var started = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        void OnStarted(object? sender, EventArgs e) => started.TrySetResult();
        systemService.Started += OnStarted;
        try
        {
            if (!systemService.IsStarted)
                await started.Task.WaitAsync(token);
        }
        finally
        {
            systemService.Started -= OnStarted;
        }
    }

    private async Task HandleAsync(Work work, CancellationToken token)
    {
        switch (work.Kind)
        {
            case WorkKind.Walk:
                await WalkAsync(new WalkStart(work.Aid), work.Trigger, includeSeed: work.Trigger == WalkTrigger.Fetch, token);
                break;

            case WorkKind.Stored:
                catalog.Reload(work.Aid);
                var now = timeProvider.GetUtcNow().UtcDateTime;
                if (Ledger.MarkDone(work.Aid, now) is { } request)
                {
                    logger.LogInformation("[Sonoko] Anime {Aid} arrived ({Waited:N0} min after the request from {Seed}); continuing the walk.",
                        work.Aid, (now - request.RequestedAt).TotalMinutes, request.SeedAid);
                    await WalkAsync(new WalkStart(work.Aid, request.ChainHops, request.SideHops), WalkTrigger.Arrival, includeSeed: false, token);
                }
                else if (catalog.GetAnime(work.Aid) is { ShokoSeriesIDs.Count: > 0 })
                {
                    // An anime in the collection was refreshed: a newly announced sequel shows up this way.
                    await WalkAsync(new WalkStart(work.Aid), WalkTrigger.Refresh, includeSeed: false, token);
                }

                break;

            case WorkKind.Removed:
                catalog.Reload(work.Aid);
                break;

            case WorkKind.FlushDeferred:
                await FlushDeferredAsync(token);
                break;
        }
    }

    private async Task<WalkRecord?> WalkAsync(WalkStart start, WalkTrigger trigger, bool includeSeed, CancellationToken token)
    {
        var config = configurationProvider.Load(copy: false);
        if (!config.Enabled && trigger != WalkTrigger.Fetch)
        {
            logger.LogDebug("[Sonoko] Disabled: not walking from anime {Aid} ({Trigger}).", start.Aid, trigger);
            return null;
        }

        var now = timeProvider.GetUtcNow().UtcDateTime;
        var walk = RelationWalker.Walk(start, catalog, config.ToWalkPolicy());
        var plan = FetchPlanner.Plan(walk, catalog, Ledger, config.ToFetchPolicy(includeSeed), now, IsPaused);
        var title = catalog.Get(start.Aid)?.MainTitle ?? catalog.TitleFromDump(start.Aid);
        var seed = Ledger.Get(start.Aid)?.SeedAid ?? start.Aid;

        if (logger.IsEnabled(LogLevel.Debug))
        {
            foreach (var edge in walk.Followed)
                logger.LogDebug("[Sonoko] {Seed}: followed {Edge}.", start.Aid, edge);
            foreach (var skip in walk.Skipped)
                logger.LogDebug("[Sonoko] {Seed}: skipped {Edge} ({Reason}).", start.Aid, skip.Edge, skip.Reason);
            foreach (var decision in plan)
                logger.LogDebug("[Sonoko] {Seed}: anime {Aid} {Decision}.", start.Aid, decision.Aid, decision.Describe());
        }

        var queued = new List<int>();
        var deferred = new List<int>();
        foreach (var decision in plan.Where(decision => decision.IsWanted))
        {
            token.ThrowIfCancellationRequested();
            if (config.DryRun)
            {
                logger.LogInformation("[Sonoko] Dry run: would fetch anime {Aid} ({Title}), reached by {Via}.", decision.Aid, catalog.TitleFromDump(decision.Aid), decision.Node.Via);
                queued.Add(decision.Aid);
                continue;
            }

            var entry = new RequestEntry(decision.Aid, now, RequestStatus.Deferred, seed, decision.Node.ChainHops, decision.Node.SideHops);
            if (decision.Action == FetchAction.Defer)
            {
                Ledger.Record(entry);
                deferred.Add(decision.Aid);
                continue;
            }

            if (await ScheduleAsync(decision.Aid))
            {
                Ledger.Record(entry with { Status = RequestStatus.Pending });
                queued.Add(decision.Aid);
            }
            else
            {
                Ledger.Record(entry); // retried when a suspension ends or at the next start
                deferred.Add(decision.Aid);
            }
        }

        var record = new WalkRecord(
            now, trigger, start.Aid, title, config.DryRun, queued, deferred,
            plan.Count(decision => decision.Action == FetchAction.AlreadyCached),
            plan.Count(decision => decision.Action == FetchAction.AlreadyRequested),
            plan.Where(decision => decision.Action == FetchAction.LimitReached).Select(decision => decision.Aid).ToList(),
            walk.FollowedSummary(),
            walk.SkippedSummary());
        Remember(record);

        // One Information line per walk that does something; walks that change nothing stay at Debug, so a refresh of
        // a whole library does not flood Shoko's log.
        var level = queued.Count + deferred.Count + record.OverLimit.Count > 0 || trigger is WalkTrigger.Import or WalkTrigger.Fetch ? LogLevel.Information : LogLevel.Debug;
        logger.Log(level, "[Sonoko] {Trigger} {Aid} ({Title}): {Verb} {Queued}, deferred {Deferred}, already cached {Cached}, already requested {Requested}. Followed: {Followed}. Skipped: {Skipped}.",
            trigger, start.Aid, title, config.DryRun ? "would queue" : "queued", Format(queued), Format(deferred), record.AlreadyCached, record.AlreadyRequested, record.Followed, record.Skipped);
        if (record.OverLimit.Count > 0)
            logger.LogWarning("[Sonoko] {Aid} ({Title}): stopped at max_per_import ({Max}); left out {Left}.", start.Aid, title, config.MaxPerImport, Format(record.OverLimit));
        if (walk.Truncated)
            logger.LogWarning("[Sonoko] {Aid} ({Title}): the walk reached {Count} anime and stopped.", start.Aid, title, walk.Visited.Count);
        return record;
    }

    private async Task<bool> ScheduleAsync(int aid)
    {
        try
        {
            // Never DownloadRelations (it follows every relation type) and never CreateShokoSeries (it would add
            // series the user does not own). Shoko's queue applies AniDB's rate limits.
            await anidbService.ScheduleRefreshOfAnimeByID(aid, AnidbRefreshMethod.Default, prioritize: false);
            return true;
        }
        catch (Exception exception)
        {
            logger.LogWarning(exception, "[Sonoko] Shoko refused to queue anime {Aid}; it will be retried.", aid);
            return false;
        }
    }

    private async Task FlushDeferredAsync(CancellationToken token)
    {
        if (IsPaused)
            return;
        var deferred = Ledger.Waiting().Where(entry => entry.Status == RequestStatus.Deferred).ToList();
        if (deferred.Count == 0)
            return;

        var config = configurationProvider.Load(copy: false);
        if (config.DryRun)
        {
            logger.LogInformation("[Sonoko] Dry run: would hand {Count} deferred requests to Shoko.", deferred.Count);
            return;
        }

        var handed = 0;
        foreach (var entry in deferred)
        {
            token.ThrowIfCancellationRequested();
            if (!await ScheduleAsync(entry.Aid))
                break;
            Ledger.Record(entry with { Status = RequestStatus.Pending, RequestedAt = timeProvider.GetUtcNow().UtcDateTime });
            handed++;
        }

        logger.LogInformation("[Sonoko] Handed {Handed} of {Count} deferred requests to Shoko.", handed, deferred.Count);
    }

    private void PruneNowAndThen()
    {
        var now = timeProvider.GetUtcNow().UtcDateTime;
        if (now - _lastPrune < TimeSpan.FromHours(6))
            return;
        _lastPrune = now;
        var removed = Ledger.Prune(now, configurationProvider.Load(copy: false).StaleDays);
        if (removed > 0)
            logger.LogDebug("[Sonoko] Dropped {Count} ledger entries older than stale_days.", removed);
    }

    private void Remember(WalkRecord record)
    {
        lock (_recent)
        {
            _recent.AddFirst(record);
            while (_recent.Count > RecentLimit)
                _recent.RemoveLast();
        }
    }

    private async Task SaveLoopAsync(CancellationToken token)
    {
        try
        {
            using var timer = new PeriodicTimer(TimeSpan.FromSeconds(5), timeProvider);
            while (await timer.WaitForNextTickAsync(token))
                if (Interlocked.Exchange(ref _dirty, 0) == 1)
                    SaveNow();
        }
        catch (OperationCanceledException)
        {
        }
    }

    private void SaveNow()
    {
        if (!_ready.Task.IsCompletedSuccessfully)
            return; // never overwrite the saved ledger with an empty one before it was loaded
        ledgerStore.Save(new LedgerFile(1, LastBackfillAt, Ledger.Snapshot()));
    }

    private static string Format(IReadOnlyList<int> aids) => aids.Count == 0 ? "none" : string.Join(", ", aids);

    private enum WorkKind
    {
        Walk,
        Stored,
        Removed,
        FlushDeferred,
    }

    private readonly record struct Work(WorkKind Kind, int Aid, WalkTrigger Trigger);
}
