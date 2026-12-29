// Sonoko: choosing a picture on the Artwork page, and undoing it. Each answer carries the changed items' new pictures,
// so the page follows without reading every library again.
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useCallback } from 'react';
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import fetchJson, { ApiError } from 'Utilities/Fetch/fetchJson';
import getQueryPath from 'Utilities/Fetch/getQueryPath';
import getQueryString from 'Utilities/Fetch/getQueryString';
import { Artwork, ArtworkItem, ArtworkSlot } from './useArtwork';

export interface ArtworkCandidate {
  uid: string;
  source: string;
  language: string | null;
  width: number | null;
  height: number | null;
  available: boolean;
  preferred: boolean;
  url: string;
}

/** A picture another site offers. Choosing it has Sonoko fetch it. */
export interface RemotePicture {
  id: string;
  language: string | null;
  width: number | null;
  height: number | null;
  /** Who made it, on MediUX. */
  creator: string | null;
  /** The TMDB season it is for, not the whole show. */
  season: number | null;
  url: string;
}

export interface ArtworkSite {
  source: string;
  name: string;
  state: 'off' | 'ok' | 'failed';
  message?: string | null;
  images: RemotePicture[];
}

/** The TMDB season an anime was taken for: the sites count seasons that way. */
export interface ArtworkSeason {
  aid: number;
  show: string;
  number: number;
  byHand: boolean;
  certain: boolean;
  agreement: number | null;
  seasons: { number: number; title: string }[];
  /** The franchise's other anime in it. */
  others: string[];
}

export interface ArtworkSources {
  season: ArtworkSeason | null;
  /** Whether Shoko links it to anything on TMDB. */
  matched: boolean;
  sources: ArtworkSite[];
}

export interface ArtworkResult {
  images: Record<string, ArtworkItem['images']>;
  own: Record<string, ArtworkItem['own']>;
  failed: { id: string; name: string | null; error: string }[];
  changes: Artwork['changes'];
}

export type ArtworkPick = {
  itemId: string;
  slot: ArtworkSlot;
  /** For this item alone, not for all that share its entry. */
  own: boolean;
} & (
  | { uid: string }
  | { remote: { source: string; id: string } }
  | { file: File }
);

const headers = () => ({
  'X-Api-Key': window.Sonoko.apiKey,
  'X-Sonoko-Client': 'Sonoko',
});

export function useArtworkCandidates(
  seriesId: number,
  itemId: string,
  slot: ArtworkSlot
) {
  return useApiQuery<ArtworkCandidate[]>({
    path: `/series/${seriesId}/artwork/candidates`,
    queryParams: { itemId, slot },
    queryOptions: { staleTime: 0, gcTime: 0, refetchOnWindowFocus: false },
  });
}

const sourcesPath = (seriesId: number) => `/series/${seriesId}/artwork/sources`;

export function useArtworkSources(
  seriesId: number,
  itemId: string,
  slot: ArtworkSlot
) {
  return useApiQuery<ArtworkSources>({
    path: sourcesPath(seriesId),
    queryParams: { itemId, slot },
    queryOptions: { staleTime: 0, gcTime: 0, refetchOnWindowFocus: false },
  });
}

/** Sets the TMDB season an anime is, or leaves it to its episodes again. */
export function useSetArtworkSeason(seriesId: number) {
  const queryClient = useQueryClient();

  return useMutation<unknown, ApiError, { aid: number; number: number | null }>(
    {
      mutationFn: ({ aid, number }) =>
        fetchJson<unknown, unknown>({
          path: getQueryPath(`/artwork/season/${aid}`),
          method: 'PUT',
          headers: headers(),
          body: { number },
        }),
      onSuccess: () =>
        queryClient.invalidateQueries({ queryKey: [sourcesPath(seriesId)] }),
    }
  );
}

