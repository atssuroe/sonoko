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
  | 'disc';

export interface ArtworkEntry {
  kind:
    | 'shokoSeries'
    | 'shokoEpisode'
    | 'tmdbShow'
    | 'tmdbSeason'
    | 'tmdbMovie'
    | 'tmdbCollection';
  id: number | string;
}

export interface ArtworkItem {
  id: string;
  kind: 'show' | 'season' | 'movie' | 'collection';
  name: string | null;
  number: number | null;
  library: string | null;
  url: string;
  images: Partial<Record<ArtworkSlot, { tag: string; url: string }[]>>;
  /** The kinds that can be chosen: those its library keeps. */
  slots: ArtworkSlot[];
  entry: ArtworkEntry | null;
  aid: number | null;
  sharedWith: string[];
  preferred: 'on' | 'off' | 'unsure';
}

export interface ArtworkSeason extends ArtworkItem {
  episodes: number;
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
  kind: 'oldJellyfin' | 'noSettings' | 'noLibrary' | 'noShoko' | 'preferredOff';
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
  changes: ArtworkChange[];
}

export default function useArtwork(seriesId: number) {
  return useApiQuery<Artwork>({
    path: `/series/${seriesId}/artwork`,
    queryOptions: { staleTime: 0, refetchOnWindowFocus: false },
  });
}
