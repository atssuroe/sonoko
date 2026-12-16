using System;
using System.Collections.Generic;
using Sonoko.Plugin.Core;

namespace Sonoko.Plugin.Core.Tests;

/// <summary>An in-memory AniDB cache: anime facts plus a relation index.</summary>
internal sealed class FakeCatalog : IAnimeCatalog
{
    private readonly Dictionary<int, AnimeInfo> _anime = new();
    private readonly Dictionary<int, string> _dump = new();

    public RelationIndex Index { get; } = new();

    public FakeCatalog Anime(int aid, AnimeKind kind = AnimeKind.TvSeries, string? title = null, DateTime? refreshed = null, int? shokoSeriesId = null, string? start = null)
    {
        _anime[aid] = new AnimeInfo(aid, kind, title ?? $"Anime {aid}", [new TitleInfo("main", "x-jat", title ?? $"Anime {aid}")],
            start is null ? null : Parse(start), null, 12, 1, false, shokoSeriesId, refreshed);
        return this;
    }

    public FakeCatalog Dump(int aid, string title)
    {
        _dump[aid] = title;
        return this;
    }

    /// <summary>Records <paramref name="aid"/>'s own relations (as AniDB would on that anime's page).</summary>
    public FakeCatalog Relations(int aid, params (int Related, Relation Type)[] edges)
    {
        var list = new List<RelationEdge>();
        foreach (var (related, type) in edges)
            list.Add(new RelationEdge(aid, related, type));
        Index.Set(aid, list);
        return this;
    }

    public void Remove(int aid) => _anime.Remove(aid);

    public AnimeInfo? Get(int aid) => _anime.GetValueOrDefault(aid);

    public IReadOnlyList<RelationEdge> Relations(int aid) => Index.Relations(aid);

    public string? TitleFromDump(int aid) => _dump.GetValueOrDefault(aid);

    private static PartialDate Parse(string text)
    {
        var parts = text.Split('-');
        return new PartialDate(int.Parse(parts[0]), parts.Length > 1 && parts[1] != "??" ? int.Parse(parts[1]) : null, parts.Length > 2 && parts[2] != "??" ? int.Parse(parts[2]) : null);
    }
}
