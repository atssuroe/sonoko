using System;
using System.Diagnostics;
using System.Linq;
using Sonoko.Plugin.Core;
using Xunit;

namespace Sonoko.Plugin.Core.Tests;

public class LedgerTests
{
    private static readonly DateTime Now = new(2026, 12, 16, 12, 0, 0, DateTimeKind.Utc);

    [Fact]
    public void Done_entries_keep_the_walk_state_and_leave_the_waiting_list()
    {
        var ledger = new RequestLedger();
        var changes = 0;
        ledger.Changed += (_, _) => changes++;
        ledger.Record(new RequestEntry(11, Now.AddHours(-1), RequestStatus.Pending, 10, 1, 0));
        ledger.Record(new RequestEntry(12, Now.AddHours(-2), RequestStatus.Deferred, 10, 2, 0));

        Assert.Equal([12, 11], ledger.Waiting().Select(entry => entry.Aid).ToArray());
        var previous = ledger.MarkDone(11, Now);

        Assert.Equal(1, previous!.ChainHops);
        Assert.Null(ledger.MarkDone(11, Now));
        Assert.Null(ledger.MarkDone(99, Now));
        Assert.Equal([12], ledger.Waiting().Select(entry => entry.Aid).ToArray());
        Assert.Equal(new LedgerCounts(2, 1, 1, 1, 2), ledger.Counts(Now));
        Assert.Equal(3, changes);
    }

    [Fact]
    public void Prune_drops_old_entries_but_keeps_deferred_ones()
    {
        var ledger = new RequestLedger();
        ledger.Record(new RequestEntry(1, Now.AddDays(-40), RequestStatus.Done, 1, 0, 0, Now.AddDays(-40)));
        ledger.Record(new RequestEntry(2, Now.AddDays(-40), RequestStatus.Pending, 1, 0, 0));
        ledger.Record(new RequestEntry(3, Now.AddDays(-40), RequestStatus.Deferred, 1, 0, 0));
        ledger.Record(new RequestEntry(4, Now.AddDays(-1), RequestStatus.Pending, 1, 0, 0));

        Assert.Equal(2, ledger.Prune(Now, 30));
        Assert.Equal([3, 4], ledger.Snapshot().Select(entry => entry.Aid).ToArray());
    }
}

public class GraphTests
{
    /// <summary>The bible's illustrative franchise: TV, a movie during the run, an OVA, a second season, an announced final.</summary>
    private static FakeCatalog Example()
        => new FakeCatalog()
            .Anime(100, AnimeKind.TvSeries, "Example", start: "2020-04-05", shokoSeriesId: 7)
            .Anime(101, AnimeKind.Movie, "Example: The Movie", start: "2020-08-??")
            .Anime(102, AnimeKind.Ova, "Example OVA", start: "2021-03-01")
            .Anime(103, AnimeKind.TvSeries, "Example 2nd Season", start: "2021-10-02")
            .Dump(104, "Example Final")
            .Relations(100, (101, Relation.SideStory), (102, Relation.SideStory), (103, Relation.Sequel), (900, Relation.SameSetting))
            .Relations(103, (100, Relation.Prequel), (104, Relation.Sequel));

    [Fact]
    public void Five_entry_franchise_comes_back_with_typed_edges_in_one_answer()
    {
        var ledger = new RequestLedger();
        ledger.Record(new RequestEntry(104, DateTime.UtcNow, RequestStatus.Pending, 100, 2, 0));

        var graph = FranchiseGraphBuilder.Build(100, Example(), new WalkPolicy(), ledger);

        Assert.Equal([100, 101, 102, 103, 104], graph.Nodes.Select(node => node.Aid).ToArray());
        Assert.Equal(4, graph.Edges.Count);
        Assert.Contains(new GraphEdge(100, 103, "sequel"), graph.Edges);
        Assert.Contains(new GraphEdge(103, 104, "sequel"), graph.Edges);
        Assert.Equal(new GraphEdge(100, 900, "same_setting"), Assert.Single(graph.Links));

        var movie = graph.Nodes.Single(node => node.Aid == 101);
        Assert.Equal("movie", movie.Type);
        Assert.Equal("2020-08-??", movie.StartDate);
        Assert.Equal(7, graph.Nodes[0].ShokoSeriesId);

        var announced = graph.Nodes.Single(node => node.Aid == 104);
        Assert.False(announced.Cached);
        Assert.True(announced.Pending);
        Assert.Equal("Example Final", announced.Title);
        Assert.Null(announced.Episodes);
    }

    [Fact]
    public void Graph_follows_the_whole_main_line_whatever_the_chain_depth()
    {
        var catalog = new FakeCatalog();
        for (var aid = 1; aid < 20; aid++)
            catalog.Relations(aid, (aid + 1, Relation.Sequel));

        var graph = FranchiseGraphBuilder.Build(10, catalog, new WalkPolicy { ChainDepth = 2 });

        Assert.Equal(20, graph.Nodes.Count);
        Assert.Equal(19, graph.Edges.Count);
    }

    [Fact]
    public void Graph_is_fast_on_a_large_library()
    {
        // 1,500 franchises of five entries each, cross-linked loosely: well past a 1,500-series database.
        var catalog = new FakeCatalog();
        for (var franchise = 0; franchise < 1500; franchise++)
        {
            var first = franchise * 10 + 1;
            for (var entry = 0; entry < 5; entry++)
                catalog.Anime(first + entry, shokoSeriesId: first + entry);
            catalog.Relations(first, (first + 1, Relation.Sequel), (first + 2, Relation.SideStory), (first + 3, Relation.Summary), (first + 10, Relation.Other));
            catalog.Relations(first + 1, (first + 4, Relation.Sequel));
        }

        FranchiseGraphBuilder.Build(1, catalog, new WalkPolicy()); // warm up the JIT
        var timer = Stopwatch.StartNew();
        var graph = FranchiseGraphBuilder.Build(7501, catalog, new WalkPolicy());
        timer.Stop();

        Assert.Equal(5, graph.Nodes.Count);
        Assert.True(timer.ElapsedMilliseconds < 200, $"took {timer.ElapsedMilliseconds} ms");
    }
}

public class IndexTests
{
    [Fact]
    public void Replacing_an_anime_relations_updates_the_reverse_side()
    {
        var index = new RelationIndex();
        index.Set(1, [new RelationEdge(1, 2, Relation.Sequel)]);
        Assert.Equal([new RelationEdge(2, 1, Relation.Prequel)], index.Relations(2));

        index.Set(1, [new RelationEdge(1, 3, Relation.Sequel)]);
        Assert.Empty(index.Relations(2));
        Assert.Equal(1, index.EdgeCount);
    }

    [Fact]
    public void A_pair_recorded_on_both_sides_is_listed_once()
    {
        var index = new RelationIndex();
        index.Set(1, [new RelationEdge(1, 2, Relation.Sequel)]);
        index.Set(2, [new RelationEdge(2, 1, Relation.Prequel)]);

        Assert.Single(index.Relations(1));
        Assert.Single(index.Relations(2));
    }

    [Theory]
    [InlineData("side_story", Relation.SideStory)]
    [InlineData("ParentStory", Relation.ParentStory)]
    [InlineData(" sequel ", Relation.Sequel)]
    public void Relation_names_parse(string text, Relation expected)
    {
        Assert.True(RelationExtensions.TryParseApiName(text, out var relation));
        Assert.Equal(expected, relation);
    }
}
