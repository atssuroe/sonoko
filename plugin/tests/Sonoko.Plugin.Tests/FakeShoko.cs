using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.Extensions.Logging.Abstractions;
using Moq;
using Shoko.Abstractions.Config;
using Shoko.Abstractions.Config.Services;
using Shoko.Abstractions.Connectivity.Services;
using Shoko.Abstractions.Connectivity.Suspensions;
using Shoko.Abstractions.Core.Services;
using Shoko.Abstractions.Metadata;
using Shoko.Abstractions.Metadata.Anidb;
using Shoko.Abstractions.Metadata.Anidb.Enums;
using Shoko.Abstractions.Metadata.Anidb.Services;
using Shoko.Abstractions.Metadata.Enums;
using Shoko.Abstractions.Metadata.Events;
using Shoko.Abstractions.Metadata.Services;
using Shoko.Abstractions.Metadata.Shoko;
using Sonoko.Plugin.Shoko;
using Xunit;

namespace Sonoko.Plugin.Tests;

/// <summary>
///   Just enough of Shoko for the plugin's engine: an AniDB cache whose anime carry relations, the AniDB queue (which
///   records what was scheduled), series events and suspensions.
/// </summary>
internal sealed class FakeShoko : IAsyncDisposable
{
    private readonly Dictionary<int, IAnidbAnime> _anime = new();
    private readonly string _folder = Path.Combine(Path.GetTempPath(), "sonoko-tests-" + Guid.NewGuid().ToString("N"));

    public FakeShoko()
    {
        Directory.CreateDirectory(_folder);
        System.Setup(service => service.IsStarted).Returns(true);
        Metadata.Setup(service => service.GetSeries(It.IsAny<MetadataGuid>()))
            .Returns((MetadataGuid id) => id.Source == MetadataSource.AniDB && int.TryParse(id.ID, out var aid) ? _anime.GetValueOrDefault(aid) : null);
        Metadata.Setup(service => service.GetAllSeriesForSource(MetadataSource.AniDB)).Returns(() => _anime.Values.ToList());
        Anidb.Setup(service => service.ScheduleRefreshOfAnimeByID(It.IsAny<int>(), It.IsAny<AnidbRefreshMethod>(), It.IsAny<bool>()))
            .Callback((int aid, AnidbRefreshMethod method, bool _) => Scheduled.Enqueue((aid, method)))
            .Returns(Task.CompletedTask);
        Suspensions.Setup(service => service.GetForSource(MetadataSource.AniDB)).Returns(() => Suspended ? [SuspendedStatus] : [AvailableStatus]);
        ConfigurationService.Setup(service => service.Load<SonokoConfig>(It.IsAny<bool>())).Returns(() => Config);
        ConfigurationService.Setup(service => service.Load(It.IsAny<ConfigurationInfo>(), It.IsAny<bool>())).Returns(() => Config);
    }

    public Mock<ISystemService> System { get; } = new();

    public Mock<IMetadataService> Metadata { get; } = new();

    public Mock<IAnidbService> Anidb { get; } = new();

    public Mock<ISuspensionService> Suspensions { get; } = new();

    public Mock<IConfigurationService> ConfigurationService { get; } = new();

    public SonokoConfig Config { get; set; } = new();

    public bool Suspended { get; set; }

    public ListLogger<FranchiseFetcher> Log { get; } = new();

    public ConcurrentQueue<(int Aid, AnidbRefreshMethod Method)> Scheduled { get; } = new();

    public string LedgerPath => Path.Combine(_folder, "requests.json");

    public FranchiseFetcher? Fetcher { get; private set; }

    public static readonly SuspensionProviderInfo Provider = new()
    {
        ID = new Guid("8b0c5fd5-1d1f-4b7e-9b80-5a8bfa1f0b11"),
        Name = "AniDB HTTP",
        Provider = Mock.Of<ISuspensionProvider>(),
        PluginInfo = null!,
        HeldProviderTypes = [],
    };

    public static SuspensionStatus AvailableStatus => new() { Provider = Provider, Suspensions = [], IsSuspended = false };

    public static SuspensionStatus SuspendedStatus => new() { Provider = Provider, Suspensions = [new Suspension { Kind = SuspensionKind.Banned, RaisedAt = DateTime.UtcNow }], IsSuspended = true };

    /// <summary>Adds (or replaces) a cached AniDB anime with its own relations.</summary>
    public FakeShoko Anime(int aid, AnimeType type = AnimeType.TV, int? shokoSeriesId = null, DateTime? refreshed = null, params (int Related, RelationType Type)[] relations)
    {
        var anime = new Mock<IAnidbAnime>();
        anime.Setup(item => item.AnidbID).Returns(aid);
        anime.Setup(item => item.Type).Returns(type);
        anime.Setup(item => item.Title).Returns($"Anime {aid}");
        anime.Setup(item => item.Titles).Returns([]);
        anime.Setup(item => item.ShokoSeriesIDs).Returns(shokoSeriesId is { } id ? [id] : []);
        anime.Setup(item => item.LastRefreshedAt).Returns(refreshed);
        anime.Setup(item => item.RelatedSeries).Returns(relations.Select(relation => Relation(aid, relation.Related, relation.Type)).ToList());
        _anime[aid] = anime.Object;
        return this;
    }

