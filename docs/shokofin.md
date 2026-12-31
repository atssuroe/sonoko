# Shows, seasons and collections with Shokofin

[Shokofin](https://github.com/ShokoAnime/Shokofin) is Shoko's plugin for Jellyfin. It can show the same anime in several ways: a show
per anime, one show per franchise with a season for each anime, or collections. Which you get depends on settings in
Shokofin, Shoko and Sonoko.

This guide helps you choose, then gives the exact settings. It was written against **Shokofin 6.1.1** and **Shoko Server
6.0.1**; later Shokofin versions may behave differently. For connecting Jellyfin, artwork and collections in general, see
[the Jellyfin guide](jellyfin.md).

## Which layout do you want?

| In Jellyfin you want | Recipe | Made by |
| --- | --- | --- |
| **One show per franchise**, each anime a season | [A](#a-one-show-per-franchise-seasons-combined) | Shoko's groups, arranged by Sonoko |
| The same, but you move anime around in Shoko | [B](#b-sonoko-sets-up-new-anime-you-fine-tune-in-shoko) | Shoko's groups, both ways |
| **Every anime as it is, a collection per franchise** | [G](#g-collections-made-by-sonoko) | Sonoko, without Shoko's groups |
| The same, made by Shokofin | [C](#c-one-show-per-anime-each-franchise-a-collection) | Shoko's groups, arranged by Sonoko |
| A collection holding several shows, each with seasons | [D](#d-a-franchise-collection-holding-several-shows) | Subgroups you make in Shoko |
| Whatever Shoko's groups say | [E](#e-shoko-decides-sonoko-follows) | Shoko |
| Shows and seasons as TMDB has them | [F](#f-themoviedb-structure) | TMDB |

**A or G?** With A, a franchise plays through as one show, but its seasons are Shokofin's invention, and regrouping can rebuild a
show. With G, every show and film keeps its own name, artwork and metadata, and collections can come and go without touching them.

**Before you change the layout of a library you use, back up Jellyfin.** Shows made anew can lose what Jellyfin kept with the old
ones.

## Contents

- [Recipes](#recipes)
- [Applying changes in Jellyfin](#applying-changes-in-jellyfin)
- [The settings involved](#the-settings-involved)
- [How Shokofin reads Shoko's groups](#how-shokofin-reads-shokos-groups)
- [What Sonoko does to Shoko's groups](#what-sonoko-does-to-shokos-groups)
- [Every combination at a glance](#every-combination-at-a-glance)
- [Moving to a new Shoko or Jellyfin](#moving-to-a-new-shoko-or-jellyfin)
- [Troubleshooting](#troubleshooting)

The examples use one made-up franchise of three anime:

```
My Show (2020)            TV series
My Show 2nd Season (2022) TV series, sequel
My Show: The Movie (2023) movie, sequel
```

## Recipes

### A. One show per franchise, seasons combined

The usual goal: a franchise appears as one show, with each anime a season.

```
Jellyfin
 └─ Show "My Show"
     ├─ Season 1: My Show (2020)
     ├─ Season 2: My Show 2nd Season
     └─ Season 3: My Show: The Movie
```

1. In Shokofin, set **Default Library Structure Mode** to **Shoko Group Structure**.
2. In Sonoko, open Settings > Shoko > Shoko Groups, choose **Franchises drive Shoko groups**, press
   **Preview Changes**, then **Save** and **Sync Now**.
3. Keep **Name Groups After Franchises** on, so each show takes its franchise's name.
4. Make sure franchise groups have no subgroups in Shoko (see [Troubleshooting](#troubleshooting)).
5. Scan the Jellyfin library (see [Applying changes in Jellyfin](#applying-changes-in-jellyfin)).

Movies as their own entries instead: also turn on **Separate Movies from Shows**, and set **Collections** to *movies
and shows* to keep the show and its movies together in a collection.

### B. Sonoko sets up new anime, you fine-tune in Shoko

Sonoko places each new series in its franchise's show; anything you move by hand in Shoko stays where you put it, and
Sonoko's franchise follows.

1. Shokofin: **Shoko Group Structure**, as in recipe A.
2. Sonoko: **Franchises place new series, then Shoko groups win**.
3. To pull an anime out into a show of its own, give it its own group in Shoko (not a subgroup, unless you want [rule 3](#how-shokofin-reads-shokos-groups)).
   To add it to another show, move it into that show's group. The next sync moves it between Sonoko's franchises too.

When most series change groups at once, as after Shoko's "recreate all groups", Sonoko treats it as Shoko regrouping
rather than your moves: franchises stay as they are, and the series are placed again.

### C. One show per anime, each franchise a collection

Keep every anime as its own show, and browse franchises as Jellyfin collections.

```
Jellyfin
 └─ Collection "My Show"
     ├─ Show "My Show (2020)"
     ├─ Show "My Show 2nd Season"
     └─ Movie/show "My Show: The Movie"
```

1. Shokofin: leave **AniDB Anime Structure**. Set **Collections** to **Create collections for movies and shows**.
2. Sonoko: **Franchises drive Shoko groups**, or recipe B's direction to fine-tune in Shoko.
3. Franchises with a single anime get no collection while **Require Two Entries for a Collection** is on.

### D. A franchise collection holding several shows

For franchises with distinct parts, such as a main story and a spin-off, each with its own seasons.

```
Shoko                                         Jellyfin
Group "My Show"                               Collection "My Show"
 ├─ Group "Main Story"                         ├─ Show "Main Story"  (2 seasons)
 │   ├─ My Show (2020)                         └─ Show "Spin-off"    (1 season)
 │   └─ My Show 2nd Season
 └─ Group "Spin-off"
     └─ My Show Side Stories
```

1. Build the subgroups in Shoko (auto-grouping only makes one level; nested groups are made by hand).
2. Shokofin: **Shoko Group Structure**, **Collections** set to *movies and shows*.
3. Sonoko: **Shoko groups drive franchises** first, so Sonoko records the subgroups and their details. Afterwards,
   either keep that direction, or switch to the hybrid direction (*Franchises place new series, then Shoko groups win*): recorded subgroups are kept, and series you move stay
   where you put them.
4. Put every series of the franchise inside a subgroup. A series left directly in the top-level group is a show of its
   own ([rule 3](#how-shokofin-reads-shokos-groups)). In the hybrid and *Franchises drive* directions, a newly collected series lands directly in the
   top-level group: move it into the right subgroup in Shoko.

### E. Shoko decides, Sonoko follows

Group in Shoko yourself, or with Shoko's auto-grouping, and have Sonoko's franchises match.

1. Sonoko: **Shoko groups drive franchises**. Sonoko never writes to Shoko in this direction, so Jellyfin shows exactly
   what Shoko's groups say, under whichever Shokofin structure you use.
2. A group's custom name becomes the franchise's title in Sonoko.

### F. TheMovieDb structure

With **TheMovieDb Shows & Movies Structure**, TMDB's shows and movies decide what Jellyfin shows; Shoko's groups don't.
Sonoko's group sync then affects only collections: set **Collections** to *movies and shows* and use any direction that
writes groups (recipe C's collections, with TMDB's shows inside).

### G. Collections made by Sonoko

Recipe C's result without Shoko's groups: every anime its own show or movie, each franchise a collection.

1. Shokofin: **AniDB Anime Structure**, with **Collections** set to **Do not create collections**. Shokofin then deletes the
   collections it made. For films as movies, turn on **Separate Movies from Shows**; in a Shows library they then need a
   Movies library on the same folders.
2. Scan the library. Coming from the Shoko Group structure, its shows are made anew: back Jellyfin up first.
3. Sonoko: Settings > Connect > **Franchise Collections**. Press **Preview Changes**, then tick **Enable**,
   save, and press **Sync Now**. The direction of Shoko Groups sync doesn't matter for this.
4. Jellyfin: turn on its settings to group movies, and shows, into collections. The library then shows one tile per
   franchise, and the shows and movies inside it.

Jellyfin's grouping covers every library on the server. Some of its filters, such as genre or watched, list the separate
shows again.

## Applying changes in Jellyfin

Add Jellyfin in Sonoko's Settings > Connect to see, on System > Status, whether Shokofin's live link to Shoko is up,
how its events are set, its library structure, and whether a library scan is running.

Shokofin builds its library folders (its virtual file system) when Jellyfin scans the library. After a Sonoko group
sync, or after changing a Shokofin structure setting:

1. Run a library scan in Jellyfin.
2. If shows keep their old layout, turn on **Force Full VFS Generation on Next Library Refresh** in Shokofin and scan
   again.
3. With collections on, **Automatically Reconstruct Collections** (on by default) rebuilds them after the scan.

Shoko announces each series Sonoko moves. Shokofin can act on that between scans if its **Metadata Events** are on (the
global setting is off by default), but a library scan is the dependable way to apply a regrouping.

Shokofin warns that changing **Default Specials Placement Within Seasons** requires recreating the libraries that use
it. Settle that setting before the first scan.

## The settings involved

| Where | Setting | Values | Default |
| --- | --- | --- | --- |
| Sonoko: Settings > Shoko > Shoko Groups | **Direction** | Off · Franchises drive Shoko groups · Shoko groups drive franchises · Franchises place new series, then Shoko groups win | Off |
| Sonoko: Settings > Shoko > Shoko Groups | **Name Groups After Franchises** | On · Off | On |
| Shoko: server settings | **Auto-group series** (`AutoGroupSeries`) | On · Off | Off |
| Shokofin: Library settings | **Default Library Structure Mode** | AniDB Anime Structure · Shoko Group Structure · TheMovieDb Shows & Movies Structure | AniDB Anime |
| Shokofin: Library settings | **Default Shoko Group Structure Season Ordering** | Let Shoko decide · Release date · Chronological (two variants, experimental) | Let Shoko decide |
| Shokofin: Library settings | **Separate Movies from Shows** | On · Off | Off |
| Shokofin: Collection settings | **Collections** | Do not create collections · Create collections for movies · Create collections for movies and shows | Do not create |
| Shokofin: Collection settings | **Require Two Entries for a Collection** | On · Off | On |
| Sonoko: Settings > Connect > Franchise Collections | **Enable** | On · Off | Off |
| Shokofin: SignalR / library settings | **Metadata Events** | On · Off | Off (global), On (per library) |

Shokofin can also override the library structure for a single Shoko series in its **Series** settings tab. Everything
below applies to series left on the default.

With every default in place, nothing is combined: Sonoko doesn't touch Shoko's groups, Shoko gives each series a group
of its own, and Shokofin makes one show per anime anyway.

## How Shokofin reads Shoko's groups

Shoko keeps every series in exactly one group, and groups can contain other groups. Shokofin's rules:

1. **A series' own group decides.** Shokofin asks Shoko for the group a series sits in directly, not the top-level group
   above it, and builds the show from the series directly in that group.
2. **A group holding only series becomes one show.** Each series is a season, in air-date order under the default
   season ordering. The show takes the group's name (with Shokofin's default title source).
3. **A group holding other groups is not combined.** Each series directly in it becomes a show of its own. Each group
   inside it is read by the same rules, so the deepest groups become shows.
4. **Groups above the shows become collections**, when **Collections** is set to *movies and shows*. A collection is
   only made when it would hold two or more entries, while **Require Two Entries for a Collection** is on.
5. **Movies** in a group are seasons of its show, unless **Separate Movies from Shows** is on. Then they leave the show,
   and the group becomes a collection holding the show and its movies (with collections for movies and shows).

```
Rule 2: a group of series                     Rule 3: a group holding a group

Group "My Show"                               Group "My Show"
 ├─ My Show (2020)                             ├─ My Show (2020)              → show of its own
 ├─ My Show 2nd Season                         ├─ My Show 2nd Season          → show of its own
 └─ My Show: The Movie                         └─ Group "Movies"              → show "Movies"
                                                   └─ My Show: The Movie
        ▼
Show "My Show"
 ├─ Season 1: My Show (2020)
 ├─ Season 2: My Show 2nd Season
 └─ Season 3: My Show: The Movie
```

How each Shokofin structure uses groups:

| Shokofin structure | What becomes a show | What groups are used for |
| --- | --- | --- |
| **AniDB Anime** | Each anime | Collections only: each show's collection is the Shoko group its series sits in. |
| **Shoko Group** | Each group holding only series (rules 1 to 3) | Shows, and the groups above them as collections. |
| **TheMovieDb Shows & Movies** | Each TMDB show or movie the anime are linked to | Collections only. |

So Sonoko's group sync shapes Jellyfin's **shows** only with the Shoko Group structure. With the other two structures
it shapes **collections**, if collections for movies and shows are on.

## What Sonoko does to Shoko's groups

| Direction | Writes to Shoko? | Groups after a sync |
| --- | --- | --- |
| **Off** | No | As Shoko and you left them. |
| **Franchises drive Shoko groups** | Yes | Each franchise's series directly in one top-level group, named after the franchise if **Name Groups After Franchises** is on. Subgroups are kept, as described below. |
| **Shoko groups drive franchises** | No | Unchanged. Sonoko reshapes its franchises to match the groups instead, and records each group's details. |
| **Franchises place new series, then Shoko groups win** | Yes, for new series | A series Sonoko hasn't placed yet goes directly into its franchise's group. A series you move in Shoko stays where you put it, and its franchise follows. |

Points that matter for Shokofin:

- **The hybrid direction** means *Franchises place new series, then Shoko groups win*.
- **Sonoko makes flat groups.** A series it moves always goes directly into the franchise's top-level group, never into a
  subgroup, so a franchise group Sonoko builds becomes one show (rule 2).
- **Sonoko doesn't remove subgroups.** A series already in a subgroup of its franchise's group stays there. With the
  Shoko Group structure that franchise is then several shows (rule 3), and a new series Sonoko adds to the top-level
  group becomes a show of its own beside them.
- **Recorded subgroups are rebuilt.** Once a direction where groups lead has recorded a group's subgroups, a direction
  where franchises lead writes them back, including to a Shoko installed afresh. Jellyfin then shows the same split it
  showed before.
- **Series outside franchises are never moved**, and a group shared with them is never taken over. Such a series keeps
  its own group, so it remains its own show.
- **Only anime Shoko has take part.** An announced sequel joins the show once Shoko has its files.

## Every combination at a glance

What the example franchise looks like in Jellyfin, with no subgroups in Shoko. Under the AniDB Anime and TheMovieDb
structures, "collection" requires **Collections** set to *movies and shows*.

| Sonoko direction | Shokofin: AniDB Anime | Shokofin: Shoko Group | Shokofin: TheMovieDb |
| --- | --- | --- | --- |
| **Off**, Shoko auto-grouping off | 3 shows, no collection | 3 shows, no collection | TMDB's shows and movies, no collection |
| **Off**, Shoko auto-grouping on | 3 shows in one collection | 1 show, grouped by Shoko's relation rules | TMDB's shows and movies, in one collection |
| **Franchises drive Shoko groups** | 3 shows in a franchise collection | **1 show per franchise** | TMDB's shows and movies, in a franchise collection |
| **Shoko groups drive franchises** | Same as Off: Jellyfin is unaffected | Same as Off: Jellyfin is unaffected | Same as Off: Jellyfin is unaffected |
| **Franchises place new series, then Shoko groups win** | As *Franchises drive*, except series you moved | As *Franchises drive*, except series you moved | As *Franchises drive*, except series you moved |

With **Separate Movies from Shows** on, the movie leaves the show in the Shoko Group column. Under collections for
movies and shows, the franchise then becomes a collection holding the show and the movie.

**Franchise Collections**, made by Sonoko, are apart from this table: they need no groups, and go with the AniDB Anime column and
Shokofin's own collections off (recipe G).

With subgroups in a franchise's group, the Shoko Group column follows rule 3: series directly in the top-level group
are shows of their own, each subgroup holding only series is one show, and the top-level group is a collection.

## Moving to a new Shoko or Jellyfin

When groups have led at least once (**Shoko groups drive franchises**, or the hybrid direction), each franchise holds
everything set on its group: custom name and description, preferred series, your tags, preferred images, and nested
subgroups. To rebuild the same Jellyfin layout on a fresh Shoko:

1. Point Sonoko at the new Shoko (Settings > Shoko > Connection). Sonoko forgets the old Shoko's group numbers and keeps
   the recorded details.
2. Let the new Shoko import your files and fetch metadata.
3. Choose **Franchises drive Shoko groups**, **Preview Changes**, then **Sync Now**. The groups, and with them
   Shokofin's shows and collections, come back as they were. Images Shoko hasn't fetched yet are set on a later sync.
4. Scan the Jellyfin library.

A fresh Sonoko restored from a Sonoko backup keeps the recorded details too: they are in its database.

## Troubleshooting

| What you see in Jellyfin | Cause | Fix |
| --- | --- | --- |
| Every anime is its own show | Shokofin is on the AniDB Anime structure, or Sonoko's direction is Off or *Shoko groups drive franchises* | Recipe A. |
| A franchise is split into several shows | Its Shoko group contains a subgroup (rule 3) | Move the subgroup's series into the top-level group in Shoko, then sync. If groups led before, the subgroup was recorded: change it in Shoko with the hybrid direction on, so Sonoko records the new layout. |
| One anime appears as a show of its own beside the franchise's show | It sits directly in a group that also holds subgroups, or it's in another group | Move it into the franchise's group of series, or into the right subgroup. |
| A franchise merged into an unrelated show | They share a Shoko group with a series outside Sonoko's franchises, which Sonoko never takes over | Give the outside series its own group in Shoko, or add it to Sonoko. |
| The show has the wrong name | **Name Groups After Franchises** is off, or Shokofin's title source isn't Shoko | Turn the Sonoko setting on, or rename the franchise in Sonoko; check Shokofin's Title Settings. |
| Seasons in an unexpected order | Shokofin's season ordering | Set **Default Shoko Group Structure Season Ordering** to release date. |
| The movie isn't a season | **Separate Movies from Shows** is on | Turn it off, or use the collection it creates. |
| No collection for a franchise | Shokofin's collections are off, or it holds one entry while **Require Two Entries** is on | Set **Collections** to *movies and shows*, or use recipe G. |
| A franchise has two collections | Both Shokofin and Sonoko make them | Set Shokofin's **Collections** to **Do not create collections**. |
| Nothing changed after a sync | Jellyfin hasn't scanned since | [Applying changes in Jellyfin](#applying-changes-in-jellyfin). |
| An app shows fewer seasons than Jellyfin's web client | Usually Jellyfin's whole-show episode list missing some seasons' episodes (they keep an old show's key after a regrouping), which apps that load a show in one go rely on; or the app itself | Open the franchise page's **Jellyfin** button: it flags the first case. Fix it in Jellyfin with Refresh Metadata, Replace all metadata, on the show. |
| Episodes show the show's poster instead of a still | Jellyfin stores a poster as the episodes' picture; or the app is set to use the show's art (Moonfin: Use Series Thumbnails) | The franchise page's **Jellyfin** button counts each season's episode pictures. For stored posters: Refresh Metadata with Replace all metadata and Replace existing images on the show. |
| A season's count is higher than the episodes it lists | Missing episodes, which Shokofin adds (**Add Missing Episodes/Seasons**) and Jellyfin counts but hides | Show missing episodes in your Jellyfin display settings, or turn the Shokofin setting off. |
| Groups went back to Sonoko's layout after you rearranged them in Shoko | Direction is *Franchises drive Shoko groups*, so Sonoko's franchises win | Use the hybrid direction (recipe B) or *Shoko groups drive franchises* (recipe E). |
