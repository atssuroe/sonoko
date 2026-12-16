using System.IO;
using System.Linq;
using System.Threading.Tasks;
using Shoko.Abstractions.Metadata.Anidb.Enums;
using Shoko.Abstractions.Metadata.Enums;
using Sonoko.Plugin.Core;
using Sonoko.Plugin.Shoko;
using Xunit;

namespace Sonoko.Plugin.Tests;

/// <summary>The companion plugin's acceptance criteria (design bible), against a fake Shoko.</summary>
public class FetcherTests
{
    private static FakeShoko ImportFixture()
        => new FakeShoko().Anime(10, shokoSeriesId: 1, relations: [(9, RelationType.Prequel), (11, RelationType.Sequel), (500, RelationType.Other)]);

    [Fact]
    public async Task Importing_a_series_queues_exactly_its_prequel_and_sequel()
    {
        await using var shoko = ImportFixture();
        var fetcher = await shoko.StartAsync();

        shoko.RaiseSeriesAdded(FakeShoko.Series(10));
        await shoko.WaitForWalksAsync(1);

        Assert.Equal([9, 11], shoko.ScheduledAids());
        Assert.All(shoko.Scheduled, item => Assert.Equal(AnidbRefreshMethod.Default, item.Method));
        Assert.Equal([9, 11], fetcher.Ledger.Waiting().Select(entry => entry.Aid).ToArray());
        var walk = fetcher.Recent[0];
        Assert.Equal(WalkTrigger.Import, walk.Trigger);
        Assert.Equal("other 1", walk.Skipped);
    }

    [Fact]
    public async Task Re_importing_within_stale_days_queues_nothing_new()
    {
        await using var shoko = ImportFixture();
        var fetcher = await shoko.StartAsync();

        shoko.RaiseSeriesAdded(FakeShoko.Series(10));
        await shoko.WaitForWalksAsync(1);
        shoko.RaiseSeriesAdded(FakeShoko.Series(10));
        await shoko.WaitForWalksAsync(2);

        Assert.Equal(2, shoko.Scheduled.Count);
        Assert.Empty(fetcher.Recent[0].Queued);
        Assert.Equal(2, fetcher.Recent[0].AlreadyRequested);
    }

    [Fact]
    public async Task Dry_run_queues_nothing_and_lists_what_it_would_have()
    {
        await using var shoko = ImportFixture();
        shoko.Config = new SonokoConfig { DryRun = true };
        var fetcher = await shoko.StartAsync();

        shoko.RaiseSeriesAdded(FakeShoko.Series(10));
        await shoko.WaitForWalksAsync(1);

        Assert.Empty(shoko.Scheduled);
        Assert.Empty(fetcher.Ledger.Snapshot());
        Assert.True(fetcher.Recent[0].DryRun);
        Assert.Equal([9, 11], fetcher.Recent[0].Queued.Order().ToArray());
    }

    [Fact]
    public async Task An_arriving_anime_continues_the_walk_within_the_original_depth()
    {
        await using var shoko = ImportFixture();
        shoko.Config = new SonokoConfig { ChainDepth = 2 };
        var fetcher = await shoko.StartAsync();
        shoko.RaiseSeriesAdded(FakeShoko.Series(10));
        await shoko.WaitForWalksAsync(1);

        // Shoko stores the sequel; it names its own sequel, which names one more (past chain depth 2).
        shoko.Anime(11, relations: [(10, RelationType.Prequel), (12, RelationType.Sequel)]);
        shoko.RaiseSeriesAdded(shoko.Get(11));
        await shoko.WaitForWalksAsync(2);
        shoko.Anime(12, relations: [(11, RelationType.Prequel), (13, RelationType.Sequel)]);
        shoko.RaiseSeriesAdded(shoko.Get(12));
        await shoko.WaitForWalksAsync(3);

        Assert.Equal([9, 11, 12], shoko.ScheduledAids());
        Assert.Equal(RequestStatus.Done, fetcher.Ledger.Get(11)!.Status);
        Assert.Equal(WalkTrigger.Arrival, fetcher.Recent[0].Trigger);
        Assert.Contains("sequel", fetcher.Recent[0].Skipped);
    }

