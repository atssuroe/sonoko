using System;
using System.Collections.Generic;
using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.DependencyInjection.Extensions;
using Microsoft.Extensions.Logging;
using Shoko.Abstractions.Plugin;
using Shoko.Abstractions.Plugin.Models;
using Sonoko.Plugin.Shoko;

namespace Sonoko.Plugin;

/// <summary>
///   The plugin. Its identity (ID, name, description) is generated from the project's <c>Plugin*</c> properties by
///   <c>Shoko.BuildTools.Targets</c>; this half only registers services. No constructor parameters, ever: Shoko builds
///   this class with <c>Activator.CreateInstance</c> during discovery.
/// </summary>
public partial class SonokoPlugin : IPlugin<SonokoConfig>, IPluginServiceRegistration
{
    /// <summary>The plugin's page under Settings, Plugins: settings, status, pending requests and a graph viewer.</summary>
    public IReadOnlyList<PluginPage> GetPages() => [new() { Name = "Sonoko", Url = "/plugin/sonoko" }];

    /// <inheritdoc />
    public static void RegisterServices(IServiceCollection serviceCollection, IApplicationPaths applicationPaths)
    {
        serviceCollection.TryAddSingleton(TimeProvider.System);
        serviceCollection.AddSingleton<ShokoCatalog>();
        serviceCollection.AddSingleton(provider => new LedgerStore(
            () => provider.GetRequiredService<PluginPaths<SonokoPlugin>>().GetDatabaseFile("requests.json"),
            provider.GetRequiredService<ILogger<LedgerStore>>()));

        // One object serves as both the singleton and the hosted service.
        serviceCollection.AddSingleton<FranchiseFetcher>();
        serviceCollection.AddHostedService(provider => provider.GetRequiredService<FranchiseFetcher>());
    }
}
