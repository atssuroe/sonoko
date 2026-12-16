using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using Microsoft.AspNetCore.Builder;
using Microsoft.AspNetCore.Mvc;
using Microsoft.AspNetCore.Mvc.Routing;
using Microsoft.AspNetCore.Routing;
using Microsoft.AspNetCore.Routing.Patterns;
using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.Hosting;
using Microsoft.Extensions.Logging;
using Microsoft.Extensions.Logging.Abstractions;
using Moq;
using Shoko.Abstractions.Config;
using Shoko.Abstractions.Config.Services;
using Shoko.Abstractions.Connectivity.Services;
using Shoko.Abstractions.Core.Services;
using Shoko.Abstractions.Metadata.Anidb.Services;
using Shoko.Abstractions.Metadata.Enums;
using Shoko.Abstractions.Metadata.Services;
using Shoko.Abstractions.Plugin;
using Shoko.Abstractions.ScheduledActions.Services;
using Sonoko.Plugin.Actions;
using Sonoko.Plugin.Core;
using Sonoko.Plugin.Shoko;
using Sonoko.Plugin.Web;
using Xunit;

namespace Sonoko.Plugin.Tests;

/// <summary>
///   Builds the plugin's services the way Shoko does, with stand-ins for Shoko's own, so a missing or circular
///   registration fails here instead of stopping a real server's start.
/// </summary>
public class RegistrationTests
{
    [Fact]
    public void Every_plugin_service_resolves()
    {
        var services = new ServiceCollection();
        services.AddSingleton(typeof(ILogger<>), typeof(NullLogger<>));
        foreach (var shoko in new[] { typeof(ISystemService), typeof(IMetadataService), typeof(IAnidbService), typeof(ISuspensionService), typeof(IScheduledActionService), typeof(IConfigurationService), typeof(IApplicationPaths), typeof(IPluginManager) })
            services.AddSingleton(shoko, ((Mock)Activator.CreateInstance(typeof(Mock<>).MakeGenericType(shoko))!).Object);
        services.AddSingleton(typeof(ConfigurationProvider<>));
        services.AddSingleton(typeof(PluginPaths<>));

        SonokoPlugin.RegisterServices(services, Mock.Of<IApplicationPaths>());
        services.AddTransient<BackfillRelatedAnimeAction>();
        services.AddTransient<SonokoApiController>();

        using var provider = services.BuildServiceProvider(new ServiceProviderOptions { ValidateOnBuild = true, ValidateScopes = true });

        Assert.Same(provider.GetRequiredService<FranchiseFetcher>(), Assert.Single(provider.GetServices<IHostedService>(), service => service is FranchiseFetcher));
        Assert.NotNull(provider.GetRequiredService<BackfillRelatedAnimeAction>());
        Assert.NotNull(provider.GetRequiredService<SonokoApiController>());
    }
}

/// <summary>
///   Shoko builds one route table for the server and every plugin, so a single bad template in a plugin breaks every
///   attribute-routed request on the server.
/// </summary>
public class RouteTests
{
    private static readonly string[] Reserved = ["action", "controller", "area", "page", "handler"];

    private static IEnumerable<(MethodInfo Action, string Template)> Templates()
    {
        foreach (var controller in typeof(SonokoApiController).Assembly.GetTypes().Where(type => typeof(ControllerBase).IsAssignableFrom(type) && !type.IsAbstract))
        {
            var prefixes = controller.GetCustomAttributes<RouteAttribute>().Select(route => route.Template).DefaultIfEmpty("").ToList();
            foreach (var action in controller.GetMethods(BindingFlags.Public | BindingFlags.Instance | BindingFlags.DeclaredOnly))
                foreach (var route in action.GetCustomAttributes().OfType<IRouteTemplateProvider>())
                    foreach (var prefix in prefixes)
                        yield return (action, string.IsNullOrEmpty(route.Template) ? prefix : $"{prefix}/{route.Template}");
        }
    }

