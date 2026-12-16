using System;
using System.Linq;
using Sonoko.Plugin.Core;
using Xunit;

namespace Sonoko.Plugin.Core.Tests;

public class PlannerTests
{
    private static readonly DateTime Now = new(2026, 12, 16, 12, 0, 0, DateTimeKind.Utc);
    private static readonly WalkPolicy Walk = new();
    private static readonly FetchPolicy Fetch = new();

    private static FakeCatalog Import()
        => new FakeCatalog()
            .Anime(10, refreshed: Now, shokoSeriesId: 1)
            .Relations(10, (9, Relation.Prequel), (11, Relation.Sequel), (500, Relation.Other));

    [Fact]
    public void Import_queues_exactly_the_prequel_and_sequel()
    {
        var catalog = Import();
        var plan = FetchPlanner.Plan(RelationWalker.Walk(new WalkStart(10), catalog, Walk), catalog, new RequestLedger(), Fetch, Now, anidbSuspended: false);

        Assert.Equal([9, 11], plan.Where(decision => decision.Action == FetchAction.Request).Select(decision => decision.Aid).Order().ToArray());
        Assert.DoesNotContain(plan, decision => decision.Aid == 10 || decision.Aid == 500);
    }

    [Fact]
    public void Re_import_within_stale_days_queues_nothing_and_says_already_requested()
    {
        var catalog = Import();
        var ledger = new RequestLedger();
        foreach (var aid in new[] { 9, 11 })
            ledger.Record(new RequestEntry(aid, Now.AddDays(-3), RequestStatus.Pending, 10, 1, 0));

        var plan = FetchPlanner.Plan(RelationWalker.Walk(new WalkStart(10), catalog, Walk), catalog, ledger, Fetch, Now, anidbSuspended: false);

        Assert.All(plan, decision => Assert.Equal(FetchAction.AlreadyRequested, decision.Action));
        Assert.All(plan, decision => Assert.Equal("already requested", decision.Describe()));
    }

    [Fact]
    public void Requests_older_than_stale_days_are_made_again()
    {
        var catalog = Import();
        var ledger = new RequestLedger();
        ledger.Record(new RequestEntry(9, Now.AddDays(-31), RequestStatus.Done, 10, 1, 0, Now.AddDays(-31)));

        var plan = FetchPlanner.Plan(RelationWalker.Walk(new WalkStart(10), catalog, Walk), catalog, ledger, Fetch, Now, anidbSuspended: false);

        Assert.Equal(FetchAction.Request, plan.Single(decision => decision.Aid == 9).Action);
    }

    [Fact]
    public void Cached_anime_are_refreshed_only_when_stale()
    {
        var catalog = Import().Anime(9, refreshed: Now.AddDays(-2)).Anime(11, refreshed: Now.AddDays(-45));

        var plan = FetchPlanner.Plan(RelationWalker.Walk(new WalkStart(10), catalog, Walk), catalog, new RequestLedger(), Fetch, Now, anidbSuspended: false);

        Assert.Equal(FetchAction.AlreadyCached, plan.Single(decision => decision.Aid == 9).Action);
        Assert.Equal(FetchAction.Request, plan.Single(decision => decision.Aid == 11).Action);
    }

    [Fact]
    public void Max_per_import_caps_the_requests_of_one_walk()
    {
        var catalog = new FakeCatalog().Anime(1).Relations(1, Enumerable.Range(2, 10).Select(aid => (aid, Relation.SideStory)).ToArray());

        var plan = FetchPlanner.Plan(RelationWalker.Walk(new WalkStart(1), catalog, Walk), catalog, new RequestLedger(), Fetch with { MaxPerImport = 4 }, Now, anidbSuspended: false);

        Assert.Equal(4, plan.Count(decision => decision.Action == FetchAction.Request));
        Assert.Equal(6, plan.Count(decision => decision.Action == FetchAction.LimitReached));
    }

    [Fact]
    public void A_ban_defers_instead_of_requesting()
    {
        var catalog = Import();

        var plan = FetchPlanner.Plan(RelationWalker.Walk(new WalkStart(10), catalog, Walk), catalog, new RequestLedger(), Fetch, Now, anidbSuspended: true);

        Assert.All(plan, decision => Assert.Equal(FetchAction.Defer, decision.Action));
    }

    [Fact]
    public void The_seed_is_fetched_only_when_asked()
    {
        var catalog = new FakeCatalog().Relations(9, (10, Relation.Sequel));

        var import = FetchPlanner.Plan(RelationWalker.Walk(new WalkStart(10), catalog, Walk), catalog, new RequestLedger(), Fetch, Now, false);
        var fetch = FetchPlanner.Plan(RelationWalker.Walk(new WalkStart(10), catalog, Walk), catalog, new RequestLedger(), Fetch with { IncludeSeed = true }, Now, false);

        Assert.DoesNotContain(import, decision => decision.Aid == 10);
        Assert.Equal(FetchAction.Request, fetch.Single(decision => decision.Aid == 10).Action);
    }
}
