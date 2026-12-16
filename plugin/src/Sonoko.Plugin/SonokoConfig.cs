using System.Collections.Generic;
using System.ComponentModel;
using System.ComponentModel.DataAnnotations;
using Shoko.Abstractions.Config;
using Shoko.Abstractions.UI.Attributes;
using Sonoko.Plugin.Core;

namespace Sonoko.Plugin;

/// <summary>
///   The plugin's settings (design bible, companion plugin "Settings"). Shoko 6.0's Web UI renders no page for a
///   plugin's configuration, so the plugin's own page (<c>/plugin/sonoko</c>) edits them through the admin API.
/// </summary>
public class SonokoConfig : IPluginConfiguration
{
    /// <summary>Master switch. Off: imports are not walked and nothing is fetched. The API keeps answering.</summary>
    [SectionName("General")]
    [Display(Name = "Enabled", Description = "Fetch the AniDB data of related anime when a series is imported or refreshed.")]
    [DefaultValue(true)]
    public bool Enabled { get; set; } = true;

    /// <summary>Log what would be fetched and queue nothing.</summary>
    [SectionName("General")]
    [Display(Name = "Dry run", Description = "Log every anime that would be fetched, and queue nothing in Shoko.")]
    [DefaultValue(false)]
    public bool DryRun { get; set; }

    /// <summary>Follow Sequel relations.</summary>
    [SectionName("Relations")]
    [Display(Name = "Sequel")]
    [DefaultValue(true)]
    public bool FollowSequel { get; set; } = true;

    /// <summary>Follow Prequel relations.</summary>
    [SectionName("Relations")]
    [Display(Name = "Prequel")]
    [DefaultValue(true)]
    public bool FollowPrequel { get; set; } = true;

    /// <summary>Follow Side Story relations.</summary>
    [SectionName("Relations")]
    [Display(Name = "Side story")]
    [DefaultValue(true)]
    public bool FollowSideStory { get; set; } = true;

    /// <summary>Follow Parent Story relations (up from a side story).</summary>
    [SectionName("Relations")]
    [Display(Name = "Parent story")]
    [DefaultValue(true)]
    public bool FollowParentStory { get; set; } = true;

    /// <summary>Follow Summary relations.</summary>
    [SectionName("Relations")]
    [Display(Name = "Summary")]
    [DefaultValue(true)]
    public bool FollowSummary { get; set; } = true;

    /// <summary>Follow Full Story relations (up from a summary).</summary>
    [SectionName("Relations")]
    [Display(Name = "Full story")]
    [DefaultValue(true)]
    public bool FollowFullStory { get; set; } = true;

    /// <summary>Also follow Alternative Version (remakes, re-tellings). Off by default, as in Sonoko's franchise policy.</summary>
    [SectionName("Relations")]
    [Display(Name = "Alternative version", Description = "Remakes and re-tellings. Off by default: they start their own franchise in Sonoko.")]
    [DefaultValue(false)]
    public bool FollowAlternativeVersion { get; set; }

    /// <summary>Prequel / sequel hops from the imported anime.</summary>
    [SectionName("Limits")]
    [Display(Name = "Chain depth", Description = "Prequel and sequel hops to follow from an imported anime (0 to 10).")]
    [DefaultValue(5)]
    [Range(0, 10)]
    public int ChainDepth { get; set; } = 5;

    /// <summary>Side story, parent story, summary, full story and alternative version hops.</summary>
    [SectionName("Limits")]
    [Display(Name = "Side depth", Description = "Side story, parent story, summary and full story hops to follow (0 to 3).")]
    [DefaultValue(1)]
    [Range(0, 3)]
    public int SideDepth { get; set; } = 1;

    /// <summary>A cached anime older than this is refreshed; a request younger than this is not repeated.</summary>
    [SectionName("Limits")]
    [Display(Name = "Stale after (days)", Description = "Refresh a related anime Shoko has cached for longer than this, and never ask twice within it.")]
    [DefaultValue(30)]
    [Range(1, 365)]
    public int StaleDays { get; set; } = 30;

    /// <summary>Most anime requested from one import.</summary>
    [SectionName("Limits")]
    [Display(Name = "Max requests per import", Description = "Stop queuing after this many anime from one import, and log a warning.")]
    [DefaultValue(40)]
    [Range(1, 500)]
    public int MaxPerImport { get; set; } = 40;

    /// <summary>The relation types switched on.</summary>
    public IReadOnlySet<Relation> EnabledRelations()
    {
        var types = new HashSet<Relation>();
        if (FollowSequel)
            types.Add(Relation.Sequel);
        if (FollowPrequel)
            types.Add(Relation.Prequel);
        if (FollowSideStory)
            types.Add(Relation.SideStory);
        if (FollowParentStory)
            types.Add(Relation.ParentStory);
        if (FollowSummary)
            types.Add(Relation.Summary);
        if (FollowFullStory)
            types.Add(Relation.FullStory);
        if (FollowAlternativeVersion)
            types.Add(Relation.AlternativeVersion);
        return types;
    }

    /// <summary>The walk policy these settings describe.</summary>
    public WalkPolicy ToWalkPolicy() => new() { Types = EnabledRelations(), ChainDepth = ChainDepth, SideDepth = SideDepth };

    /// <summary>The fetch limits these settings describe.</summary>
    public FetchPolicy ToFetchPolicy(bool includeSeed) => new(StaleDays, MaxPerImport, includeSeed);
}
