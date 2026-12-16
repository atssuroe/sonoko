using System;
using System.Collections.Generic;
using System.Linq;

namespace Sonoko.Plugin.Core;

/// <summary>Where a fetch request stands.</summary>
public enum RequestStatus
{
    /// <summary>Handed to Shoko's AniDB queue; waiting for the anime to arrive.</summary>
    Pending,

    /// <summary>Held back while Shoko has AniDB suspended (a ban or rate limit); handed to Shoko when it ends.</summary>
    Deferred,

    /// <summary>Shoko has stored the anime.</summary>
    Done,
}

/// <summary>One requested anime, with the walk state it was reached in so the walk can continue from it on arrival.</summary>
/// <param name="Aid">AniDB anime ID.</param>
/// <param name="RequestedAt">When it was requested (UTC).</param>
/// <param name="Status">Where it stands.</param>
/// <param name="SeedAid">The anime whose walk asked for it.</param>
/// <param name="ChainHops">Prequel / sequel hops from that seed.</param>
/// <param name="SideHops">Side hops from that seed.</param>
/// <param name="DoneAt">When Shoko stored it (UTC).</param>
public sealed record RequestEntry(int Aid, DateTime RequestedAt, RequestStatus Status, int SeedAid, int ChainHops, int SideHops, DateTime? DoneAt = null);

/// <summary>Counters for the status endpoint.</summary>
/// <param name="Requested24h">Requests made in the last 24 hours.</param>
/// <param name="Pending">Requests waiting on Shoko (handed over or deferred).</param>
/// <param name="Deferred">Requests held back while AniDB is suspended.</param>
/// <param name="Done24h">Requested anime that arrived in the last 24 hours.</param>
/// <param name="Total">Entries in the ledger.</param>
public sealed record LedgerCounts(int Requested24h, int Pending, int Deferred, int Done24h, int Total);

/// <summary>
///   Every anime the plugin asked Shoko to fetch, so nothing is asked twice within <c>stale_days</c> (bible step 4),
///   and the list behind <c>GET /pending</c>. Thread-safe. The plugin persists <see cref="Snapshot"/> as JSON.
/// </summary>
public sealed class RequestLedger
{
    private readonly object _lock = new();
    private readonly Dictionary<int, RequestEntry> _entries = new();

    /// <summary>Raised after any change (outside the lock), so the owner can schedule a save.</summary>
    public event EventHandler? Changed;

    /// <summary>The entry for <paramref name="aid"/>, if any.</summary>
    public RequestEntry? Get(int aid)
    {
        lock (_lock)
            return _entries.GetValueOrDefault(aid);
    }

    /// <summary>Whether <paramref name="aid"/> was requested less than <paramref name="staleDays"/> days ago.</summary>
    public bool WasRequestedWithin(int aid, DateTime now, int staleDays)
    {
        lock (_lock)
            return _entries.TryGetValue(aid, out var entry) && entry.RequestedAt > now - TimeSpan.FromDays(staleDays);
    }

    /// <summary>Adds or replaces an entry.</summary>
    public void Record(RequestEntry entry)
    {
        lock (_lock)
            _entries[entry.Aid] = entry;
        Changed?.Invoke(this, EventArgs.Empty);
    }

    /// <summary>Marks a pending or deferred request done. Returns the entry as it was, or null when it was not waiting.</summary>
    public RequestEntry? MarkDone(int aid, DateTime now)
    {
        RequestEntry? previous;
        lock (_lock)
        {
            if (!_entries.TryGetValue(aid, out previous) || previous.Status == RequestStatus.Done)
                return null;
            _entries[aid] = previous with { Status = RequestStatus.Done, DoneAt = now };
        }

        Changed?.Invoke(this, EventArgs.Empty);
        return previous;
    }

    /// <summary>Requests not yet stored by Shoko, oldest first.</summary>
    public IReadOnlyList<RequestEntry> Waiting()
    {
        lock (_lock)
            return _entries.Values.Where(entry => entry.Status != RequestStatus.Done).OrderBy(entry => entry.RequestedAt).ThenBy(entry => entry.Aid).ToList();
    }

    /// <summary>Counters for the status page.</summary>
    public LedgerCounts Counts(DateTime now)
    {
        var since = now - TimeSpan.FromHours(24);
        lock (_lock)
        {
            return new LedgerCounts(
                _entries.Values.Count(entry => entry.RequestedAt > since),
                _entries.Values.Count(entry => entry.Status != RequestStatus.Done),
                _entries.Values.Count(entry => entry.Status == RequestStatus.Deferred),
                _entries.Values.Count(entry => entry.Status == RequestStatus.Done && entry.DoneAt > since),
                _entries.Count);
        }
    }

    /// <summary>
    ///   Drops entries requested more than <paramref name="staleDays"/> days ago, done or not: a request Shoko never
    ///   answered may then be made again. Deferred entries stay until AniDB is available again. Returns how many were dropped.
    /// </summary>
    public int Prune(DateTime now, int staleDays)
    {
        var cutoff = now - TimeSpan.FromDays(staleDays);
        int removed;
        lock (_lock)
        {
            var old = _entries.Values.Where(entry => entry.RequestedAt <= cutoff && entry.Status != RequestStatus.Deferred).Select(entry => entry.Aid).ToList();
            foreach (var aid in old)
                _entries.Remove(aid);
            removed = old.Count;
        }

        if (removed > 0)
            Changed?.Invoke(this, EventArgs.Empty);
        return removed;
    }

    /// <summary>Every entry, ordered by anime ID, for saving.</summary>
    public IReadOnlyList<RequestEntry> Snapshot()
    {
        lock (_lock)
            return _entries.Values.OrderBy(entry => entry.Aid).ToList();
    }

    /// <summary>Replaces the contents with saved entries.</summary>
    public void Load(IEnumerable<RequestEntry> entries)
    {
        lock (_lock)
        {
            _entries.Clear();
            foreach (var entry in entries)
                _entries[entry.Aid] = entry;
        }
    }
}
