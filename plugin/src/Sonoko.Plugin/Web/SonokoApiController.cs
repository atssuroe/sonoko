using System;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.AspNetCore.Authorization;
using Microsoft.AspNetCore.Mvc;
using Microsoft.AspNetCore.Mvc.Filters;
using Microsoft.Extensions.Logging;
using Shoko.Abstractions.Config;
using Shoko.Abstractions.ScheduledActions.Services;
using Sonoko.Plugin.Actions;
using Sonoko.Plugin.Core;
using Sonoko.Plugin.Shoko;

namespace Sonoko.Plugin.Web;

/// <summary>
///   The API Sonoko calls (design bible, "Endpoints for Sonoko"), under <c>/api/plugin/sonoko/v1</c>, plus the admin
///   routes behind the plugin's page. Authenticated with the caller's Shoko API key (the <c>apikey</c> header).
///   Answers are camelCase JSON with relation and anime types in snake case, as in Sonoko's schema.
/// </summary>
[ApiController]
[Authorize]
[Route("api/plugin/sonoko/v1")]
[TypeFilter(typeof(SonokoExceptionFilter))]
public class SonokoApiController(
    FranchiseFetcher fetcher,
    ShokoCatalog catalog,
    ConfigurationProvider<SonokoConfig> configurationProvider,
    IScheduledActionService scheduledActions,
    TimeProvider timeProvider) : ControllerBase
{
    /// <summary>The API version Sonoko checks at connect. Bump on a breaking change to any route below.</summary>
    public const int ApiVersion = 1;

    internal static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web)
    {
        Converters = { new JsonStringEnumConverter(JsonNamingPolicy.SnakeCaseLower) },
        DefaultIgnoreCondition = JsonIgnoreCondition.Never,
    };

    /// <summary>Plugin version, settings, queue counts, last backfill and AniDB pause state. Sonoko uses it to detect the plugin.</summary>
    [HttpGet("status")]
    public IActionResult Status()
    {
        var config = configurationProvider.Load(copy: false);
        var counts = fetcher.Ledger.Counts(timeProvider.GetUtcNow().UtcDateTime);
        return JsonContent(new
        {
            Plugin = "sonoko",
            Version = typeof(SonokoPlugin).Assembly.GetName().Version?.ToString(3),
            ApiVersion,
            config.Enabled,
            config.DryRun,
            Settings = new
            {
                RelationTypes = config.EnabledRelations().Order().Select(type => type.ApiName()),
                config.ChainDepth,
                config.SideDepth,
                config.StaleDays,
                config.MaxPerImport,
            },
            Queue = new { counts.Requested24h, counts.Pending, counts.Deferred, counts.Done24h, Waiting = fetcher.QueueLength },
            fetcher.LastBackfillAt,
            BackfillRunning = fetcher.IsBackfillRunning,
            Anidb = new { Paused = fetcher.IsPaused, fetcher.PausedUntil, Reasons = fetcher.PauseReasons },
            Index = new { Ready = catalog.IsReady, catalog.LoadedAt, Anime = catalog.Index.AnimeCount, Relations = catalog.Index.EdgeCount },
        });
    }

    /// <summary>
    ///   The filtered relation closure around an anime in one answer: nodes and typed edges. <paramref name="sideDepth"/>
    ///   and <paramref name="alternativeVersion"/> override the plugin's settings for this call, so Sonoko can apply
    ///   its own franchise policy.
    /// </summary>
    [HttpGet("franchise-graph")]
    public IActionResult FranchiseGraph([FromQuery] int? aid, [FromQuery] int? sideDepth = null, [FromQuery] bool? alternativeVersion = null)
    {
        if (aid is not > 0)
            return Error(400, "aid", "Give a positive AniDB anime ID: ?aid=123.");
        if (!catalog.IsReady)
            return Error(503, "index", "The plugin is still reading Shoko's relations. Try again in a moment.");
        return JsonContent(fetcher.Graph(aid.Value, sideDepth, alternativeVersion));
    }

    /// <summary>
    ///   Queues an anime and its filtered neighbours for fetching ("Add franchise" for a show Shoko has never seen).
    ///   Answers 202 at once; the anime arrive through Shoko's events as its AniDB queue works through them.
    /// </summary>
    [HttpPost("fetch")]
    [Authorize("admin")]
    public IActionResult Fetch([FromQuery] int? aid)
    {
        if (aid is not > 0)
            return Error(400, "aid", "Give a positive AniDB anime ID: ?aid=123.");
        fetcher.EnqueueFetch(aid.Value);
        return JsonContent(new { Queued = true, Aid = aid.Value }, 202);
    }

    /// <summary>Anime requested but not stored by Shoko yet, oldest first, for "waiting for AniDB data".</summary>
    [HttpGet("pending")]
    public IActionResult Pending()
        => JsonContent(fetcher.Ledger.Waiting().Select(entry => new
        {
            entry.Aid,
            Title = catalog.TitleFromDump(entry.Aid),
            entry.Status,
            entry.RequestedAt,
            entry.SeedAid,
        }));

    /// <summary>The latest walks, newest first (the plugin page's activity list).</summary>
    [HttpGet("recent")]
    [Authorize("admin")]
    public IActionResult Recent([FromQuery] int limit = 50) => JsonContent(fetcher.Recent.Take(Math.Clamp(limit, 1, 200)));

    /// <summary>The settings.</summary>
    [HttpGet("settings")]
    [Authorize("admin")]
    public IActionResult GetSettings() => JsonContent(configurationProvider.Load(copy: true));

    /// <summary>Validates and saves the settings.</summary>
    [HttpPut("settings")]
    [Authorize("admin")]
    public async Task<IActionResult> SaveSettings(CancellationToken token)
    {
        SonokoConfig? settings;
        try
        {
            settings = await JsonSerializer.DeserializeAsync<SonokoConfig>(Request.Body, Json, token);
        }
        catch (JsonException exception)
        {
            return Error(400, "body", exception.Message);
        }

        if (settings is null)
            return Error(400, "body", "No settings were sent.");
        var errors = configurationProvider.Validate(settings);
        if (errors.Count > 0)
            return JsonContent(new { Errors = errors }, 400);
        return JsonContent(new { Saved = true, Changed = configurationProvider.Save(settings) });
    }

    /// <summary>Starts the backfill on Shoko's queue, where its progress shows.</summary>
    [HttpPost("backfill")]
    [Authorize("admin")]
    public async Task<IActionResult> Backfill(CancellationToken token)
    {
        if (scheduledActions.GetScheduledAction<BackfillRelatedAnimeAction>() is not { } info)
            return Error(404, "backfill", "Shoko has not registered the backfill action.");
        var refusal = await scheduledActions.InvokeAsync(info.ID, token);
        return refusal is null ? JsonContent(new { Queued = true }, 202) : Error(409, "backfill", refusal.Reason);
    }

    internal static ContentResult Error(int status, string field, string message)
        => JsonContent(new { Errors = new System.Collections.Generic.Dictionary<string, string[]> { [field] = [message] } }, status);

    internal static ContentResult JsonContent(object value, int status = 200)
        => new() { Content = JsonSerializer.Serialize(value, Json), ContentType = "application/json; charset=utf-8", StatusCode = status };
}

