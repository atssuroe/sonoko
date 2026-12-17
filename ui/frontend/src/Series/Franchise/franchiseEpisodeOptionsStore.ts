// Sonoko: the columns of a franchise entry's episode table. Sonarr's file columns have no source here yet.
import Column from 'Components/Table/Column';
import { createOptionsStore } from 'Helpers/Hooks/useOptionsStore';
import { SortDirection } from 'Helpers/Props/sortDirections';
import translate from 'Utilities/String/translate';

interface FranchiseEpisodeOptions {
  sortKey: string;
  sortDirection: SortDirection;
  columns: Column[];
}

const { useOptions, setOptions, setSort } =
  createOptionsStore<FranchiseEpisodeOptions>(
    'franchise_episode_options',
    () => {
      return {
        sortKey: 'episodeNumber',
        sortDirection: 'descending',
        columns: [
          {
            name: 'monitored',
            label: '',
            columnLabel: () => translate('Monitored'),
            isVisible: true,
            isModifiable: 'disabled',
          },
          {
            name: 'episodeNumber',
            label: '#',
            columnLabel: () => translate('AniDbEpisodeNumber'),
            isVisible: true,
            isSortable: true,
            isModifiable: 'disabled',
          },
          {
            name: 'absoluteEpisodeNumber',
            label: () => translate('Absolute'),
            columnLabel: () => translate('AbsoluteEpisodeNumber'),
            isVisible: false,
            isSortable: true,
          },
          {
            name: 'title',
            label: () => translate('Title'),
            isVisible: true,
            isSortable: true,
          },
          {
            name: 'airDate',
            label: () => translate('AirDate'),
            isVisible: true,
            isSortable: true,
          },
          {
            name: 'status',
            label: () => translate('Status'),
            isVisible: true,
            isModifiable: 'disabled',
          },
          // M3: automatic and interactive search for the episode.
          {
            name: 'actions',
            label: '',
            columnLabel: () => translate('Actions'),
            isVisible: true,
            isModifiable: 'disabled',
          },
        ],
      };
    }
  );

export const useFranchiseEpisodeOptions = useOptions;
export const setFranchiseEpisodeOptions = setOptions;
export const setFranchiseEpisodeSort = setSort;
