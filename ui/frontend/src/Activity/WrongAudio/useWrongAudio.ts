// Sonoko: library files without the audio their franchise wants (Activity > Wrong Audio).
import { useQueryClient } from '@tanstack/react-query';
import useApiMutation from 'Helpers/Hooks/useApiMutation';
import useApiQuery from 'Helpers/Hooks/useApiQuery';

export interface WrongAudioFile {
  shokoFileId: number;
  locationId: number;
  path: string;
  size: number;
  seriesId: number;
  seriesTitle: string;
  eids: number[];
  releaseGroup?: string;
  quality: string;
  audioTracks: string[];
  wanted: string;
}

/** What a move did: moved into the folder, or (a hardlink of a seeding torrent) only unlinked from the library. */
export interface MoveOutcome {
  moved: boolean;
  path?: string;
  unlinked?: boolean;
  orphaned?: boolean;
}

export const useWrongAudio = () => {
  return useApiQuery<WrongAudioFile[]>({ path: '/wrongaudio' });
};

function useRefresh() {
  const queryClient = useQueryClient();

  return () => {
    queryClient.invalidateQueries({ queryKey: ['/wrongaudio'] });
    queryClient.invalidateQueries({ queryKey: ['/duplicates'] });
    queryClient.invalidateQueries({ queryKey: ['/health'] });
  };
}

export const useKeepFile = (shokoFileId: number) => {
  const refresh = useRefresh();

  return useApiMutation<object, { kept: boolean }>({
    path: `/wrongaudio/${shokoFileId}`,
    method: 'PUT',
    mutationOptions: { onSuccess: refresh },
  });
};

export const useDeleteWrongAudio = (locationId: number) => {
  const refresh = useRefresh();

  return useApiMutation<object, void>({
    path: `/wrongaudio/location/${locationId}`,
    method: 'DELETE',
    mutationOptions: { onSuccess: refresh },
  });
};

/** Moves a file out of the library: `kind` is `wrongaudio` or `duplicates`. */
export const useMoveLocation = (
  kind: 'wrongaudio' | 'duplicates',
  locationId: number
) => {
  const refresh = useRefresh();

  return useApiMutation<MoveOutcome, void>({
    path: `/${kind}/location/${locationId}/move`,
    method: 'POST',
    mutationOptions: { onSuccess: refresh },
  });
};
