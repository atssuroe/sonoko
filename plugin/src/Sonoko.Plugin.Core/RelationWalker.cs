using System;
using System.Collections.Generic;
using System.Linq;

namespace Sonoko.Plugin.Core;

/// <summary>Which relations the walk follows, and how far (design bible, companion plugin "Behaviour" step 2).</summary>
public sealed record WalkPolicy
{
    /// <summary>The franchise-joining types the bible follows by default.</summary>
    public static IReadOnlySet<Relation> DefaultTypes { get; } = new HashSet<Relation>
    {
        Relation.Sequel, Relation.Prequel, Relation.SideStory, Relation.ParentStory, Relation.Summary, Relation.FullStory,
    };

    /// <summary>Relation types followed. Loose types (alternative setting, same setting, character, other) are never followed, even if listed.</summary>
    public IReadOnlySet<Relation> Types { get; init; } = DefaultTypes;

    /// <summary>Prequel / sequel hops from the seed (default 5).</summary>
    public int ChainDepth { get; init; } = 5;

    /// <summary>Side story, parent story, summary, full story and alternative version hops (default 1).</summary>
    public int SideDepth { get; init; } = 1;

    /// <summary>Stop after visiting this many anime (a guard against huge universes).</summary>
    public int MaxNodes { get; init; } = 500;

    /// <summary>Whether a relation is followed at all.</summary>
    public bool Follows(Relation relation) => relation.Class() != RelationClass.Loose && Types.Contains(relation);
}

/// <summary>Where a walk starts and how many hops have already been used to reach that point.</summary>
/// <param name="Aid">The anime.</param>
/// <param name="ChainHops">Prequel / sequel hops already used.</param>
/// <param name="SideHops">Side hops already used.</param>
public readonly record struct WalkStart(int Aid, int ChainHops = 0, int SideHops = 0);

/// <summary>An anime the walk reached.</summary>
/// <param name="Aid">AniDB anime ID.</param>
/// <param name="ChainHops">Prequel / sequel hops from the seed.</param>
/// <param name="SideHops">Side hops from the seed.</param>
/// <param name="Via">The edge it was first reached by; null for the seed.</param>
public sealed record VisitedAnime(int Aid, int ChainHops, int SideHops, RelationEdge? Via);

/// <summary>Why an edge was not followed.</summary>
public enum SkipReason
{
    /// <summary>A loose relation, or a type turned off in the settings.</summary>
    TypeNotFollowed,

    /// <summary>Following it would pass the chain or side depth.</summary>
    DepthLimit,

    /// <summary>The walk reached <see cref="WalkPolicy.MaxNodes"/>.</summary>
    NodeLimit,
}

/// <summary>An edge the walk saw but did not follow.</summary>
/// <param name="Edge">The edge.</param>
/// <param name="Reason">Why.</param>
public sealed record SkippedEdge(RelationEdge Edge, SkipReason Reason);

/// <summary>The outcome of one walk.</summary>
/// <param name="Seed">Where it started.</param>
/// <param name="Visited">Every anime reached, the seed first, in the order reached.</param>
/// <param name="Followed">Edges followed.</param>
/// <param name="Skipped">Edges seen but not followed (each once).</param>
/// <param name="Truncated">Whether the node limit stopped the walk.</param>
public sealed record WalkResult(
    WalkStart Seed,
    IReadOnlyList<VisitedAnime> Visited,
    IReadOnlyList<RelationEdge> Followed,
    IReadOnlyList<SkippedEdge> Skipped,
    bool Truncated)
{
    /// <summary>Counts of followed edges by type, for the one-line log.</summary>
    public string FollowedSummary() => Summary(Followed);

    /// <summary>Counts of skipped edges by type, for the one-line log.</summary>
    public string SkippedSummary() => Summary(Skipped.Select(skip => skip.Edge));

    private static string Summary(IEnumerable<RelationEdge> edges)
    {
        var parts = edges.GroupBy(edge => edge.Type).OrderBy(group => group.Key)
            .Select(group => $"{group.Key.ApiName()} {group.Count()}").ToList();
        return parts.Count == 0 ? "none" : string.Join(", ", parts);
    }
}

