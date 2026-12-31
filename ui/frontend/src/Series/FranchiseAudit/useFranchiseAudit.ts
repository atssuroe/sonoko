// Sonoko: which anime sit in another franchise than AniDB's relations would give them, and moving or keeping them.
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useCallback, useState } from 'react';
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import fetchJson, { ApiError } from 'Utilities/Fetch/fetchJson';
import getQueryPath from 'Utilities/Fetch/getQueryPath';

const PATH = '/franchise/audit';

export interface AuditHome {
  franchiseId: number;
  title: string;
}

export interface MisplacedAnime {
  aid: number;
  title: string;
  kind: string;
  /** Shoko has it as a series. */
  collected: boolean;
  from: AuditHome;
  /** None: a franchise of its own. */
  to: AuditHome | null;
  /** The relations to an anime of `to`, each of the anime before it. */
  path: { aid: number; title: string; relation: string }[];
  /** What belongs with it, wherever it is. */
  with: { aid: number; title: string }[];
  reason: 'placed' | 'split' | 'cut' | 'other';
  kept: boolean;
}

export interface FranchiseAuditReport {
  franchises: number;
  anime: number;
  /** Related anime Shoko has no data on yet. */
  missing: number;
  misplaced: MisplacedAnime[];
  /** off | franchises | groups | hybrid */
  groupSync: string;
}

function request<T>(path: string, method: string, body: unknown) {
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

export default function useFranchiseAudit() {
  return useApiQuery<FranchiseAuditReport>({
    path: PATH,
    queryOptions: { staleTime: 0, refetchOnWindowFocus: false },
  });
}

/** Moves anime to where AniDB has them, one after another. */
export function useRestoreAnime() {
  const queryClient = useQueryClient();
  const [done, setDone] = useState(0);

  const { mutate, isPending, error, variables } = useMutation<
    void,
    ApiError,
    number[]
  >({
    mutationFn: async (aids) => {
      setDone(0);

      for (const aid of aids) {
        await request(`${PATH}/restore`, 'POST', { aids: [aid] });
        setDone((count) => count + 1);
      }
    },
    onSettled: () => {
      queryClient.invalidateQueries({ queryKey: ['/series'] });
      queryClient.invalidateQueries({ queryKey: ['/episode'] });

      return queryClient.invalidateQueries({ queryKey: [PATH] });
    },
  });

  return {
    restore: mutate,
    isRestoring: isPending,
    restoring: isPending ? variables ?? [] : [],
    done,
    restoreError: error,
  };
}

export function useKeepAnime() {
  const queryClient = useQueryClient();

  const { mutate, isPending, error } = useMutation<
    unknown,
    ApiError,
    { aids: number[]; keep: boolean }
  >({
    mutationFn: (body) => request(`${PATH}/keep`, 'PUT', body),
    onSettled: () => queryClient.invalidateQueries({ queryKey: [PATH] }),
  });
  const keep = useCallback(
    (aid: number, isKept: boolean) => mutate({ aids: [aid], keep: isKept }),
    [mutate]
  );

  return { keep, isKeeping: isPending, keepError: error };
}
