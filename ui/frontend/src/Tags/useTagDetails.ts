import ModelBase from 'App/ModelBase';
import useApiQuery from 'Helpers/Hooks/useApiQuery';

const DEFAULT_TAG_DETAILS: TagDetail[] = [];

export interface TagDetail extends ModelBase {
  label: string;
  autoTagIds: number[];
  delayProfileIds: number[];
  downloadClientIds: [];
  importListIds: number[];
  indexerIds: number[];
  notificationIds: number[];
  restrictionIds: number[];
  excludedReleaseProfileIds: number[];
  seriesIds: number[];
}

const useTagDetails = () => {
  const { queryKey, ...result } = useApiQuery<TagDetail[]>({
    path: '/tag/detail',
  });

  return {
    ...result,
    data: result.data ?? DEFAULT_TAG_DETAILS,
  };
};

export default useTagDetails;

// Sonoko: every list defaults to empty, so a field the server leaves out can't break the Tags page.
const EMPTY_TAG_DETAIL = {
  delayProfileIds: [],
  importListIds: [],
  notificationIds: [],
  restrictionIds: [],
  excludedReleaseProfileIds: [],
  indexerIds: [],
  downloadClientIds: [],
  autoTagIds: [],
  seriesIds: [],
};

export const useTagDetail = (id: number) => {
  const { data: tagDetails } = useTagDetails();

  return {
    ...EMPTY_TAG_DETAIL,
    ...tagDetails.find((tagDetail) => tagDetail.id === id),
  };
};