/** Puts a change's pictures on the page. */
function useShowResult(seriesId: number) {
  const queryClient = useQueryClient();

  return useCallback(
    ({ images, own, changes }: ArtworkResult) => {
      const withImages = <T extends ArtworkItem>(item: T): T => ({
        ...item,
        images: images[item.id] ?? item.images,
        own: own[item.id] ?? item.own,
      });

      queryClient.setQueriesData<Artwork>(
        { queryKey: [`/series/${seriesId}/artwork`], exact: false },
        (page) =>
          page?.shows
            ? {
                ...page,
                changes,
                shows: page.shows.map((show) => ({
                  ...withImages(show),
                  seasons: show.seasons.map((season) => ({
                    ...withImages(season),
                    stills: season.stills.map(withImages),
                  })),
                })),
                movies: page.movies.map(withImages),
                collections: page.collections.map(withImages),
              }
            : page
      );
      // Activity > History shows it too.
      queryClient.invalidateQueries({ queryKey: ['/history'] });
    },
    [queryClient, seriesId]
  );
}

async function upload(
  seriesId: number,
  itemId: string,
  slot: ArtworkSlot,
  own: boolean,
  file: File
) {
  const formData = new FormData();
  formData.append('file', file);

  const path = `/series/${seriesId}/artwork/upload`;
  const response = await fetch(
    getQueryPath(path) + getQueryString({ itemId, slot, own }),
    { method: 'POST', headers: headers(), body: formData }
  );
  const body = await response.json().catch(() => undefined);

  if (!response.ok) {
    throw new ApiError(path, response.status, response.statusText, body);
  }

  return body as ArtworkResult;
}

export function useChooseArtwork(seriesId: number) {
  const showResult = useShowResult(seriesId);

  return useMutation<ArtworkResult, ApiError, ArtworkPick>({
    mutationFn: ({ itemId, slot, own, ...pick }) =>
      'file' in pick
        ? upload(seriesId, itemId, slot, own, pick.file)
        : fetchJson<ArtworkResult, unknown>({
            path: getQueryPath(`/series/${seriesId}/artwork/choice`),
            method: 'PUT',
            headers: headers(),
            body: { itemId, slot, own, ...pick },
          }),
    onSuccess: showResult,
  });
}

/** Gives an item the picture it shares again. */
export function useShareArtwork(seriesId: number) {
  const showResult = useShowResult(seriesId);

  return useMutation<
    ArtworkResult,
    ApiError,
    { itemId: string; slot: ArtworkSlot }
  >({
    mutationFn: (place) =>
      fetchJson<ArtworkResult, unknown>({
        path:
          getQueryPath(`/series/${seriesId}/artwork/choice`) +
          getQueryString({ ...place }),
        method: 'DELETE',
        headers: headers(),
      }),
    onSuccess: showResult,
  });
}

/** Follows a set that was applied, or stops. */
export function useFollowSet(seriesId: number) {
  const queryClient = useQueryClient();

  return useMutation<
    { follow: boolean },
    ApiError,
    { batch: number; follow: boolean }
  >({
    mutationFn: ({ batch, follow }) =>
      fetchJson<{ follow: boolean }, unknown>({
        path: getQueryPath(`/artwork/sets/${batch}/follow`),
        method: 'PUT',
        headers: headers(),
        body: { follow },
      }),
    onSuccess: ({ follow }, { batch }) => {
      queryClient.setQueriesData<Artwork>(
        { queryKey: [`/series/${seriesId}/artwork`], exact: false },
        (page) =>
          page?.changes
            ? {
                ...page,
                changes: page.changes.map((change) =>
                  'batch' in change && change.batch === batch
                    ? { ...change, follow }
                    : change
                ),
              }
            : page
      );
    },
  });
}

export function useUndoArtwork(seriesId: number) {
  const showResult = useShowResult(seriesId);

  return useMutation<ArtworkResult, ApiError, number>({
    mutationFn: (id) =>
      fetchJson<ArtworkResult, unknown>({
        path: getQueryPath(`/artwork/changes/${id}/undo`),
        method: 'POST',
        headers: headers(),
      }),
    onSuccess: showResult,
  });
}
