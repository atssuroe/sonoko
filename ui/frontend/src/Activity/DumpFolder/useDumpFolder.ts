// Sonoko: the files in the dump folder and the duplicates folder, checked against the episodes the library misses.
import { LinkedEpisode, useRefreshLinks } from 'Activity/Links/links';
import useApiMutation from 'Helpers/Hooks/useApiMutation';
import useApiQuery from 'Helpers/Hooks/useApiQuery';

export type FolderKind = 'dump' | 'duplicates';

export type CheckResult =
  | 'wanted'
  | 'missing'
  | 'afterLinkFix'
  | 'downloading'
  | 'needsReview'
  | 'inLibrary'
  | 'unidentified';

export interface DumpFile {
  id: number;
  folder: FolderKind;
  path: string;
  name: string;
  size: number;
  added: string;
  seriesId?: number;
  seriesTitle?: string;
  quality: string;
  version: number;
  originalPath?: string;
  episode?: LinkedEpisode;
  confidence?: 'high' | 'low' | 'user';
  reason?: string;
  /** None: not checked, or changed since. */
  result?: CheckResult;
  checkedAt?: string;
  ignored: boolean;
  /** Automatic search leaves its episodes alone. */
  searchHeld: boolean;
  beingWritten: boolean;
  audioWarning?: string;
  /** The one to bring back, of the files for its episode. */
  best: boolean;
  /** Set when several files are for this episode. */
  group?: number;
  /** On its way into the library. */
  change?: { id: number; state: string; error?: string };
}

export interface FolderState {
  path?: string;
  state: 'unset' | 'missing' | 'ok';
  count: number;
  size: number;
}

export interface DumpFolderModel {
  records: DumpFile[];
  folders: Record<FolderKind, FolderState>;
  check?: { done: number; total: number; file: string };
}

export interface CheckScope {
  folder?: FolderKind;
  ids?: number[];
  seriesId?: number;
}

export interface RestoreResult {
  id?: number;
  changeId?: number;
  ok: boolean;
  message: string;
}

export const canRestore = (file: DumpFile) =>
  !file.change &&
  !file.ignored &&
  !file.beingWritten &&
  (file.result === 'wanted' ||
    file.result === 'missing' ||
    file.result === 'downloading');

export const useDumpFolder = (seriesId?: number) => {
  return useApiQuery<DumpFolderModel>({
    path: '/dumpfolder',
    queryParams: seriesId ? { seriesId } : undefined,
    queryOptions: {
      // While a check runs or a file is on its way.
      refetchInterval: ({ state }) =>
        state.data?.check || state.data?.records.some((file) => file.change)
          ? 2000
          : false,
    },
  });
};

/** What both folders have for one episode. Checks them first. */
export const useFilesForEpisode = (episodeId?: number) => {
  return useApiQuery<DumpFolderModel>({
    path: '/dumpfolder',
    queryParams: { episodeId },
    queryOptions: { enabled: !!episodeId },
  });
};

export const useStartCheck = () => {
  const refresh = useRefreshLinks();

  return useApiMutation<{ id: number }, CheckScope>({
    path: '/dumpfolder/check',
    method: 'POST',
    mutationOptions: { onSuccess: refresh },
  });
};

export const useStopCheck = () => {
  return useApiMutation<unknown, void>({
    path: '/dumpfolder/check',
    method: 'DELETE',
  });
};

export const useEditDumpFile = (id: number) => {
  const refresh = useRefreshLinks();

  return useApiMutation<
    unknown,
    { eid?: number; ignored?: boolean; searchHeld?: boolean }
  >({
    path: `/dumpfolder/${id}`,
    method: 'PUT',
    mutationOptions: { onSuccess: refresh },
  });
};

export const useRestoreFiles = () => {
  const refresh = useRefreshLinks();

  return useApiMutation<
    RestoreResult[],
    { items?: { id: number; eid: number }[]; retry?: number[] }
  >({
    path: '/dumpfolder/restore',
    method: 'POST',
    mutationOptions: { onSettled: refresh },
  });
};
