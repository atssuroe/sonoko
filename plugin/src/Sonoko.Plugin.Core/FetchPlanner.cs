using System;
using System.Collections.Generic;

namespace Sonoko.Plugin.Core;

/// <summary>What to do with one anime the walk reached.</summary>
public enum FetchAction
{
    /// <summary>Ask Shoko to fetch it now.</summary>
    Request,

    /// <summary>Wanted, but Shoko has AniDB suspended (a ban or rate limit): record it and ask when the suspension ends.</summary>
    Defer,

    /// <summary>Asked for within <c>stale_days</c> already.</summary>
    AlreadyRequested,

    /// <summary>Shoko has it, refreshed within <c>stale_days</c>.</summary>
    AlreadyCached,

    /// <summary>Wanted, but this walk has used up <c>max_per_import</c>.</summary>
    LimitReached,
}

/// <summary>The decision for one anime.</summary>
/// <param name="Node">The anime and how the walk reached it.</param>
/// <param name="Action">What to do.</param>
public sealed record FetchDecision(VisitedAnime Node, FetchAction Action)
{
    /// <summary>The anime ID.</summary>
    public int Aid => Node.Aid;

    /// <summary>Whether the anime is wanted (requested or deferred).</summary>
    public bool IsWanted => Action is FetchAction.Request or FetchAction.Defer;

    /// <summary>The text the log and the page use.</summary>
    public string Describe() => Action switch
    {
        FetchAction.Request => "queued",
        FetchAction.Defer => "deferred until AniDB is available again",
        FetchAction.AlreadyRequested => "already requested",
        FetchAction.AlreadyCached => "already cached",
        _ => "skipped: max_per_import reached",
    };
}

/// <summary>Limits for one plan.</summary>
/// <param name="StaleDays">A cached anime older than this is refreshed; a request younger than this is not repeated.</param>
/// <param name="MaxPerImport">Most anime wanted from one walk.</param>
/// <param name="IncludeSeed">Whether the walk's own seed may be fetched (true for <c>POST /fetch</c>; an import's seed is in Shoko already).</param>
public sealed record FetchPolicy(int StaleDays = 30, int MaxPerImport = 40, bool IncludeSeed = false);

/// <summary>Turns a walk into fetch decisions (bible steps 3 and 4). Pure: the caller acts on the result.</summary>
public static class FetchPlanner
{
    /// <summary>Decides, in walk order, what to fetch.</summary>
    public static IReadOnlyList<FetchDecision> Plan(WalkResult walk, IAnimeCatalog catalog, RequestLedger ledger, FetchPolicy policy, DateTime now, bool anidbSuspended)
    {
        ArgumentNullException.ThrowIfNull(walk);
        ArgumentNullException.ThrowIfNull(catalog);
        ArgumentNullException.ThrowIfNull(ledger);
        ArgumentNullException.ThrowIfNull(policy);

        var decisions = new List<FetchDecision>();
        var wanted = 0;
        var stale = now - TimeSpan.FromDays(policy.StaleDays);
        foreach (var node in walk.Visited)
        {
            if (node.Via is null && !policy.IncludeSeed)
                continue;

            FetchAction action;
            if (ledger.WasRequestedWithin(node.Aid, now, policy.StaleDays))
                action = FetchAction.AlreadyRequested;
            else if (catalog.Get(node.Aid) is { } anime && (anime.LastRefreshedAt is null || anime.LastRefreshedAt > stale))
                action = FetchAction.AlreadyCached;
            else if (wanted >= policy.MaxPerImport)
                action = FetchAction.LimitReached;
            else
            {
                action = anidbSuspended ? FetchAction.Defer : FetchAction.Request;
                wanted++;
            }

            decisions.Add(new FetchDecision(node, action));
        }

        return decisions;
    }
}
