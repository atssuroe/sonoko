// Sonoko: "Search All Missing", a catch-up run through every monitored missing episode.
import { useQueryClient } from '@tanstack/react-query';
import { useCallback } from 'react';
import useApiMutation from 'Helpers/Hooks/useApiMutation';
import useApiQuery from 'Helpers/Hooks/useApiQuery';

export interface CatchupStatus {
  available: boolean;
  reason: string | null;
  running: boolean;
  remaining: number;
}

const PATH = '/catchup';

export default function useCatchup() {
  const queryClient = useQueryClient();
  const { data } = useApiQuery<CatchupStatus>({
    path: PATH,
    queryOptions: {
      refetchInterval: (query) =>
        query.state.data?.running ? 5 * 1000 : 30 * 1000,
    },
  });

  const refresh = useCallback(() => {
    queryClient.invalidateQueries({ queryKey: [PATH] });
  }, [queryClient]);

  const { mutate: start, isPending: isStarting } = useApiMutation<
    unknown,
    { name: string }
  >({
    method: 'POST',
    path: '/command',
    mutationOptions: { onSettled: refresh },
  });

  const { mutate: stop, isPending: isStopping } = useApiMutation<
    CatchupStatus,
    void
  >({
    method: 'DELETE',
    path: PATH,
    mutationOptions: { onSettled: refresh },
  });

  return {
    status: data,
    start: useCallback(() => start({ name: 'MissingCatchup' }), [start]),
    stop: useCallback(() => stop(), [stop]),
    isBusy: isStarting || isStopping,
  };
}
