using System;
using System.Collections.Generic;
using System.Linq;

namespace Sonoko.Plugin.Core;

/// <summary>Episode counts of a node.</summary>
/// <param name="Regular">Regular episodes.</param>
/// <param name="Special">Specials.</param>
public sealed record EpisodeCountInfo(int Regular, int Special);

/// <summary>One anime in a franchise graph.</summary>
/// <param name="Aid">AniDB anime ID.</param>
/// <param name="Type">Anime type (<see cref="AnimeKindExtensions.ApiName"/>), null when not cached.</param>
/// <param name="Title">Main title, from the cache or the title dump.</param>
/// <param name="Titles">Every title (empty when not cached).</param>
/// <param name="StartDate">First air date (<c>2026-10-??</c> form), if known.</param>
/// <param name="EndDate">Last air date, if known.</param>
/// <param name="Episodes">Episode counts, null when not cached.</param>
/// <param name="Restricted">AniDB's 18+ flag.</param>
/// <param name="Cached">Whether Shoko has the anime's AniDB data.</param>
/// <param name="ShokoSeriesId">The Shoko series when the anime is in the collection.</param>
/// <param name="Pending">Whether the plugin has asked for it and it has not arrived yet.</param>
/// <param name="LastRefreshedAt">When Shoko last refreshed it from AniDB.</param>
public sealed record GraphNode(
    int Aid,
    string? Type,
    string? Title,
    IReadOnlyList<TitleInfo> Titles,
    string? StartDate,
    string? EndDate,
    EpisodeCountInfo? Episodes,
    bool Restricted,
    bool Cached,
    int? ShokoSeriesId,
    bool Pending,
    DateTime? LastRefreshedAt);

/// <summary>A typed relation, read from <see cref="Aid"/>'s side.</summary>
/// <param name="Aid">The anime holding the relation.</param>
/// <param name="RelatedAid">The related anime.</param>
/// <param name="Type">Relation type (<see cref="RelationExtensions.ApiName"/>).</param>
public sealed record GraphEdge(int Aid, int RelatedAid, string Type);

/// <summary>
///   The answer of <c>GET /franchise-graph</c>: the filtered relation closure around an anime in one response.
///   <see cref="Edges"/> are the franchise-joining relations between nodes; <see cref="Links"/> are every other relation
///   of a node (alternative settings, same setting, turned-off types, edges past the side depth), so Sonoko can
///   cross-link franchises.
/// </summary>
/// <param name="Aid">The anime asked about.</param>
/// <param name="Nodes">Every anime in the closure, the asked one first, then in walk order.</param>
/// <param name="Edges">Joining relations between nodes, each pair once.</param>
/// <param name="Links">Other relations of the nodes, each pair once.</param>
/// <param name="Truncated">Whether the node limit cut the closure short.</param>
public sealed record FranchiseGraph(int Aid, IReadOnlyList<GraphNode> Nodes, IReadOnlyList<GraphEdge> Edges, IReadOnlyList<GraphEdge> Links, bool Truncated);

/// <summary>Builds <see cref="FranchiseGraph"/>s from the catalog. Pure.</summary>
public static class FranchiseGraphBuilder
{
    /// <summary>
    ///   The closure around <paramref name="aid"/>. Unlike an import walk, prequel / sequel chains are followed to the
    ///   end (the whole main line); side relations keep the policy's side depth.
    /// </summary>
    public static FranchiseGraph Build(int aid, IAnimeCatalog catalog, WalkPolicy policy, RequestLedger? ledger = null)
    {
        ArgumentNullException.ThrowIfNull(catalog);
        ArgumentNullException.ThrowIfNull(policy);

        var walk = RelationWalker.Walk(new WalkStart(aid), catalog, policy with { ChainDepth = int.MaxValue / 2 });
        var inside = walk.Visited.Select(node => node.Aid).ToHashSet();

        var nodes = walk.Visited.Select(node => Node(node.Aid, catalog, ledger)).ToList();

        var edges = new List<GraphEdge>();
        var links = new List<GraphEdge>();
        var seen = new HashSet<(int, int, Relation)>();
        foreach (var node in walk.Visited)
        {
            foreach (var edge in catalog.Relations(node.Aid))
            {
                // Each relation once: keyed from the lower ID's side.
                var key = edge.Aid < edge.RelatedAid ? (edge.Aid, edge.RelatedAid, edge.Type) : (edge.RelatedAid, edge.Aid, edge.Type.Reverse());
                if (!seen.Add(key))
                    continue;

                var item = new GraphEdge(edge.Aid, edge.RelatedAid, edge.Type.ApiName());
                if (inside.Contains(edge.RelatedAid) && policy.Follows(edge.Type))
                    edges.Add(item);
                else
                    links.Add(item);
            }
        }

        return new FranchiseGraph(aid, nodes, edges, links, walk.Truncated);
    }

    /// <summary>One node, from the cache when Shoko has the anime, else from the title dump.</summary>
    public static GraphNode Node(int aid, IAnimeCatalog catalog, RequestLedger? ledger)
    {
        var pending = ledger?.Get(aid) is { Status: not RequestStatus.Done };
        if (catalog.Get(aid) is not { } anime)
            return new GraphNode(aid, null, catalog.TitleFromDump(aid), [], null, null, null, false, false, null, pending, null);

        return new GraphNode(
            aid,
            anime.Kind.ApiName(),
            anime.MainTitle,
            anime.Titles,
            anime.StartDate?.ToString(),
            anime.EndDate?.ToString(),
            new EpisodeCountInfo(anime.RegularEpisodes, anime.SpecialEpisodes),
            anime.Restricted,
            true,
            anime.ShokoSeriesId,
            pending,
            anime.LastRefreshedAt);
    }
}
