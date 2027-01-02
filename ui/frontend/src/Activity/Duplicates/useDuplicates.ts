// Sonoko: episodes held by two or more files (bible, "Missing and duplicates").
import { useQueryClient } from '@tanstack/react-query';
import useApiMutation from 'Helpers/Hooks/useApiMutation';
import useApiQuery from 'Helpers/Hooks/useApiQuery';

export interface DuplicateFile {
  shokoFileId: number;
  locationId?: number;
  path: string;
  size: number;
  releaseGroup?: string;
  quality: string;
  version: number;
  keep?: boolean;
  /** The same file in another place than the one to keep. */
  copy?: boolean;
}

export interface DuplicateEpisode {
  eid: number;
  seriesId?: number;
  aid?: number;
  episodeNumber?: number;
  files: DuplicateFile[];
}

export const useDuplicates = () => {
  return useApiQuery<DuplicateEpisode[]>({ path: '/duplicates' });
};

export const useDeleteLocation = (locationId: number) => {
  const queryClient = useQueryClient();

  return useApiMutation<object, void>({
    path: `/duplicates/location/${locationId}`,
    method: 'DELETE',
    mutationOptions: {
      onSuccess: () => {
        queryClient.invalidateQueries({ queryKey: ['/duplicates'] });
      },
    },
  });
};
