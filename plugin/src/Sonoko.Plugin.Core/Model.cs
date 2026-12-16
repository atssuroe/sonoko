using System;
using System.Collections.Generic;

namespace Sonoko.Plugin.Core;

/// <summary>
///   AniDB's relation types, read from the side of the anime that holds the relation (design bible, "AniDB relation
///   types"). <c>Sequel</c> on anime A means "the related anime is A's sequel".
/// </summary>
public enum Relation
{
    /// <summary>The related anime continues this one.</summary>
    Sequel,

    /// <summary>This anime continues the related one.</summary>
    Prequel,

    /// <summary>The related anime is a side story of this one.</summary>
    SideStory,

    /// <summary>The related anime is this one's main story (AniDB "Parent Story"; Shoko calls it MainStory).</summary>
    ParentStory,

    /// <summary>The related anime summarises this one.</summary>
    Summary,

    /// <summary>The related anime is the full story this one summarises.</summary>
    FullStory,

    /// <summary>The same story told again (remake, re-telling).</summary>
    AlternativeVersion,

    /// <summary>The same base story in another setting. Never joins a franchise.</summary>
    AlternativeSetting,

    /// <summary>Another story in the same setting. Never joins a franchise.</summary>
    SameSetting,

    /// <summary>Shares characters (deprecated on AniDB). Never joins a franchise.</summary>
    Character,

    /// <summary>Anything else. Never joins a franchise.</summary>
    Other,
}

/// <summary>How the walk treats a relation.</summary>
public enum RelationClass
{
    /// <summary>Prequel / sequel: limited by the chain depth.</summary>
    Chain,

    /// <summary>Side story, parent story, summary, full story and (when allowed) alternative version: limited by the side depth.</summary>
    Side,

    /// <summary>Alternative setting, same setting, character, other: never followed.</summary>
    Loose,
}

/// <summary>Helpers for <see cref="Relation"/>.</summary>
public static class RelationExtensions
{
    /// <summary>The same relation read from the other anime's side.</summary>
    public static Relation Reverse(this Relation relation) => relation switch
    {
        Relation.Sequel => Relation.Prequel,
        Relation.Prequel => Relation.Sequel,
        Relation.SideStory => Relation.ParentStory,
        Relation.ParentStory => Relation.SideStory,
        Relation.Summary => Relation.FullStory,
        Relation.FullStory => Relation.Summary,
        _ => relation,
    };

    /// <summary>Which depth limit applies.</summary>
    public static RelationClass Class(this Relation relation) => relation switch
    {
        Relation.Sequel or Relation.Prequel => RelationClass.Chain,
        Relation.SideStory or Relation.ParentStory or Relation.Summary or Relation.FullStory or Relation.AlternativeVersion => RelationClass.Side,
        _ => RelationClass.Loose,
    };

    /// <summary>The name used in the plugin's API and settings (snake case, as in the design bible).</summary>
    public static string ApiName(this Relation relation) => relation switch
    {
        Relation.Sequel => "sequel",
        Relation.Prequel => "prequel",
        Relation.SideStory => "side_story",
        Relation.ParentStory => "parent_story",
        Relation.Summary => "summary",
        Relation.FullStory => "full_story",
        Relation.AlternativeVersion => "alternative_version",
        Relation.AlternativeSetting => "alternative_setting",
        Relation.SameSetting => "same_setting",
        Relation.Character => "character",
        _ => "other",
    };

    /// <summary>Parses an <see cref="ApiName"/>; also accepts the enum name.</summary>
    public static bool TryParseApiName(string? text, out Relation relation)
    {
        foreach (var value in Enum.GetValues<Relation>())
        {
            if (string.Equals(value.ApiName(), text?.Trim(), StringComparison.OrdinalIgnoreCase)
                || string.Equals(value.ToString(), text?.Trim(), StringComparison.OrdinalIgnoreCase))
            {
                relation = value;
                return true;
            }
        }

        relation = Relation.Other;
        return false;
    }
}

/// <summary>AniDB anime types (design bible, "AniDB anime types").</summary>
public enum AnimeKind
{
    /// <summary>TV Series.</summary>
    TvSeries,

    /// <summary>Web.</summary>
    Web,

    /// <summary>OVA.</summary>
    Ova,

    /// <summary>TV Special.</summary>
    TvSpecial,

    /// <summary>Movie.</summary>
    Movie,

    /// <summary>Music Video.</summary>
    MusicVideo,

    /// <summary>Other, or not known yet.</summary>
    Other,
}

