using System;
using System.Collections.Generic;
using System.Threading;
using System.Threading.Tasks;
using Shoko.Abstractions.Actions;
using Shoko.Abstractions.ScheduledActions;
using Sonoko.Plugin.Shoko;

namespace Sonoko.Plugin.Actions;

/// <summary>
///   Walks every series already in the collection, so an existing library gets the same coverage as new imports
///   (design bible, companion plugin step 5). Manual by default; Shoko's queue rate-limits what it requests.
/// </summary>
public class BackfillRelatedAnimeAction(FranchiseFetcher fetcher) : IScheduledAction
{
    /// <inheritdoc />
    public string Name => "Sonoko: Fetch Related Anime For Whole Collection";

    /// <inheritdoc />
    public string? Description => "Walks the prequels, sequels, side stories and summaries of every series in the collection and asks Shoko to fetch the AniDB data it lacks.";

    /// <inheritdoc />
    public ActionCategory Category => ActionCategory.AniDB;

    /// <inheritdoc />
    public bool RequiresConfirmation => true;

    /// <inheritdoc />
    public string? ConfirmationMessage => "This can queue many AniDB requests on a large collection. Shoko spreads them out within AniDB's limits.";

    /// <inheritdoc />
    public IReadOnlyList<ActionTrigger> DefaultTriggers => [];

    /// <inheritdoc />
    public TimeSpan? MinimumInterval => TimeSpan.FromHours(1);

    /// <inheritdoc />
    public bool ScheduleCountsManualRuns => true;

    /// <inheritdoc />
    public Task<ActionValidationResult?> Validate(CancellationToken token)
        => Task.FromResult(fetcher.IsBackfillRunning ? new ActionValidationResult("The backfill is already running.") : null);

    /// <inheritdoc />
    public Task Execute(IProgress<decimal> progress, CancellationToken token) => fetcher.BackfillAsync(progress, token);
}
