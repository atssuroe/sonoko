// Sonoko: what the last check for missing artwork found, in every library Shokofin fills.
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import { ArtworkSlot, StillState } from 'Series/Franchise/Artwork/useArtwork';

export interface MissingEpisode {
  id: string;
  name: string | null;
  number: number | null;
  season: number | null;
  show: string | null;
  showId: string | null;
  library: string;
  url: string;
  seriesId: number | null;
  state: StillState;
  /** Shoko and TMDB were asked, and have none. */
  tried: boolean;
}

export interface MissingItem {
  id: string;
  kind: 'show' | 'season' | 'movie' | 'collection';
  name: string | null;
  show: string | null;
  library: string | null;
  url: string;
  seriesId: number | null;
  missing: ArtworkSlot[];
  /** Those looked for in vain. */
  tried: ArtworkSlot[];
}

export interface MissingArtworkReport {
  /** None before the first check. */
  at: string | null;
  problem?: string | null;
  episodeCount: number;
  episodes: MissingEpisode[];
  items: MissingItem[];
}

export default function useMissingArtwork() {
  return useApiQuery<MissingArtworkReport>({
    path: '/artwork/missing',
    queryOptions: { staleTime: 0 },
  });
}
