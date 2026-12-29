// Sonoko: choosing a picture on the Artwork page, and undoing it. Each answer carries the changed items' new pictures,
// so the page follows without reading every library again.
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useCallback } from 'react';
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import fetchJson, { ApiError } from 'Utilities/Fetch/fetchJson';
import getQueryPath from 'Utilities/Fetch/getQueryPath';
import getQueryString from 'Utilities/Fetch/getQueryString';
import { Artwork, ArtworkChange, ArtworkItem, ArtworkSlot } from './useArtwork';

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

export interface ArtworkResult {
  images: Record<string, ArtworkItem['images']>;
  failed: { id: string; name: string | null; error: string }[];
  changes: ArtworkChange[];
}

export type ArtworkPick = { itemId: string; slot: ArtworkSlot } & (
  | { uid: string }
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

/** Puts a change's pictures on the page. */
function useShowResult(seriesId: number) {
  const queryClient = useQueryClient();

  return useCallback(
    ({ images, changes }: ArtworkResult) => {
      const withImages = <T extends ArtworkItem>(item: T): T =>
        images[item.id] ? { ...item, images: images[item.id] } : item;

      queryClient.setQueriesData<Artwork>(
        { queryKey: [`/series/${seriesId}/artwork`], exact: false },
        (page) =>
          page?.shows
            ? {
                ...page,
                changes,
                shows: page.shows.map((show) => ({
                  ...withImages(show),
                  seasons: show.seasons.map(withImages),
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
  file: File
) {
  const formData = new FormData();
  formData.append('file', file);

  const path = `/series/${seriesId}/artwork/upload`;
  const response = await fetch(
    getQueryPath(path) + getQueryString({ itemId, slot }),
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
    mutationFn: ({ itemId, slot, ...pick }) =>
      'file' in pick
        ? upload(seriesId, itemId, slot, pick.file)
        : fetchJson<ArtworkResult, unknown>({
            path: getQueryPath(`/series/${seriesId}/artwork/choice`),
            method: 'PUT',
            headers: headers(),
            body: { itemId, slot, uid: pick.uid },
          }),
    onSuccess: showResult,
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