    [Fact]
    public async Task Image_only_updates_and_shoko_series_updates_are_ignored()
    {
        await using var shoko = ImportFixture();
        var fetcher = await shoko.StartAsync();

        shoko.RaiseSeriesUpdated(shoko.Get(10), UpdateReason.ImageAdded);
        shoko.RaiseSeriesUpdated(FakeShoko.Series(10), UpdateReason.Updated);
        shoko.RaiseSeriesUpdated(shoko.Get(10), UpdateReason.Updated); // an AniDB refresh of an owned anime: walked
        await shoko.WaitForWalksAsync(1);
        await Task.Delay(100);

        Assert.Single(fetcher.Recent);
        Assert.Equal(WalkTrigger.Refresh, fetcher.Recent[0].Trigger);
    }

    [Fact]
    public async Task A_suspended_anidb_defers_requests_until_it_is_available_again()
    {
        await using var shoko = ImportFixture();
        shoko.Suspended = true;
        var fetcher = await shoko.StartAsync();

        shoko.RaiseSeriesAdded(FakeShoko.Series(10));
        await shoko.WaitForWalksAsync(1);
        Assert.Empty(shoko.Scheduled);
        Assert.Equal([9, 11], fetcher.Recent[0].Deferred.Order().ToArray());
        Assert.All(fetcher.Ledger.Waiting(), entry => Assert.Equal(RequestStatus.Deferred, entry.Status));

        shoko.Suspended = false;
        shoko.RaiseSuspensionChanged(FakeShoko.SuspendedStatus, FakeShoko.AvailableStatus);
        await FakeShoko.WaitUntilAsync(() => shoko.Scheduled.Count == 2, "deferred requests were handed to Shoko");

        Assert.Equal([9, 11], shoko.ScheduledAids());
        await FakeShoko.WaitUntilAsync(() => fetcher.Ledger.Waiting().All(entry => entry.Status == RequestStatus.Pending), "ledger marked pending");
    }

    [Fact]
    public async Task The_ledger_survives_a_restart()
    {
        await using var shoko = ImportFixture();
        await shoko.StartAsync();
        shoko.RaiseSeriesAdded(FakeShoko.Series(10));
        await shoko.WaitForWalksAsync(1);
        await shoko.StopAsync();
        Assert.True(File.Exists(shoko.LedgerPath));

        var fetcher = await shoko.StartAsync();
        shoko.RaiseSeriesAdded(FakeShoko.Series(10));
        await shoko.WaitForWalksAsync(1);

        Assert.Equal(2, shoko.Scheduled.Count);
        Assert.Equal(2, fetcher.Recent[0].AlreadyRequested);
    }

    [Fact]
    public async Task Disabled_plugin_does_not_walk_imports_but_still_serves_fetch()
    {
        await using var shoko = ImportFixture();
        shoko.Config = new SonokoConfig { Enabled = false };
        var fetcher = await shoko.StartAsync();

        shoko.RaiseSeriesAdded(FakeShoko.Series(10));
        fetcher.EnqueueFetch(10);
        await shoko.WaitForWalksAsync(1);

        Assert.Equal(WalkTrigger.Fetch, Assert.Single(fetcher.Recent).Trigger);
        Assert.Equal([9, 11], shoko.ScheduledAids());
    }

    [Fact]
    public async Task Fetch_includes_an_anime_shoko_has_never_seen()
    {
        await using var shoko = new FakeShoko();
        var fetcher = await shoko.StartAsync();

        fetcher.EnqueueFetch(4242);
        await shoko.WaitForWalksAsync(1);

        Assert.Equal([4242], shoko.ScheduledAids());
    }

    [Fact]
    public async Task Franchise_graph_answers_from_the_index()
    {
        await using var shoko = new FakeShoko()
            .Anime(100, shokoSeriesId: 7, relations: [(101, RelationType.SideStory), (103, RelationType.Sequel), (900, RelationType.SameSetting)])
            .Anime(101, AnimeType.Movie)
            .Anime(103, relations: [(104, RelationType.Sequel)]);
        var fetcher = await shoko.StartAsync();
        fetcher.EnqueueFetch(1); // anything, to wait for the index
        await shoko.WaitForWalksAsync(1);

        var graph = fetcher.Graph(100, sideDepth: null, alternativeVersion: null);

        Assert.Equal([100, 101, 103, 104], graph.Nodes.Select(node => node.Aid).ToArray());
        Assert.Equal("movie", graph.Nodes[1].Type);
        Assert.Equal(7, graph.Nodes[0].ShokoSeriesId);
        Assert.False(graph.Nodes[3].Cached);
        Assert.Equal(3, graph.Edges.Count);
        Assert.Equal("same_setting", Assert.Single(graph.Links).Type);
    }
}
