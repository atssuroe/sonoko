# Using Sonoko

What each part of Sonoko does, in the order you meet it. For a single setting, look it up in [Every setting](features.md).

- [Franchises](#franchises)
- [Adding anime](#adding-anime)
- [Monitoring](#monitoring)
- [Finding releases](#finding-releases)
- [Which release is picked](#which-release-is-picked)
- [Audio language](#audio-language)
- [Downloads, from grab to library](#downloads-from-grab-to-library)
- [How long it takes](#how-long-it-takes)
- [Keeping the library tidy](#keeping-the-library-tidy)
- [Shoko's groups](#shokos-groups)
- [Jellyfin](#jellyfin)
- [Keeping an eye on things](#keeping-an-eye-on-things)
- [Words used here](#words-used-here)

## Franchises

Every anime in Shoko joins a franchise. Sonoko builds them from AniDB's sequel, prequel, side story, parent story, summary and
full story relations, and lists each anime by name in release order. Anime related only by a shared setting or character, and
alternative versions, stay out.

A film released in parts shows both as the whole film and as its parts.

### Changing a franchise

**Edit layout** on a franchise's page changes how it is built:

| You want to | Use |
| --- | --- |
| Stop seeing an entry | **Hide** |
| Give an entry a franchise of its own | **Detach into its own franchise** |
| Bring in an anime AniDB doesn't relate | **Pin into franchise**, with its AniDB ID |
| Change the order | **Move earlier**, **Move later** |
| Say which entries count as main seasons | **Put on main line**, **Take off main line** |
| Show one entry inside another | **Show inside** that entry |

Each change is kept as an override. It survives AniDB's updates, and you can remove it in the same window. **Edit** renames the
franchise. A script can add more names for searches to try, through the [API](reference.md#library).

### Franchise Audit

**Series > Franchise Audit** compares every franchise with what AniDB's relations alone would make, and lists each series or film
that is somewhere else, with the reason. **Move** puts one where AniDB has it, **Move All** all of them, and **Keep Here** takes one
off the list. Nothing changes until you press a button, and files are never touched.

AniDB has no list of franchises. A wrong or missing relation there can't be found, and neither can one through an anime Shoko
has no data on yet.

## Adding anime

**Series > Add New** finds anime by title or AniDB ID, and shows the franchise it would join before you add it.

With an [AnimeSchedule.net token](features.md#animeschedulenet), it also shows the season's anime as posters, **Subbed** or
**Dubbed**. Anime you already have, or that belong to a franchise you have, are left out: a new sequel appears on its franchise's
page instead.

## Monitoring

Sonoko only looks for what you monitor. Tick franchises, entries or single episodes with the bookmark icons. **Monitor new
entries**, in a franchise's **Edit** window, decides what happens when AniDB adds a sequel or film: monitor all of them, main
seasons only, or none.

What you have and what is missing comes from Shoko. Sonoko never scans your drives.

## Finding releases

| Source | How it searches |
| --- | --- |
| **Prowlarr** | By name, through the indexers you set up there |
| **Anime Tosho** | By exact AniDB number, whatever the release is called. Works without Prowlarr |
| **Torrent RSS feeds** | Reads the newest releases of your own feeds, such as a Nyaa search or a private tracker |

### Searches you start

- **Interactive search** (the person icon) lists every release found, and why each was accepted or refused. Grab any of them.
- **Search** (the magnifying glass) and **Search Monitored** let Sonoko pick.
- **Search All Missing** on the Series page works through everything missing, with a pause between searches. Press it again to
  stop.

### Searches Sonoko starts

All of these are off until you turn them on:

| | What it does | Turn it on in |
| --- | --- | --- |
| **RSS Sync** | Grabs new releases of airing anime | Settings > Indexers > Options |
| **Missing Episode Search** | Once a day, searches for missing episodes, longest ago first | System > Tasks |
| **Re-search on Delete** | Searches again when an episode's last file is deleted | Settings > Indexers > Options |

### What counts as airing

RSS sync only takes episodes of anime that are airing, by the release your [audio language](#audio-language) names:

- An entry is airing with an episode still to come, or one released in the last 30 days.
- For **English audio** that means the dub's release. An anime that ended in Japan is still followed while its dub comes out,
  and for a year if no dub time is known.
- A release is taken up to a day before its episode's date, because AniDB uses Japan's calendar.

## Which release is picked

Sonoko reads each name for the group, episode numbers, quality, version and CRC, and matches it to AniDB episodes. Then it
applies your rules:

1. **Refuse** what breaks a rule: quality not in the profile, wrong audio, blocklisted, too big or small, too few seeders, or a
   match it isn't sure enough of.
2. **Prefer** among the rest, in this order: better quality, higher custom format score, your delay profile's preferred
   protocol, indexer priority, then more seeders (torrents) or the newer release (Usenet), then the size closest to your
   preferred size.

**Batches** are taken when they hold enough of what you're missing. **Upgrades** replace a file until it reaches your profile's
cutoff. Sonoko never takes the same release twice for an episode by itself, even if you deleted its file. To download it again,
pick it with the person icon.

## Audio language

Choose **Any audio**, **English audio required** (a dub or dual audio) or **Japanese audio** (English-only dubs refused). Set it for
the library in **Settings > Indexers > Options**, or for one franchise in its **Edit** window. It is applied four times:

| When | What Sonoko does |
| --- | --- |
| **Release dates** | The calendar and RSS sync follow the dub for English audio, the subbed release otherwise |
| **Before grabbing** | Reads the name for dub words and dub groups, and the real audio tracks from Anime Tosho when it knows the release. Known tracks count for more than the name |
| **After the download** | Checks the file's tracks, which Shoko reads, and flags a file without the wanted audio |
| **Across your library** | Lists files that break the rule in **Activity > Wrong Audio**, whoever downloaded them |

Sonoko also **learns dub groups** from your files: if a group's earlier files in a franchise have an English track, its releases
there count as dubs.

Openings, endings and other extras are left out of the file checks unless you include them. In interactive search you can
grab a release the rule refuses.

## Downloads, from grab to library

A grab goes through these stages, shown in **Activity > Queue**:

| Stage | What is happening |
| --- | --- |
| Downloading | qBittorrent or SABnzbd is working on it |
| Seeding | With **Seed, then move**: waiting for the torrent's seeding limits |
| Hand-off | Sonoko places the file in Shoko's folder |
| Waiting for Shoko | Shoko hashes and identifies it |
| Imported | Shoko linked it to the episode. Only now does the episode count as there |

Some need you:

| Shown as | What to do |
| --- | --- |
| Not grabbed by Sonoko | Something you added in Sonoko's category. Match it to episodes with the person icon |
| Hand-off, with a warning | Sonoko can't read or place the file. It says why, and tries again every minute |
| No Shoko managed folder | Pick a folder in the queue |
| Shoko did not identify it | Often AniDB doesn't know the file yet. **Import Selected** asks Shoko again |
| Linked to other episodes | Check the file in Shoko, or remove the download from the queue |
| Orphaned | A clean-up took its files out of the library. Only the download client has them |

- **How torrents arrive** is your choice of [four ways](install.md#8-choose-how-torrents-reach-shoko).
- **Torrents with many files:** Sonoko downloads only the episodes it wants. You can also choose files by hand.
- **Import Selected** hands finished downloads over now, and sends unrecognized ones to Shoko again.
- **Failed and stalled downloads** are blocklisted, and Sonoko searches for another release.

Sonoko writes only in Shoko's folders and your check folders. It never renames a file.

## How long it takes

**Activity > Timings** shows how long recent episodes took from their release until Shoko identified them, step by step, with a
typical (median) time for each:

| Step | What it depends on |
| --- | --- |
| **Published** | When someone puts the release up |
| **Found and Grabbed** | The RSS interval, and your delay profiles |
| **Download** | Your connection, and the seeders |
| **Handed to Shoko** | Up to a minute, unless torrents seed first |
| **Identified by Shoko** | Whether AniDB knows the file already |

Franchises that want English audio are counted from the dub's release. The page also lists settings that add a wait, in Sonoko
and in Jellyfin.

## Keeping the library tidy

**Activity > Wrong Audio** lists files without the audio their franchise wants. **Activity > Duplicates** lists episodes you have in
more than one file, and marks the best. For each file:

- **Keep** it, and it leaves the list.
- **Delete** it, through Shoko.
- **Move** it to a check folder, under its franchise's name. Shoko forgets it without deleting it.

**Move All** does a whole page. To have it happen by itself, turn on the automatic moves in **Settings > Download Clients > Library
Clean-up**. The best copy of each episode always stays, and so does any file that is the only copy of some episode.

**Files that are still seeding** get special care. A hardlinked file is only unlinked from the library, and qBittorrent keeps its
copy. For a torrent that seeds from Shoko's own folder, Sonoko takes it out of qBittorrent before moving or deleting its file.

### Files linked to the wrong episode

Sometimes Shoko links a file to the wrong episode. Then two files seem to be the same episode, and the episode one of them really
holds seems missing. **Activity > Duplicates > Wrong Links** lists such files, with the episode each seems to be and why.

- **Fix Link** links the file to that episode in Shoko. **Choose Episode** lets you pick another.
- **The link is correct** takes it off the list.

Until you decide, no file of that episode can be moved or deleted as a duplicate.

**Don't use Rescan or Rehash in Shoko on a file you fixed**, or on its series. Shoko then asks AniDB again, and AniDB's answer replaces
your fix. If that happens, fix the link again.

### Files outside the library

**Activity > Dump Folder** lists what is in two folders: the duplicates folder, and the dump folder for downloads you set aside. Set
both in **Settings > Download Clients > Library Clean-up**.

1. Press **Check Duplicates Folder** or **Check Dump Folder**. This changes no file.
2. Look at the files marked **Wanted**: episodes you miss. Of several files for one episode, the best is selected.
3. Press **Bring Back Selected**. Each file moves into the library, and Sonoko links it to its episode once Shoko has read it.

To set a download aside, select it in **Activity > Queue** and press **Send to Dump Folder**. Sonoko doesn't look for its episodes again
while the file is there, unless you ask it to.

**Undo** in **Activity > History** takes back a fixed link, a restore or an import.

Sonoko needs an administrator's API key for Shoko to do this. It also refuses while Shoko is set to delete redundant files by itself,
because changing a link could set that off.

## Shoko's groups

Franchises and Shoko's groups can be kept in step, in **Settings > Shoko > Shoko Groups**. You choose which leads:

- **Franchises drive Shoko groups:** Shoko's groups follow Sonoko.
- **Shoko groups drive franchises:** Sonoko follows Shoko, and only reads.
- **Franchises place new series, then Shoko groups win:** Sonoko sorts new anime, and anything you move in Shoko stays there.

Press **Preview Changes** first. Names, descriptions, tags, pictures and subgroups are recorded with the franchise, so a new
Shoko gets its groups back. [Every setting](features.md#shoko-groups) has the details.

## Jellyfin

With Jellyfin 12 and Shokofin, Sonoko can show what Jellyfin has for a franchise, choose and keep its artwork, and make a
collection per franchise. All of that is in [the Jellyfin guide](jellyfin.md).

## Keeping an eye on things

- **Calendar:** episodes by week, month, day or agenda. Dubs are marked **Dub**, and an episode with no known time shows **Date
  only**.
- **Activity > History:** what happened to each download, and each artwork change.
- **System > Status:** every service, whether it works, and what to do if not.
- **System > Tasks:** each scheduled job. Run one now, or switch the optional ones off.
- **Notifications:** by webhook or Discord, in **Settings > Connect**.

## Words used here

| Word | Meaning |
| --- | --- |
| **AniDB** | The anime database Shoko uses to identify files and relate anime |
| **Franchise** | Related anime that tell one story: a series with its sequels, films and side stories |
| **Entry** | One anime in a franchise |
| **Release** | One upload of an episode or batch, by one group, in one quality |
| **Indexer** | A site that lists releases |
| **Batch** | A release holding many episodes |
| **Dual audio** | A release with both Japanese and English tracks |
| **Drop folder** | The Shoko folder where new files arrive (**Drop Source**) |
| **Hand-off** | Placing a finished download in Shoko's folder and telling Shoko |
| **Hardlink** | A second name for one file, taking no extra space |
| **Seeding** | Sharing a finished torrent with others |
| **Path map** | "What qBittorrent calls `/downloads`, Sonoko sees as `/data/downloads/torrents`" |