/// <summary>
///   Breadth-first walk over franchise-joining relations. Edges are taken in both directions (the catalog supplies
///   reversed ones), through anime Shoko has not cached yet whenever another anime records the edge. Pure: no I/O.
/// </summary>
public static class RelationWalker
{
    /// <summary>Walks from <paramref name="start"/>.</summary>
    public static WalkResult Walk(WalkStart start, IAnimeCatalog catalog, WalkPolicy policy)
    {
        ArgumentNullException.ThrowIfNull(catalog);
        ArgumentNullException.ThrowIfNull(policy);

        // First route to each anime (what the result reports), and every hop state it was reached in that no other
        // state beats in both kinds of hops: a route with fewer side hops but more chain hops can still reach anime
        // the first route cannot, so both are walked.
        var first = new Dictionary<int, VisitedAnime>();
        var states = new Dictionary<int, List<(int Chain, int Side)>>();
        var order = new List<int>();
        var followed = new List<RelationEdge>();
        var skipped = new List<SkippedEdge>();
        var seenSkips = new HashSet<RelationEdge>();
        var seenFollowed = new HashSet<(int, int)>();
        var queue = new Queue<(int Aid, int Chain, int Side)>();
        var truncated = false;

        first[start.Aid] = new VisitedAnime(start.Aid, start.ChainHops, start.SideHops, null);
        states[start.Aid] = [(start.ChainHops, start.SideHops)];
        order.Add(start.Aid);
        queue.Enqueue((start.Aid, start.ChainHops, start.SideHops));

        while (queue.Count > 0)
        {
            var node = queue.Dequeue();
            if (!states[node.Aid].Contains((node.Chain, node.Side)))
                continue; // replaced by a better state after it was queued

            foreach (var edge in catalog.Relations(node.Aid))
            {
                if (!policy.Follows(edge.Type))
                {
                    Skip(edge, SkipReason.TypeNotFollowed);
                    continue;
                }

                var isChain = edge.Type.Class() == RelationClass.Chain;
                var chain = node.Chain + (isChain ? 1 : 0);
                var side = node.Side + (isChain ? 0 : 1);
                if (chain > policy.ChainDepth || side > policy.SideDepth)
                {
                    if (!first.ContainsKey(edge.RelatedAid))
                        Skip(edge, SkipReason.DepthLimit);
                    continue;
                }

                if (states.TryGetValue(edge.RelatedAid, out var known))
                {
                    AddFollowed(edge);
                    if (known.Any(state => state.Chain <= chain && state.Side <= side))
                        continue; // nothing new to gain from this route
                    known.RemoveAll(state => state.Chain >= chain && state.Side >= side);
                    known.Add((chain, side));
                    queue.Enqueue((edge.RelatedAid, chain, side));
                    continue;
                }

                if (first.Count >= policy.MaxNodes)
                {
                    truncated = true;
                    Skip(edge, SkipReason.NodeLimit);
                    continue;
                }

                first[edge.RelatedAid] = new VisitedAnime(edge.RelatedAid, chain, side, edge);
                states[edge.RelatedAid] = [(chain, side)];
                order.Add(edge.RelatedAid);
                AddFollowed(edge);
                queue.Enqueue((edge.RelatedAid, chain, side));
            }
        }

        // A depth-limit skip recorded on one route no longer applies when another route reached the anime.
        skipped.RemoveAll(skip => skip.Reason == SkipReason.DepthLimit && first.ContainsKey(skip.Edge.RelatedAid));
        return new WalkResult(start, order.Select(aid => first[aid]).ToList(), followed, skipped, truncated);

        void Skip(RelationEdge edge, SkipReason reason)
        {
            // One entry per pair: the reversed copy seen from the other end is the same relation.
            if (seenSkips.Contains(edge.Reversed()) || !seenSkips.Add(edge))
                return;
            skipped.Add(new SkippedEdge(edge, reason));
        }

        void AddFollowed(RelationEdge edge)
        {
            var key = edge.Aid < edge.RelatedAid ? (edge.Aid, edge.RelatedAid) : (edge.RelatedAid, edge.Aid);
            if (seenFollowed.Add(key))
                followed.Add(edge);
        }
    }
}
