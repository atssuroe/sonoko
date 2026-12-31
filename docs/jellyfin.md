# Jellyfin: artwork and collections

Sonoko works with **Jellyfin 12** libraries made by [Shokofin](https://github.com/ShokoAnime/Shokofin), Shoko's Jellyfin plugin.
It was tested with Jellyfin 12.4 and Shokofin 6.1.1. Other Jellyfin libraries are left alone.

- [Connect Jellyfin](#connect-jellyfin)
- [Have new episodes appear quickly](#have-new-episodes-appear-quickly)
- [See what Jellyfin has](#see-what-jellyfin-has)
- [Choose artwork](#choose-artwork)
- [MediUX sets](#mediux-sets)
- [Fill in missing artwork](#fill-in-missing-artwork)
- [How a choice stays in place](#how-a-choice-stays-in-place)
- [Franchise collections](#franchise-collections)
- [When something isn't right](#when-something-isnt-right)

## Connect Jellyfin

1. In Jellyfin, open **Dashboard > API Keys** and make a key.
2. In Sonoko, open **Settings > Connect > Jellyfin**, enter Jellyfin's address, such as `http://jellyfin:8096`, and the key.
3. Press **Test**, then save.

**For artwork, Sonoko's Shoko key must belong to a Shoko administrator** (**Settings > Shoko**). Shoko lets no one else set
pictures.

Each franchise's page now has a **Jellyfin** and an **Artwork** button, and **System > Status** shows how Jellyfin and Shokofin are
doing.

## Have new episodes appear quickly

These settings decide how soon a file Shoko has identified shows up. **Activity > Timings** lists the ones that add a wait.

| Where | Set it to | Otherwise |
| --- | --- | --- |
| Shokofin: **Auto Connect on Start** | On | The live link to Shoko stays down, and new files wait for a library scan |
| Shokofin: **File Events** | On | The same |
| Jellyfin: `LibraryMonitorDelay` in its `system.xml` | Less than its default of 60 seconds | Jellyfin waits that long after each change |

Shokofin skips new files while a library scan runs. They appear with a later scan.

## See what Jellyfin has

The **Jellyfin** button lists the shows holding the franchise's anime, with each season's number, episode counts and episode
pictures, exactly as Jellyfin sends them to apps. If an app shows less, the app leaves it out. The window flags what Jellyfin
itself gets wrong, such as episodes missing from a show's list, and says how to fix it. It changes nothing.

## Choose artwork

The **Artwork** button opens a page with every show, season, film and collection of the franchise, and the pictures Jellyfin shows
for each now.

1. Press a picture, or an empty place.
2. Pick another, or press **Upload Picture** (JPEG, PNG or WebP, up to 20 MB).
3. Press **Use This Picture**. Jellyfin shows it at once.

**Show Episodes**, under a season, does the same for episode pictures, and marks episodes that have none, a poster, or the same
picture as others.

### Where pictures come from

Shoko's own pictures are always offered. Turn the others on in **Settings > General > Artwork**:

| Source | Good for | Needs |
| --- | --- | --- |
| **MediUX** | Posters, title cards and whole matching sets | Nothing: tick the box |
| **TMDB** | Posters, backdrops, logos, episode stills | A free **Read Access Token** |
| **fanart.tv** | Logos, banners, clear art, discs | A free **Personal Key** |
| **TheTVDB** | Banners. Shows only | A v4 **API Key**. A user-supported key also needs a paid subscription's PIN; a licensed one doesn't |

Opening the picture window sends these sites the TMDB or TVDB ID of the show or film. Nothing is taken unless you choose it, or
ask Sonoko to fill in what is missing.

### Which season is it?

These sites count seasons TMDB's way. Sonoko looks at which TMDB season most of an anime's episodes are linked to in Shoko, and
says which it took. Under 60% agreement it warns you, and never picks by itself. You can choose the season in the window.

### Pictures that belong to several items

Shokofin takes some pictures from one place for several items: a show and its first season share a poster, for example. The page
marks them, and the window lists what else would change. **Only This One** gives a single item a picture of its own.

### Undo

**Changes**, at the bottom of the page, lists what was changed, newest first for each picture. **Undo** puts back what Shoko and
Jellyfin had.

## MediUX sets

**MediUX Sets** lists whole sets of posters, title cards and more made for the franchise.

- Open one to see each picture beside the one it would replace. Tick what you want and use it all at once. Pictures you chose
  one by one start unticked.
- Title cards go on the matching episodes.
- One **Undo** takes the whole set back.
- **Follow This Set** adds what its maker adds or replaces, and title cards for new episodes, twice a day. It never replaces a
  picture you chose or one you left unticked.
- A set that is part of a **boxset** says so, and the whole boxset can be used for the franchise.

## Fill in missing artwork

Sonoko can look for pictures where Jellyfin has none. It only fills empty places, and takes nothing for an anime whose TMDB
season it isn't sure of.

| To fill | Use |
| --- | --- |
| One franchise | **Fill Episode Pictures** and **Fill Other Artwork** on its Artwork page |
| Every library | **Activity > Missing Artwork**, one kind at a time |
| By itself, every day | The daily settings in **Settings > General > Artwork** |

Episodes get the picture Shoko has, or else TMDB's still. The other kinds come from Shoko and every site you turned on, in
the language you choose.

## How a choice stays in place

- **Posters, backdrops, logos and episode pictures** are made Shoko's preferred picture. Shokofin offers that one first, so it
  survives scans, refreshes and regroupings.
- **Thumbs, banners, clear art, discs and Only This One** can't be stored in Shoko, so Sonoko keeps them. If Jellyfin loses one,
  the **Check Artwork** task puts it back within minutes of a library scan, or within an hour.

Sonoko leaves a picture alone for a day if it is replaced twice in a day, and says so on System > Status.

## Franchise collections

Jellyfin can show a franchise as one show with invented seasons, or as a **collection** that holds each show and film as it is.
Sonoko makes the second kind, without using Shoko's groups.

Set it up once:

1. **Shokofin:** set **Default Library Structure Mode** to **AniDB Anime Structure**, and **Collections** to **Do not create
   collections**.
2. **Jellyfin:** run a library scan. Coming from the Shoko Group structure, its shows are made anew, so back Jellyfin up first.
3. **Sonoko:** in **Settings > Connect > Franchise Collections**, press **Preview Changes**. Then tick **Enable**, save, and press **Sync
   Now**.
4. **Jellyfin:** turn on its settings that group movies, and shows, into collections. The library then shows one tile per
   franchise.

What to expect:

- A franchise needs two or more shows or films in Jellyfin.
- The collection takes the franchise's title, and its first show's poster and backdrop. Change them in Jellyfin and yours stay.
- Sonoko only changes collections it made. Shows you add to one stay in it.
- It syncs after each library scan and at least once an hour. A sync that would delete many collections stops and asks you
  to look.
- **Remove All** deletes the collections Sonoko made. Shows, films and files stay.

For films as movies, turn on **Separate Movies from Shows** in Shokofin. In a Shows library they then need a Movies library on
the same folders. Jellyfin's grouping covers every library on the server, and some of its filters list the separate shows again.

Would you rather have one show with a season per anime? See [Shows, seasons and collections with Shokofin](shokofin.md).

## When something isn't right

| What you see | What to do |
| --- | --- |
| Setting a picture is refused | Use a Shoko **administrator's** key in Settings > Shoko |
| A picture is gone after a refresh | The page warns if Shokofin ignores Shoko's preferred picture. Turn on **Respect Preferred Image in Automatic Image Search** there, or use **Only This One** |
| An old `poster.jpg` keeps winning | It lies beside the videos. Delete it, or turn on **Save artwork into media folders** for that library. Libraries on Shokofin's virtual file system should keep it off |
| Episodes change when a poster does | They have no picture of their own, so Jellyfin shows the poster. **Fill Episode Pictures** |
| A site finds nothing | Shoko has no TMDB link for the anime. Link it in Shoko, then open the window again |
| The page says your Jellyfin wasn't tested | It isn't version 12. Things may still work |
| A collection wasn't made | Another collection has that name, or the franchise has only one show or film in Jellyfin. The sync says which |
