// Sonoko: a franchise's layout overrides, read and changed for the Layout editor.
import { useMutation, useQueryClient } from '@tanstack/react-query';
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import fetchJson, { ApiError } from 'Utilities/Fetch/fetchJson';
import getQueryPath from 'Utilities/Fetch/getQueryPath';

/** An override as the engine stores it: one key naming the kind. */
export type OverrideAction =
  | { order: { after_aid: number } }
  | { main_line: { on: boolean } }
  | { merge_display: { into_aid: number } }
  | { hide: Record<string, never> }
  | { pin: Record<string, never> }
  | { detach: { cuts: [number, number][] } }
  | { cut_edge: { related_aid: number } }
  | { title: { text: string } };

export interface FranchiseOverride {
  id: number;
  seriesId: number;
  aid?: number | null;
  /** order | main_line | merge_display | hide | pin | detach | cut_edge | title */
  kind: string;
  action: OverrideAction;
  createdAt: string;
  /** The anime it names is no longer in the franchise, so it does nothing. */
  orphaned: boolean;
}

/** One change: add an override, or remove one. Several run in order. */
export type LayoutStep =
  | { add: { aid?: number; action: OverrideAction } }
  | { remove: number };

const DEFAULT_OVERRIDES: FranchiseOverride[] = [];

function overridesPath(seriesId: number) {
  return `/series/${seriesId}/override`;
}

export function useFranchiseOverrides(seriesId: number, isEnabled = true) {
  const result = useApiQuery<FranchiseOverride[]>({
    path: overridesPath(seriesId),
    queryOptions: { enabled: isEnabled },
  });

  return { ...result, data: result.data ?? DEFAULT_OVERRIDES };
}

function request<T>(path: string, method: string, body?: unknown) {
  return fetchJson<T, unknown>({
    path: getQueryPath(path),
    method,
    body,
    headers: {
      'X-Api-Key': window.Sonoko.apiKey,
      'X-Sonoko-Client': 'Sonoko',
    },
  });
}

/** Applies layout steps one after another, then reloads the franchises, their episodes and the overrides. */
export function useChangeLayout(seriesId: number) {
  const queryClient = useQueryClient();

  const { mutate, isPending, error } = useMutation<
    void,
    ApiError,
    LayoutStep[]
  >({
    mutationFn: async (steps) => {
      for (const step of steps) {
        if ('remove' in step) {
          await request(`/override/${step.remove}`, 'DELETE');
        } else {
          await request(overridesPath(seriesId), 'POST', step.add);
        }
      }
    },
    onSettled: () => {
      // A detach or pin can create, merge or remove franchises, so reload them all.
      queryClient.invalidateQueries({ queryKey: [overridesPath(seriesId)] });
      queryClient.invalidateQueries({ queryKey: ['/series'] });
      queryClient.invalidateQueries({ queryKey: ['/episode'] });
    },
  });

  return { changeLayout: mutate, isChanging: isPending, changeError: error };
}
