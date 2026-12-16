using System.Collections.Generic;
using System.Linq;

namespace Sonoko.Plugin.Core;

/// <summary>
///   Every AniDB relation Shoko holds, indexed both ways, so a walk can follow an edge that only the far anime
///   records. Rebuilt in full at start and backfill; patched per anime when Shoko refreshes one. Thread-safe.
/// </summary>
public sealed class RelationIndex
{
    private readonly object _lock = new();
    private readonly Dictionary<int, RelationEdge[]> _outgoing = new();
    private readonly Dictionary<int, HashSet<RelationEdge>> _incoming = new();

    /// <summary>How many anime have relations recorded.</summary>
    public int AnimeCount
    {
        get
        {
            lock (_lock)
                return _outgoing.Count;
        }
    }

    /// <summary>How many edges are recorded (one per direction held by AniDB).</summary>
    public int EdgeCount
    {
        get
        {
            lock (_lock)
                return _outgoing.Values.Sum(edges => edges.Length);
        }
    }

    /// <summary>Replaces the relations <paramref name="aid"/> holds. Edges not starting at <paramref name="aid"/> are ignored.</summary>
    public void Set(int aid, IEnumerable<RelationEdge> edges)
    {
        var fresh = edges.Where(edge => edge.Aid == aid && edge.RelatedAid != aid).Distinct().ToArray();
        lock (_lock)
        {
            if (_outgoing.TryGetValue(aid, out var old))
                foreach (var edge in old)
                    if (_incoming.TryGetValue(edge.RelatedAid, out var set))
                        set.Remove(edge);

            if (fresh.Length == 0)
                _outgoing.Remove(aid);
            else
                _outgoing[aid] = fresh;

            foreach (var edge in fresh)
            {
                if (!_incoming.TryGetValue(edge.RelatedAid, out var set))
                    _incoming[edge.RelatedAid] = set = new HashSet<RelationEdge>();
                set.Add(edge);
            }
        }
    }

    /// <summary>Forgets everything.</summary>
    public void Clear()
    {
        lock (_lock)
        {
            _outgoing.Clear();
            _incoming.Clear();
        }
    }

    /// <summary>Whether <paramref name="aid"/>'s own relations are recorded.</summary>
    public bool HasOwnRelations(int aid)
    {
        lock (_lock)
            return _outgoing.ContainsKey(aid);
    }

    /// <summary>
    ///   Every relation touching <paramref name="aid"/>, read from its side, without duplicates. When both anime
    ///   record the pair, the anime's own record wins.
    /// </summary>
    public IReadOnlyList<RelationEdge> Relations(int aid)
    {
        lock (_lock)
        {
            var result = new List<RelationEdge>();
            var seen = new HashSet<(int Related, Relation Type)>();
            if (_outgoing.TryGetValue(aid, out var own))
                foreach (var edge in own)
                    if (seen.Add((edge.RelatedAid, edge.Type)))
                        result.Add(edge);

            if (_incoming.TryGetValue(aid, out var incoming))
                foreach (var edge in incoming.OrderBy(edge => edge.Aid).ThenBy(edge => edge.Type))
                {
                    var reversed = edge.Reversed();
                    if (seen.Add((reversed.RelatedAid, reversed.Type)))
                        result.Add(reversed);
                }

            return result;
        }
    }
}