    public static IShokoSeries Series(int aid)
    {
        var series = new Mock<IShokoSeries>();
        series.Setup(item => item.AnidbAnimeID).Returns(aid);
        return series.Object;
    }

    public IAnidbAnime Get(int aid) => _anime[aid];

    public async Task<FranchiseFetcher> StartAsync()
    {
        var fetcher = new FranchiseFetcher(
            Log,
            System.Object,
            Metadata.Object,
            Anidb.Object,
            Suspensions.Object,
            new ConfigurationProvider<SonokoConfig>(ConfigurationService.Object),
            new ShokoCatalog(Metadata.Object, Anidb.Object),
            new LedgerStore(() => LedgerPath, NullLogger<LedgerStore>.Instance),
            TimeProvider.System);
        await fetcher.StartAsync(CancellationToken.None);
        Fetcher = fetcher;
        return fetcher;
    }

    public async Task StopAsync()
    {
        if (Fetcher is { } fetcher)
        {
            await fetcher.StopAsync(CancellationToken.None);
            fetcher.Dispose();
            Fetcher = null;
        }
    }

    public void RaiseSeriesAdded(ISeries series)
        => Metadata.Raise(service => service.SeriesAdded += null, new SeriesInfoUpdatedEventArgs(series, UpdateReason.Added, [], []));

    public void RaiseSeriesUpdated(ISeries series, UpdateReason reason)
        => Metadata.Raise(service => service.SeriesUpdated += null, new SeriesInfoUpdatedEventArgs(series, reason, [], []));

    public void RaiseSuspensionChanged(SuspensionStatus previous, SuspensionStatus current)
        => Suspensions.Raise(service => service.SuspensionChanged += null, new SuspensionChangedEventArgs { Previous = previous, Current = current, Raised = [], Updated = [], Removed = [] });

    /// <summary>Waits until the engine has recorded <paramref name="walks"/> walks (it works on a background loop).</summary>
    public async Task WaitForWalksAsync(int walks)
    {
        for (var i = 0; i < 200 && (Fetcher?.Recent.Count ?? 0) < walks; i++)
            await Task.Delay(25);
        Assert.True(Fetcher!.Recent.Count >= walks, $"expected {walks} walks, saw {Fetcher.Recent.Count}. Log:\n{Log}");
    }

    /// <summary>Waits until <paramref name="condition"/> holds.</summary>
    public static async Task WaitUntilAsync(Func<bool> condition, string what)
    {
        for (var i = 0; i < 200 && !condition(); i++)
            await Task.Delay(25);
        Assert.True(condition(), what);
    }

    public int[] ScheduledAids() => Scheduled.Select(item => item.Aid).Order().ToArray();

    public async ValueTask DisposeAsync()
    {
        await StopAsync();
        try
        {
            Directory.Delete(_folder, recursive: true);
        }
        catch (IOException)
        {
        }
    }

    private static IRelatedMetadata<ISeries, ISeries> Relation(int aid, int related, RelationType type)
    {
        var relation = new Mock<IRelatedMetadata<ISeries, ISeries>>();
        relation.Setup(item => item.BaseID).Returns(ShokoCatalog.AnidbGuid(aid));
        relation.Setup(item => item.RelatedID).Returns(ShokoCatalog.AnidbGuid(related));
        relation.Setup(item => item.RelationType).Returns(type);
        relation.Setup(item => item.Source).Returns(MetadataSource.AniDB);
        relation.As<IRelatedMetadata>().Setup(item => item.RelatedID).Returns(ShokoCatalog.AnidbGuid(related));
        relation.As<IRelatedMetadata>().Setup(item => item.RelationType).Returns(type);
        return relation.Object;
    }
}

/// <summary>Keeps every log line, so a failing test can show what the engine said.</summary>
internal sealed class ListLogger<T> : Microsoft.Extensions.Logging.ILogger<T>
{
    private readonly ConcurrentQueue<string> _lines = new();

    public IDisposable? BeginScope<TState>(TState state) where TState : notnull => null;

    public bool IsEnabled(Microsoft.Extensions.Logging.LogLevel logLevel) => true;

    public void Log<TState>(Microsoft.Extensions.Logging.LogLevel logLevel, Microsoft.Extensions.Logging.EventId eventId, TState state, Exception? exception, Func<TState, Exception?, string> formatter)
        => _lines.Enqueue($"{logLevel}: {formatter(state, exception)}{(exception is null ? "" : "\n" + exception)}");

    public IReadOnlyList<string> Lines => _lines.ToList();

    public override string ToString() => string.Join("\n", _lines);
}
