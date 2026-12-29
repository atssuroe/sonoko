// Sonoko: MediUX's sets for a franchise, and where each of a set's pictures would go.
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import { ArtworkSlot } from './useArtwork';

export interface ArtworkSet {
  kind: string;
  id: number;
  title: string | null;
  creator: string | null;
  language: string | null;
  downloads: number | null;
  updated: string | null;
  /** How many of its pictures are for something of the franchise in Jellyfin. */
  posters: number;
  titleCards: number;
  backdrops: number;
  logos: number;
  thumbs: number;
  cover: { url: string; wide: boolean } | null;
}

export interface ArtworkSets {
  sets: ArtworkSet[];
  /** Whether Shoko links the franchise to anything on TMDB. */
  matched: boolean;
  /** How many episodes a title card could be for. */
  episodes: number;
}

export interface SetPick {
  itemId: string;
  slot: ArtworkSlot;
  own: boolean;
  url: string;
  width: number | null;
  height: number | null;
  /** The picture there now was chosen by itself. */
  picked: boolean;
  /** The TMDB season of its anime is uncertain. */
  unsure: boolean;
  /** Every item it would show on. */
  on: string[];
}

export interface ArtworkSetPreview {
  title: string;
  creator: string;
  description: string | null;
  language: string | null;
  pictures: number;
  /** The boxset it is part of. */
  boxset: number | null;
  /** How many sets it is made of: more than one only in a boxset. */
  sets: number;
  picks: SetPick[];
}

export function useArtworkSets(seriesId: number) {
  return useApiQuery<ArtworkSets>({
    path: `/series/${seriesId}/artwork/sets`,
    queryOptions: { staleTime: 5 * 60 * 1000, refetchOnWindowFocus: false },
  });
}

/** Which set to look at. */
export type SetName = Pick<ArtworkSet, 'kind' | 'id' | 'title'>;

export function useArtworkSet(seriesId: number, set: SetName) {
  return useApiQuery<ArtworkSetPreview>({
    path: `/series/${seriesId}/artwork/sets/${set.kind}/${set.id}`,
    queryOptions: { staleTime: 0, gcTime: 0, refetchOnWindowFocus: false },
  });
}