/// <summary>Helpers for <see cref="AnimeKind"/>.</summary>
public static class AnimeKindExtensions
{
    /// <summary>The name used in the API and in Sonoko's <c>anidb_anime.type</c> column.</summary>
    public static string ApiName(this AnimeKind kind) => kind switch
    {
        AnimeKind.TvSeries => "tv_series",
        AnimeKind.Web => "web",
        AnimeKind.Ova => "ova",
        AnimeKind.TvSpecial => "tv_special",
        AnimeKind.Movie => "movie",
        AnimeKind.MusicVideo => "music_video",
        _ => "other",
    };
}

/// <summary>A relation of <see cref="Aid"/> to <see cref="RelatedAid"/>, read from <see cref="Aid"/>'s side.</summary>
/// <param name="Aid">The anime holding the relation.</param>
/// <param name="RelatedAid">The related anime.</param>
/// <param name="Type">The relation type.</param>
public readonly record struct RelationEdge(int Aid, int RelatedAid, Relation Type)
{
    /// <summary>The same edge read from the related anime's side.</summary>
    public RelationEdge Reversed() => new(RelatedAid, Aid, Type.Reverse());

    /// <inheritdoc />
    public override string ToString() => $"{Aid} -{Type.ApiName()}-> {RelatedAid}";
}

/// <summary>One title of an anime.</summary>
/// <param name="Kind">main, official, short, synonym, card or kana.</param>
/// <param name="Language">ISO-style language code as Shoko gives it (<c>x-jat</c> for romaji, <c>en</c>, <c>ja</c>…).</param>
/// <param name="Title">The text.</param>
public sealed record TitleInfo(string Kind, string Language, string Title);

/// <summary>
///   A date that may be missing its day or month (AniDB's <c>2026-10-??</c>). Kept as text in the API in the same
///   form; compared by the first day it could be.
/// </summary>
/// <param name="Year">Year.</param>
/// <param name="Month">Month, or null.</param>
/// <param name="Day">Day, or null.</param>
public readonly record struct PartialDate(int Year, int? Month, int? Day)
{
    /// <summary>Whether day and month are known.</summary>
    public bool IsComplete => Month is not null && Day is not null;

    /// <summary>The first day the date could be.</summary>
    public DateOnly Earliest => new(Year, Month ?? 1, Day ?? 1);

    /// <summary><c>2026-10-05</c>, <c>2026-10-??</c> or <c>2026-??-??</c>.</summary>
    public override string ToString()
        => FormattableString.Invariant($"{Year:0000}-{(Month is { } m ? m.ToString("00", System.Globalization.CultureInfo.InvariantCulture) : "??")}-{(Day is { } d ? d.ToString("00", System.Globalization.CultureInfo.InvariantCulture) : "??")}");
}

/// <summary>What the plugin knows about one AniDB anime that Shoko has cached.</summary>
/// <param name="Aid">AniDB anime ID.</param>
/// <param name="Kind">Anime type.</param>
/// <param name="MainTitle">AniDB main title.</param>
/// <param name="Titles">Every title.</param>
/// <param name="StartDate">First air date.</param>
/// <param name="EndDate">Last air date.</param>
/// <param name="RegularEpisodes">Regular episode count (0 when unknown).</param>
/// <param name="SpecialEpisodes">Special episode count.</param>
/// <param name="Restricted">AniDB's 18+ flag.</param>
/// <param name="ShokoSeriesId">The Shoko series, or null when the anime is cached but not in the collection.</param>
/// <param name="LastRefreshedAt">When Shoko last refreshed it from AniDB (UTC), if known.</param>
public sealed record AnimeInfo(
    int Aid,
    AnimeKind Kind,
    string MainTitle,
    IReadOnlyList<TitleInfo> Titles,
    PartialDate? StartDate,
    PartialDate? EndDate,
    int RegularEpisodes,
    int SpecialEpisodes,
    bool Restricted,
    int? ShokoSeriesId,
    DateTime? LastRefreshedAt);

/// <summary>
///   Read access to Shoko's AniDB cache, as the walk needs it. The plugin implements it over Shoko's services; tests
///   use an in-memory fake.
/// </summary>
public interface IAnimeCatalog
{
    /// <summary>The cached anime, or null when Shoko does not have it.</summary>
    AnimeInfo? Get(int aid);

    /// <summary>
    ///   Every known relation touching <paramref name="aid"/>, read from its side: its own relations, plus relations
    ///   other cached anime hold towards it (reversed), because AniDB data can be one-sided.
    /// </summary>
    IReadOnlyList<RelationEdge> Relations(int aid);

    /// <summary>The main title from Shoko's copy of the AniDB title dump, for anime that are not cached yet.</summary>
    string? TitleFromDump(int aid);
}
