-- The tables a Sonarr v4 backup's sonarr.db holds for the settings import, with Sonarr's column names and its way of
-- storing embedded documents (camelCase JSON; custom-format conditions as {type, body}; qualities and formats as
-- IDs; protocols as numbers). Written from Sonarr's TableMapping and Datastore converters (develop, 5c6c271); the
-- rows are made up. Secrets are stored in plain text, as Sonarr stores them.
CREATE TABLE "Tags" ("Id" INTEGER PRIMARY KEY, "Label" TEXT NOT NULL);
INSERT INTO "Tags" VALUES (4, 'anime'), (7, 'slow');

CREATE TABLE "QualityDefinitions" ("Id" INTEGER PRIMARY KEY, "Quality" INTEGER NOT NULL, "Title" TEXT NOT NULL, "MinSize" NUMERIC, "MaxSize" NUMERIC, "PreferredSize" NUMERIC);
INSERT INTO "QualityDefinitions" VALUES (16, 7, 'Bluray-1080p', 5, 160, 100), (15, 3, 'WEB 1080p', 4, 120, 95);

CREATE TABLE "CustomFormats" ("Id" INTEGER PRIMARY KEY, "Name" TEXT NOT NULL, "Specifications" TEXT NOT NULL, "IncludeCustomFormatWhenRenaming" INTEGER NOT NULL);
INSERT INTO "CustomFormats" VALUES
 (11, 'Anime Web Tier 01', '[{"type":"ReleaseGroupSpecification","body":{"order":9,"implementationName":"Release Group","infoLink":"https://wiki.servarr.com/sonarr/settings#custom-formats-2","value":"^(SubsPlease)$","name":"SubsPlease","negate":false,"required":false}}]', 0),
 (12, '10bit', '[{"type":"ReleaseTitleSpecification","body":{"order":1,"implementationName":"Release Title","value":"10[.-]?bit","name":"10bit","negate":false,"required":false}},{"type":"ResolutionSpecification","body":{"order":6,"implementationName":"Resolution","value":1080,"name":"1080p","negate":false,"required":true}}]', 0);

CREATE TABLE "QualityProfiles" ("Id" INTEGER PRIMARY KEY, "Name" TEXT NOT NULL, "Cutoff" INTEGER NOT NULL, "Items" TEXT NOT NULL, "UpgradeAllowed" INTEGER, "FormatItems" TEXT NOT NULL, "MinFormatScore" INTEGER NOT NULL, "CutoffFormatScore" INTEGER NOT NULL, "MinUpgradeFormatScore" INTEGER NOT NULL);
INSERT INTO "QualityProfiles" VALUES (5, 'Anime', 7,
 '[{"quality":0,"items":[],"allowed":false},{"quality":1,"items":[],"allowed":false},{"id":1000,"name":"WEB 480p","items":[{"quality":12,"items":[],"allowed":false},{"quality":8,"items":[],"allowed":false}],"allowed":false},{"quality":2,"items":[],"allowed":false},{"quality":13,"items":[],"allowed":false},{"quality":22,"items":[],"allowed":false},{"quality":4,"items":[],"allowed":false},{"quality":9,"items":[],"allowed":false},{"quality":10,"items":[],"allowed":false},{"id":1001,"name":"WEB 720p","items":[{"quality":14,"items":[],"allowed":false},{"quality":5,"items":[],"allowed":false}],"allowed":false},{"quality":6,"items":[],"allowed":false},{"id":1002,"name":"WEB 1080p","items":[{"quality":15,"items":[],"allowed":true},{"quality":3,"items":[],"allowed":true}],"allowed":true},{"quality":7,"items":[],"allowed":true},{"quality":20,"items":[],"allowed":false},{"quality":16,"items":[],"allowed":false},{"id":1003,"name":"WEB 2160p","items":[{"quality":17,"items":[],"allowed":false},{"quality":18,"items":[],"allowed":false}],"allowed":false},{"quality":19,"items":[],"allowed":false},{"quality":21,"items":[],"allowed":false}]',
 1, '[{"format":11,"score":1500},{"format":12,"score":10}]', 0, 10000, 1);

CREATE TABLE "ReleaseProfiles" ("Id" INTEGER PRIMARY KEY, "Name" TEXT, "Enabled" INTEGER NOT NULL, "Required" TEXT, "Ignored" TEXT, "IndexerIds" TEXT NOT NULL, "Tags" TEXT NOT NULL, "ExcludedTags" TEXT NOT NULL);
INSERT INTO "ReleaseProfiles" VALUES (2, 'No dubs', 1, '[]', '["Dubbed","DUB"]', '[3]', '[4]', '[]');

CREATE TABLE "DelayProfiles" ("Id" INTEGER PRIMARY KEY, "EnableUsenet" INTEGER NOT NULL, "EnableTorrent" INTEGER NOT NULL, "PreferredProtocol" INTEGER NOT NULL, "UsenetDelay" INTEGER NOT NULL, "TorrentDelay" INTEGER NOT NULL, "Order" INTEGER NOT NULL, "Tags" TEXT NOT NULL, "BypassIfHighestQuality" INTEGER NOT NULL, "BypassIfAboveCustomFormatScore" INTEGER NOT NULL, "MinimumCustomFormatScore" INTEGER NOT NULL);
INSERT INTO "DelayProfiles" VALUES (1, 1, 1, 2, 0, 0, 2147483647, '[]', 1, 0, 0), (3, 1, 1, 1, 120, 360, 1, '[7]', 1, 0, 0);

CREATE TABLE "DownloadClients" ("Id" INTEGER PRIMARY KEY, "Enable" INTEGER NOT NULL, "Name" TEXT NOT NULL, "Implementation" TEXT NOT NULL, "Settings" TEXT NOT NULL, "ConfigContract" TEXT NOT NULL, "Priority" INTEGER NOT NULL, "RemoveCompletedDownloads" INTEGER NOT NULL, "RemoveFailedDownloads" INTEGER NOT NULL, "Tags" TEXT NOT NULL);
INSERT INTO "DownloadClients" VALUES
 (1, 1, 'SABnzbd', 'Sabnzbd', '{"host":"sabnzbd","port":8080,"useSsl":false,"urlBase":"","apiKey":"real-sab-key","username":"","password":"","tvCategory":"tv","recentTvPriority":-100,"olderTvPriority":-100}', 'SabnzbdSettings', 1, 1, 1, '[]'),
 (2, 1, 'qBit', 'QBittorrent', '{"host":"qbittorrent","port":8081,"useSsl":false,"urlBase":"","username":"admin","password":"real-qbit-pass","tvCategory":"tv-sonarr","recentTvPriority":0,"olderTvPriority":0,"initialState":0,"sequentialOrder":false,"firstAndLast":false,"contentLayout":0}', 'QBittorrentSettings', 2, 0, 1, '[4]'),
 (3, 1, 'Transmission', 'Transmission', '{"host":"transmission"}', 'TransmissionSettings', 1, 1, 1, '[]');