/// <summary>Serves the plugin's page. The page holds no data; everything it shows comes from the API above.</summary>
[AllowAnonymous]
[Route("plugin/sonoko")]
public class SonokoPageController : ControllerBase
{
    private static readonly Lazy<string> Page = new(() =>
    {
        using var stream = typeof(SonokoPageController).Assembly.GetManifestResourceStream("Sonoko.Plugin.Web.index.html")
            ?? throw new InvalidOperationException("The page is missing from the plugin assembly.");
        using var reader = new StreamReader(stream);
        return reader.ReadToEnd();
    });

    /// <summary>The page.</summary>
    [HttpGet("")]
    public ContentResult Index() => new() { Content = Page.Value, ContentType = "text/html; charset=utf-8" };
}

/// <summary>
///   Turns an exception in the plugin's API into a logged "[Sonoko]" error and a JSON answer, instead of an anonymous
///   unhandled exception in Kestrel's log.
/// </summary>
public sealed class SonokoExceptionFilter(ILogger<SonokoExceptionFilter> logger) : IExceptionFilter
{
    /// <inheritdoc />
    public void OnException(ExceptionContext context)
    {
        var request = context.HttpContext.Request;
        logger.LogError(context.Exception, "[Sonoko] The API request {Method} {Path} failed.", request.Method, request.Path.Value);
        context.Result = SonokoApiController.Error(500, "server", $"{context.Exception.GetType().Name}: {context.Exception.Message}");
        context.ExceptionHandled = true;
    }
}
