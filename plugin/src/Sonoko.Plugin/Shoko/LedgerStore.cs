using System;
using System.Collections.Generic;
using System.IO;
using System.Text.Json;
using System.Text.Json.Serialization;
using Microsoft.Extensions.Logging;
using Sonoko.Plugin.Core;

namespace Sonoko.Plugin.Shoko;

/// <summary>What <c>requests.json</c> holds.</summary>
/// <param name="Version">File format version.</param>
/// <param name="LastBackfillAt">When the backfill last finished (UTC).</param>
/// <param name="Entries">The ledger.</param>
public sealed record LedgerFile(int Version, DateTime? LastBackfillAt, IReadOnlyList<RequestEntry> Entries);

/// <summary>
///   Saves the request ledger in the plugin's data folder (<c>requests.json</c>), so requests are not repeated after a
///   restart. Writes go to a temporary file first, then replace the old one.
/// </summary>
public sealed class LedgerStore(Func<string> pathProvider, ILogger<LedgerStore> logger)
{
    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web) { Converters = { new JsonStringEnumConverter() }, WriteIndented = true };
    private readonly object _lock = new();

    /// <summary>Reads the file, or returns an empty one when it is missing or unreadable.</summary>
    public LedgerFile Load()
    {
        string path;
        try
        {
            path = pathProvider();
            if (!File.Exists(path))
                return new LedgerFile(1, null, []);
            lock (_lock)
                return JsonSerializer.Deserialize<LedgerFile>(File.ReadAllText(path), Json) ?? new LedgerFile(1, null, []);
        }
        catch (Exception exception) when (exception is IOException or JsonException or UnauthorizedAccessException)
        {
            logger.LogWarning(exception, "[Sonoko] Could not read the request ledger; starting with an empty one.");
            return new LedgerFile(1, null, []);
        }
    }

    /// <summary>Writes the file. Failures are logged, never thrown.</summary>
    public void Save(LedgerFile file)
    {
        try
        {
            var path = pathProvider();
            var temporary = path + ".tmp";
            lock (_lock)
            {
                File.WriteAllText(temporary, JsonSerializer.Serialize(file, Json));
                File.Move(temporary, path, overwrite: true);
            }
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            logger.LogWarning(exception, "[Sonoko] Could not save the request ledger.");
        }
    }
}
