// Sonoko: files linked to the wrong episode in Shoko, and the changes that put links right (Activity > Duplicates >
// Wrong Links, Activity > Dump Folder, and Undo in History).
import { useQueryClient } from '@tanstack/react-query';
import { useCallback } from 'react';
import useApiMutation from 'Helpers/Hooks/useApiMutation';
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import { ApiError } from 'Utilities/Fetch/fetchJson';
import translate from 'Utilities/String/translate';

/** An AniDB episode. */
export interface LinkedEpisode {
  eid: number;
  aid: number;
  number: number;
  /** AniDB's episode type: 1 is a regular episode. */
  type: number;
  title?: string;
}

export interface Suspect {
  fileId: number;
  path: string;
  name: string;
  originalName?: string;
  size: number;
  ed2k?: string;
  seriesId?: number;
  seriesTitle?: string;
  aid: number;
  episode: LinkedEpisode;
  proposed?: LinkedEpisode;
  outcome: 'mislink' | 'mislinkSpare' | 'review' | 'fits' | 'unknown';
  confidence: 'high' | 'low';
  reason: string;
}

export interface SuspectsReport {
  records: Suspect[];
  /** Links the user said are right. */
  marked: Suspect[];
  counts: { linkedEpisodes: number; wholeEpisodes: number; anime: number };
}

export const useSuspects = () => {
  return useApiQuery<SuspectsReport>({ path: '/links/suspects' });
};

/** Reloads every list a change of a link or a file can show in. */
export function useRefreshLinks() {
  const queryClient = useQueryClient();

  return useCallback(() => {
    for (const path of [
      '/links/suspects',
      '/duplicates',
      '/dumpfolder',
      '/history',
      '/health',
    ]) {
      queryClient.invalidateQueries({ queryKey: [path] });
    }
  }, [queryClient]);
}

export const useMarkLink = (fileId: number) => {
  const refresh = useRefreshLinks();

  return useApiMutation<unknown, { correct: boolean }>({
    path: `/links/${fileId}`,
    method: 'PUT',
    mutationOptions: { onSuccess: refresh },
  });
};

interface FixBody {
  eid: number;
  currentEid: number;
  size: number;
  ed2k?: string;
}

export const useFixLink = (fileId: number) => {
  const refresh = useRefreshLinks();

  return useApiMutation<unknown, FixBody>({
    path: `/links/${fileId}/fix`,
    method: 'POST',
    // Also after a refusal: the list was out of date.
    mutationOptions: { onSettled: refresh },
  });
};

export const useUndoChange = (changeId: number | string) => {
  const refresh = useRefreshLinks();

  return useApiMutation<unknown, { onlyCopy: boolean }>({
    path: `/links/changes/${changeId}/undo`,
    method: 'POST',
    mutationOptions: { onSuccess: refresh },
  });
};

interface ReleaseRecord {
  CrossReferences?: { AnidbEpisodeID: number }[];
}

interface UndoRefusal {
  message?: string;
  onlyCopy?: boolean;
  saved?: ReleaseRecord | null;
  current?: ReleaseRecord | null;
}

export function undoRefusal(error: ApiError | null) {
  return error?.statusCode === 409
    ? (error.statusBody as unknown as UndoRefusal)
    : undefined;
}

/** The episodes a release record links to, by AniDB ID. */
export function recordText(record: ReleaseRecord | null | undefined) {
  const eids = record?.CrossReferences?.map((link) => link.AnidbEpisodeID);

  return eids?.length ? eids.join(', ') : translate('NoLink');
}

const TYPES: Record<number, string> = {
  2: 'C',
  3: 'S',
  4: 'T',
  5: 'P',
  6: 'O',
};

/** "10 – Title"; specials as AniDB writes them, such as S1. */
export function episodeText(episode: LinkedEpisode | null | undefined) {
  if (!episode) {
    return '';
  }

  const number = `${TYPES[episode.type] ?? ''}${episode.number}`;

  return episode.title ? `${number} – ${episode.title}` : number;
}
