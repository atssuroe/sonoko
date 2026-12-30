// Sonoko: the Artwork page's data (`docs/artwork.md`): what Jellyfin shows for a franchise, and the Shoko or TMDB entry
// each picture is kept on.
import useApiQuery from 'Helpers/Hooks/useApiQuery';

export type ArtworkSlot =
  | 'primary'
  | 'backdrop'
  | 'logo'
  | 'banner'
  | 'thumb'
  | 'art'
  | 'disc'
  // An episode's one picture.
  | 'still';

/** The kinds Shokofin supplies. Sonoko keeps the others itself, for one item at a time. */
export const SUPPLIED: ArtworkSlot[] = ['primary', 'backdrop', 'logo', 'still'];

/** Why an episode's picture isn't its own: it is one of the show's, or there is none. */
export type StillState = 'none' | 'showPoster' | 'poster' | 'repeated';

export interface ArtworkEntry {
  kind:
    | 'shokoSeries'
    | 'shokoEpisode'
    | 'tmdbShow'
    | 'tmdbSeason'
    | 'tmdbEpisode'
    | 'tmdbMovie'
    | 'tmdbCollection';
  id: number | string;
}

/** A picture of an item's own: there, lost until the next check, or lost twice in a day and left. */
export interface ArtworkOwn {
  change: number;
  state: 'kept' | 'lost' | 'left';
}

export interface ArtworkItem {
  id: string;
  kind: 'show' | 'season' | 'episode' | 'movie' | 'collection';
  name: string | null;
  number: number | null;
  library: string | null;
  url: string;
  images: Partial<
    Record<ArtworkSlot, { tag: string; url: string; state?: StillState }[]>
  >;
  /** The kinds that can be chosen: those its library keeps. */
  slots: ArtworkSlot[];
  entry: ArtworkEntry | null;
  aid: number | null;
  sharedWith: string[];
  preferred: 'on' | 'off' | 'unsure';
  own: Partial<Record<ArtworkSlot, ArtworkOwn>>;
  /** What it is about, which a picture of its own is kept under. Items with the same share it. */
  place: { kind: string; main: string | null };
  /** Files beside the videos that Jellyfin uses before any chosen picture. */
  inTheWay: Partial<Record<ArtworkSlot, string>> | null;
}

export interface ArtworkSeason extends ArtworkItem {
  episodes: number;
  /** Its episodes, each with its picture. */
  stills: ArtworkItem[];
  otherFranchise: boolean;
  anime: number[];
}

export interface ArtworkShow extends ArtworkItem {
  seasons: ArtworkSeason[];
}

export interface ArtworkMovie extends ArtworkItem {
  anime: number[];
}

export interface ArtworkWarning {
  kind:
    | 'oldJellyfin'
    | 'noSettings'
    | 'noLibrary'
    | 'noShoko'
    | 'preferredOff'
    | 'savesArtwork';
  detail: string | string[] | null;
}

export interface ArtworkAnime {
  aid: number;
  title: string;
  shokoSeriesId: number | null;
  inJellyfin: boolean;
}

export interface ArtworkChange {
  id: number;
  at: string;
  slot: ArtworkSlot;
  entry: ArtworkEntry;
  source: string;
  items: { id: string; name: string | null; kind: string }[];
  state: 'pending' | 'applied' | 'undone';
  canUndo: boolean;
  own: boolean;
}

/** A whole set, applied and undone together. */
export interface ArtworkSetChange {
  batch: number;
  at: string;
  label: string;
  slots: { slot: ArtworkSlot; count: number }[];
  state: 'applied' | 'undone';
  canUndo: boolean;
  /** Its new pictures are added by themselves. */
  follow: boolean;
  /** Missing pictures Sonoko filled in, not a set. */
  fill: boolean;
}

export interface Artwork {
  jellyfinVersion: string;
  structure: string | null;
  libraries: string[];
  warnings: ArtworkWarning[];
  anime: ArtworkAnime[];
  shows: ArtworkShow[];
  movies: ArtworkMovie[];
  collections: ArtworkItem[];
  changes: (ArtworkChange | ArtworkSetChange)[];
}

export function stillState(episode: ArtworkItem): StillState | null {
  const picture = episode.images.still?.[0];

  return picture ? picture.state ?? null : 'none';
}

export default function useArtwork(seriesId: number) {
  return useApiQuery<Artwork>({
    path: `/series/${seriesId}/artwork`,
    queryOptions: { staleTime: 0, refetchOnWindowFocus: false },
  });
}
