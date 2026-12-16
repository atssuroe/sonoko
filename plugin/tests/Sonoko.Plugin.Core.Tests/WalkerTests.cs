using System;
using System.Linq;
using Sonoko.Plugin.Core;
using Xunit;

namespace Sonoko.Plugin.Core.Tests;

public class WalkerTests
{
    private static readonly WalkPolicy Defaults = new();

    private static int[] Reached(WalkResult walk) => walk.Visited.Select(node => node.Aid).ToArray();

    [Fact]
    public void Follows_prequel_and_sequel_but_not_other()
    {
        var catalog = new FakeCatalog()
            .Anime(10)
            .Relations(10, (9, Relation.Prequel), (11, Relation.Sequel), (500, Relation.Other));

        var walk = RelationWalker.Walk(new WalkStart(10), catalog, Defaults);

        Assert.Equal([10, 9, 11], Reached(walk));
        var skip = Assert.Single(walk.Skipped);
        Assert.Equal(500, skip.Edge.RelatedAid);
        Assert.Equal(SkipReason.TypeNotFollowed, skip.Reason);
    }

    [Theory]
    [InlineData(Relation.AlternativeSetting)]
    [InlineData(Relation.SameSetting)]
    [InlineData(Relation.Character)]
    [InlineData(Relation.Other)]
    public void Loose_relations_are_never_followed_even_when_listed(Relation loose)
    {
        var catalog = new FakeCatalog().Anime(1).Relations(1, (2, loose));
        var policy = Defaults with { Types = Enum.GetValues<Relation>().ToHashSet() };

        Assert.Equal([1], Reached(RelationWalker.Walk(new WalkStart(1), catalog, policy)));
    }

    [Fact]
    public void Alternative_version_joins_only_when_enabled()
    {
        var catalog = new FakeCatalog().Anime(1).Relations(1, (2, Relation.AlternativeVersion));

        Assert.Equal([1], Reached(RelationWalker.Walk(new WalkStart(1), catalog, Defaults)));
        var withAlt = Defaults with { Types = WalkPolicy.DefaultTypes.Append(Relation.AlternativeVersion).ToHashSet() };
        Assert.Equal([1, 2], Reached(RelationWalker.Walk(new WalkStart(1), catalog, withAlt)));
    }

    [Fact]
    public void One_sided_relations_are_followed_from_the_other_end()
    {
        // Only the sequel records the pair; walking from the first season must still find it.
        var catalog = new FakeCatalog().Anime(1).Anime(2).Relations(2, (1, Relation.Prequel));

        var walk = RelationWalker.Walk(new WalkStart(1), catalog, Defaults);

        Assert.Equal([1, 2], Reached(walk));
        Assert.Equal(new RelationEdge(1, 2, Relation.Sequel), walk.Visited[1].Via);
    }

    [Fact]
    public void Chain_depth_limits_prequel_sequel_hops()
    {
        var catalog = new FakeCatalog();
        for (var aid = 1; aid < 10; aid++)
            catalog.Relations(aid, (aid + 1, Relation.Sequel));

        var walk = RelationWalker.Walk(new WalkStart(1), catalog, Defaults with { ChainDepth = 3 });

        Assert.Equal([1, 2, 3, 4], Reached(walk));
        var skip = Assert.Single(walk.Skipped);
        Assert.Equal(new RelationEdge(4, 5, Relation.Sequel), skip.Edge);
        Assert.Equal(SkipReason.DepthLimit, skip.Reason);
    }

    [Fact]
    public void Side_stories_are_followed_one_hop_and_not_their_own_side_stories()
    {
        var catalog = new FakeCatalog()
            .Relations(1, (2, Relation.SideStory), (3, Relation.Sequel))
            .Relations(2, (20, Relation.SideStory))
            .Relations(3, (30, Relation.Summary));

        var walk = RelationWalker.Walk(new WalkStart(1), catalog, Defaults);

        Assert.Equal([1, 2, 3, 30], Reached(walk));
        Assert.Contains(walk.Skipped, skip => skip.Edge.RelatedAid == 20 && skip.Reason == SkipReason.DepthLimit);
    }

    [Fact]
    public void Importing_a_side_story_walks_up_to_its_parent_and_the_parent_main_line()
    {
        var catalog = new FakeCatalog()
            .Relations(50, (1, Relation.ParentStory))
            .Relations(1, (2, Relation.Sequel))
            .Relations(2, (3, Relation.Sequel));

        Assert.Equal([50, 1, 2, 3], Reached(RelationWalker.Walk(new WalkStart(50), catalog, Defaults)));
    }

    [Fact]
    public void A_shorter_route_found_later_gives_an_anime_its_full_budget()
    {
        // 4 is reached first as 1's side story (side budget used up), then again through the chain 1 -> 2 -> 4 with
        // the side budget free, so 4's own side story is reached too.
        var catalog = new FakeCatalog()
            .Relations(1, (4, Relation.SideStory), (2, Relation.Sequel))
            .Relations(2, (4, Relation.Prequel))
            .Relations(4, (40, Relation.SideStory));

        var walk = RelationWalker.Walk(new WalkStart(1), catalog, Defaults);

        Assert.Contains(40, Reached(walk));
        Assert.DoesNotContain(walk.Skipped, skip => skip.Edge.RelatedAid == 40);
    }

    [Fact]
    public void A_continued_walk_keeps_the_hops_already_used()
    {
        var catalog = new FakeCatalog().Relations(5, (6, Relation.Sequel), (7, Relation.SideStory));

        var walk = RelationWalker.Walk(new WalkStart(5, ChainHops: 5, SideHops: 1), catalog, Defaults);

        Assert.Equal([5], Reached(walk));
        Assert.Equal(2, walk.Skipped.Count);
    }

    [Fact]
    public void Node_limit_stops_the_walk_and_says_so()
    {
        var catalog = new FakeCatalog().Relations(1, Enumerable.Range(2, 10).Select(aid => (aid, Relation.SideStory)).ToArray());

        var walk = RelationWalker.Walk(new WalkStart(1), catalog, Defaults with { MaxNodes = 4 });

        Assert.True(walk.Truncated);
        Assert.Equal(4, walk.Visited.Count);
    }

    [Fact]
    public void Cycles_terminate()
    {
        var catalog = new FakeCatalog()
            .Relations(1, (2, Relation.Sequel))
            .Relations(2, (3, Relation.Sequel))
            .Relations(3, (1, Relation.Sequel));

        Assert.Equal([1, 2, 3], Reached(RelationWalker.Walk(new WalkStart(1), catalog, Defaults)).Order().ToArray());
    }

    [Fact]
    public void Summaries_list_followed_and_skipped_types()
    {
        var catalog = new FakeCatalog().Relations(10, (9, Relation.Prequel), (11, Relation.Sequel), (500, Relation.Other));

        var walk = RelationWalker.Walk(new WalkStart(10), catalog, Defaults);

        Assert.Equal("sequel 1, prequel 1", walk.FollowedSummary());
        Assert.Equal("other 1", walk.SkippedSummary());
    }
}
