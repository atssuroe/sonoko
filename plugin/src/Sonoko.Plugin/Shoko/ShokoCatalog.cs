using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using Shoko.Abstractions.Metadata;
using Shoko.Abstractions.Metadata.Anidb;
using Shoko.Abstractions.Metadata.Anidb.Services;
using Shoko.Abstractions.Metadata.Enums;
using Shoko.Abstractions.Metadata.Services;
using Sonoko.Plugin.Core;

namespace Sonoko.Plugin.Shoko;

/// <summary>
///   <see cref="IAnimeCatalog"/> over Shoko's AniDB cache. Anime facts are read live from <see cref="IMetadataService"/>;
///   relations come from a <see cref="RelationIndex"/> filled once at start (<see cref="LoadAll"/>) and patched when
///   Shoko stores an anime (<see cref="Reload"/>), so a walk never pages through the whole relation table.
/// </summary>
public sealed class ShokoCatalog(IMetadataService metadataService, IAnidbService anidbService) : IAnimeCatalog
{
    private readonly ConcurrentDictionary<int, byte> _loaded = new();
    private volatile bool _ready;

    /// <summary>Every relation Shoko holds, both ways.</summary>
    public RelationIndex Index { get; } = new();

    /// <summary>Whether <see cref="LoadAll"/> has finished once.</summary>
    public bool IsReady => _ready;

    /// <summary>When the last full load finished (UTC).</summary>
    public DateTime? LoadedAt { get; private set; }

    /// <summary>The Shoko ID of an AniDB anime.</summary>
    public static MetadataGuid AnidbGuid(int aid) => new(MetadataSource.AniDB, MetadataEntityType.Series, aid.ToString(System.Globalization.CultureInfo.InvariantCulture));

    /// <inheritdoc />
    public AnimeInfo? Get(int aid) => GetAnime(aid) is { } anime ? ToInfo(anime) : null;

    /// <summary>Shoko's AniDB anime, or null when it is not cached.</summary>
    public IAnidbAnime? GetAnime(int aid) => aid > 0 ? metadataService.GetSeries(AnidbGuid(aid)) as IAnidbAnime : null;

    /// <inheritdoc />
    public IReadOnlyList<RelationEdge> Relations(int aid)
    {
        // An anime stored after the full load and before its event was handled: read its relations now.
        if (!_loaded.ContainsKey(aid) && GetAnime(aid) is { } anime)
            Set(aid, anime);
        return Index.Relations(aid);
    }

    /// <inheritdoc />
    public string? TitleFromDump(int aid)
    {
        if (aid <= 0)
            return null;
        try
        {
            return anidbService.SearchAnimeByID(aid) is { } result ? result.DefaultTitle?.Value ?? result.Title : null;
        }
        catch (Exception)
        {
            return null; // the title dump is a nicety; a broken one must not break the graph
        }
    }

    /// <summary>Re-reads one anime's relations (after Shoko stored or refreshed it). Removes them when it is gone.</summary>
    public void Reload(int aid)
    {
        if (GetAnime(aid) is { } anime)
            Set(aid, anime);
        else
        {
            Index.Set(aid, []);
            _loaded.TryRemove(aid, out _);
        }
    }

    /// <summary>Reads every cached AniDB anime's relations into the index. Returns how many anime were read.</summary>
    public int LoadAll(IProgress<decimal>? progress, CancellationToken token)
    {
        var all = metadataService.GetAllSeriesForSource(MetadataSource.AniDB).OfType<IAnidbAnime>().ToList();
        Index.Clear();
        _loaded.Clear();
        for (var i = 0; i < all.Count; i++)
        {
            token.ThrowIfCancellationRequested();
            Set(all[i].AnidbID, all[i]);
            if (i % 250 == 0)
                progress?.Report(all.Count == 0 ? 100 : 100m * i / all.Count);
        }

        _ready = true;
        LoadedAt = DateTime.UtcNow;
        progress?.Report(100);
        return all.Count;
    }

    private void Set(int aid, IAnidbAnime anime)
    {
        Index.Set(aid, ReadEdges(aid, anime.RelatedSeries));
        _loaded[aid] = 0;
    }

    /// <summary>The AniDB relations of one anime as edges. Relations to other sources (TMDB…) are ignored.</summary>
    internal static IEnumerable<RelationEdge> ReadEdges(int aid, IEnumerable<IRelatedMetadata> relations)
    {
        foreach (var relation in relations)
        {
            if (relation.RelatedID.Source != MetadataSource.AniDB || !relation.RelatedID.TryGetNumericID<int>(out var related) || related <= 0)
                continue;
            yield return new RelationEdge(aid, related, Map(relation.RelationType));
        }
    }

    /// <summary>Shoko's relation type in Sonoko's terms.</summary>
    internal static Relation Map(RelationType type) => type switch
    {
        RelationType.Sequel => Relation.Sequel,
        RelationType.Prequel => Relation.Prequel,
        RelationType.SideStory => Relation.SideStory,
        RelationType.MainStory => Relation.ParentStory,
        RelationType.Summary => Relation.Summary,
        RelationType.FullStory => Relation.FullStory,
        RelationType.AlternativeVersion => Relation.AlternativeVersion,
        RelationType.AlternativeSetting => Relation.AlternativeSetting,
        RelationType.SameSetting => Relation.SameSetting,
        RelationType.SharedCharacters => Relation.Character,
        _ => Relation.Other,
    };

    /// <summary>Shoko's anime type in Sonoko's terms.</summary>
    internal static AnimeKind Map(AnimeType type) => type switch
    {
        AnimeType.TV or AnimeType.TVShort => AnimeKind.TvSeries,
        AnimeType.Web => AnimeKind.Web,
        AnimeType.OVA => AnimeKind.Ova,
        AnimeType.TVSpecial => AnimeKind.TvSpecial,
        AnimeType.Movie => AnimeKind.Movie,
        AnimeType.MusicVideo => AnimeKind.MusicVideo,
        _ => AnimeKind.Other,
    };

    internal static AnimeInfo ToInfo(IAnidbAnime anime)
    {
        var titles = anime.Titles
            .Where(title => !string.IsNullOrWhiteSpace(title.Value))
            .Select(title => new TitleInfo(TitleKind(title.Type), title.LanguageCode ?? "", title.Value))
            .Distinct()
            .ToList();
        var main = anime.Titles.FirstOrDefault(title => title.Type == TitleType.Main)?.Value ?? anime.DefaultTitle?.Value ?? anime.Title;
        var counts = anime.EpisodeCounts;
        return new AnimeInfo(
            anime.AnidbID,
            Map(anime.Type),
            main,
            titles,
            ToDate(anime.AirDate),
            ToDate(anime.EndDate),
            counts?.Episodes ?? 0,
            counts?.Specials ?? 0,
            anime.Restricted,
            anime.ShokoSeriesIDs.Count > 0 ? anime.ShokoSeriesIDs[0] : null,
            anime.LastRefreshedAt is { } refreshed ? DateTime.SpecifyKind(refreshed, refreshed.Kind == DateTimeKind.Unspecified ? DateTimeKind.Utc : refreshed.Kind).ToUniversalTime() : null);
    }

    private static PartialDate? ToDate(PartialDateOnly? date)
        => date is { } value ? new PartialDate(value.Year, value.Month, value.Day) : null;

    private static string TitleKind(TitleType type) => type switch
    {
        TitleType.Main => "main",
        TitleType.Official => "official",
        TitleType.Short => "short",
        TitleType.Synonym => "synonym",
        TitleType.TitleCard => "card",
        TitleType.KanjiReading => "kana",
        _ => "other",
    };
}