    [Fact]
    public void No_route_parameter_uses_a_reserved_name()
    {
        foreach (var (action, template) in Templates())
            foreach (var parameter in RoutePatternFactory.Parse(template).Parameters)
                Assert.False(Reserved.Contains(parameter.Name, StringComparer.OrdinalIgnoreCase), $"{action.Name}: '{template}' uses '{{{parameter.Name}}}'.");
    }

    [Fact]
    public void Asp_net_builds_the_routes_the_design_bible_names()
    {
        var builder = WebApplication.CreateSlimBuilder();
        builder.Services.AddControllers().AddApplicationPart(typeof(SonokoApiController).Assembly);
        using var app = builder.Build();
        app.MapControllers();

        var routes = ((IEndpointRouteBuilder)app).DataSources.SelectMany(source => source.Endpoints).OfType<RouteEndpoint>().Select(endpoint => endpoint.RoutePattern.RawText).ToList();

        foreach (var route in new[] { "status", "franchise-graph", "fetch", "pending" })
            Assert.Contains("api/plugin/sonoko/v1/" + route, routes);
        Assert.Contains("plugin/sonoko", routes);
    }

    [Fact]
    public void The_page_is_embedded()
    {
        var page = new SonokoPageController().Index();
        Assert.Contains("/api/plugin/sonoko/v1", page.Content);
    }
}

public class MappingTests
{
    [Theory]
    [InlineData(RelationType.Sequel, Relation.Sequel)]
    [InlineData(RelationType.Prequel, Relation.Prequel)]
    [InlineData(RelationType.SideStory, Relation.SideStory)]
    [InlineData(RelationType.MainStory, Relation.ParentStory)]
    [InlineData(RelationType.Summary, Relation.Summary)]
    [InlineData(RelationType.FullStory, Relation.FullStory)]
    [InlineData(RelationType.AlternativeVersion, Relation.AlternativeVersion)]
    [InlineData(RelationType.AlternativeSetting, Relation.AlternativeSetting)]
    [InlineData(RelationType.SameSetting, Relation.SameSetting)]
    [InlineData(RelationType.SharedCharacters, Relation.Character)]
    [InlineData(RelationType.Other, Relation.Other)]
    public void Every_shoko_relation_type_maps(RelationType shoko, Relation expected) => Assert.Equal(expected, ShokoCatalog.Map(shoko));

    [Fact]
    public void Shoko_reverse_agrees_with_ours()
    {
        foreach (var type in Enum.GetValues<RelationType>().Where(type => type != RelationType.Other))
            Assert.Equal(ShokoCatalog.Map(global::Shoko.Abstractions.Extensions.RelationTypeExtensions.Reverse(type)), ShokoCatalog.Map(type).Reverse());
    }

    [Theory]
    [InlineData(AnimeType.TV, "tv_series")]
    [InlineData(AnimeType.TVShort, "tv_series")]
    [InlineData(AnimeType.Movie, "movie")]
    [InlineData(AnimeType.OVA, "ova")]
    [InlineData(AnimeType.TVSpecial, "tv_special")]
    [InlineData(AnimeType.Web, "web")]
    [InlineData(AnimeType.MusicVideo, "music_video")]
    [InlineData(AnimeType.Other, "other")]
    [InlineData(AnimeType.Unknown, "other")]
    public void Every_anime_type_maps(AnimeType shoko, string expected) => Assert.Equal(expected, ShokoCatalog.Map(shoko).ApiName());

    [Fact]
    public void Defaults_follow_the_design_bible()
    {
        var config = new SonokoConfig();
        Assert.Equal(WalkPolicy.DefaultTypes.Order(), config.EnabledRelations().Order());
        Assert.Equal((5, 1, 30, 40), (config.ChainDepth, config.SideDepth, config.StaleDays, config.MaxPerImport));
        Assert.False(config.DryRun);
    }
}
