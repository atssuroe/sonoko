// Sonoko: Add New searches Shoko's AniDB titles, previews the franchise layout, then adds the franchise.
import { useQueryClient } from '@tanstack/react-query';
import useApiMutation, {
  addOrUpdateQueryClientItem,
} from 'Helpers/Hooks/useApiMutation';
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import Series, { AirRange, Image, MonitorNewEntries } from 'Series/Series';

/** One AniDB anime from the lookup. */
export interface LookupResult {
  aid: number;
  title: string;
  kind?: string | null;
  year?: number | null;
  startDate?: string | null;
  episodeCount?: number | null;
  /** Sonoko's mirror holds it, so the layout can be previewed. */
  cached: boolean;
  /** It is in Shoko's collection. */
  collected: boolean;
  /** The franchise already holding it. */
  seriesId?: number | null;
  seriesTitleSlug?: string | null;
  overview?: string | null;
  images: Image[];
}

export interface PreviewEntry {
  aid: number;
  seasonNumber: number;
  title?: string | null;
  kind?: string | null;
  relationBadge?: string | null;
  mainLineSeason?: number | null;
  hidden: boolean;
  airRange?: AirRange | null;
}

/** The franchise an anime would land in, before it is added. */
export interface FranchisePreview {
  aid: number;
  title: string;
  seasons: PreviewEntry[];
  links: { aid: number; relatedAid: number; type: string }[];
  /** Related anime Sonoko does not have yet; adding asks Shoko for them. */
  missing: number[];
  needsReview: boolean;
  /** The franchise it already belongs to. */
  seriesId?: number | null;
}

export interface AddFranchisePayload {
  aid: number;
  monitored: boolean;
  monitorNewEntries: MonitorNewEntries;
  tags: number[];
}

/** What adding answers when Shoko first has to fetch the anime. */
export interface AddFranchiseQueued {
  message: string;
  aid: number;
  requested: boolean;
}

const DEFAULT_RESULTS: LookupResult[] = [];

export const useLookupSeries = (query: string, isEnabled = true) => {
  const result = useApiQuery<LookupResult[]>({
    path: '/series/lookup',
    queryParams: {
      term: query,
    },
    queryOptions: {
      enabled: isEnabled && !!query,
      // Disable refetch on window focus to prevent refetching when the user switch tabs
      refetchOnWindowFocus: false,
    },
  });

  return {
    ...result,
    data: result.data ?? DEFAULT_RESULTS,
  };
};

export const useFranchisePreview = (aid: number, isEnabled = true) => {
  return useApiQuery<FranchisePreview>({
    path: '/series/preview',
    queryParams: { aid },
    queryOptions: {
      enabled: isEnabled,
      refetchOnWindowFocus: false,
      retry: false,
    },
  });
};

export const useAddSeries = () => {
  const queryClient = useQueryClient();

  const { isPending, error, mutate, data } = useApiMutation<
    Series | AddFranchiseQueued,
    AddFranchisePayload
  >({
    path: '/series',
    method: 'POST',
    mutationOptions: {
      onSuccess: (added) => {
        // Sonoko: an added anime leaves Add New's seasonal list.
        queryClient.invalidateQueries({ queryKey: ['/season'] });

        if ('id' in added) {
          queryClient.setQueryData<Series[]>(['/series'], (oldSeries = []) =>
            addOrUpdateQueryClientItem(oldSeries, added, 'id')
          );
        }
      },
    },
  });

  return {
    isAdding: isPending,
    addError: error,
    addSeries: mutate,
    added: data,
  };
};
