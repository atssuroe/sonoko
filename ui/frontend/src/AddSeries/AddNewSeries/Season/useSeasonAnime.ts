// Sonoko: a season's anime from AnimeSchedule.net, less what the library has (GET /season).
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import { LookupResult } from '../useAddSeries';

export type SeasonName = 'winter' | 'spring' | 'summer' | 'fall';
export type SeasonAudio = 'sub' | 'dub';

export interface SeasonAnime extends LookupResult {
  route: string;
  scheduleUrl: string;
  englishTitle?: string | null;
  /** When the first episode is out in the chosen audio. */
  premiere?: string | null;
  status?: string | null;
  genres: string[];
}

export interface SeasonAnswer {
  year: number;
  season: SeasonName;
  audio: SeasonAudio;
  anime: SeasonAnime[];
  inLibrary: number;
  unlinked: number;
}

export interface SeasonChoice {
  year: number;
  season: SeasonName;
}

const SEASONS: SeasonName[] = ['winter', 'spring', 'summer', 'fall'];

/** The season a date falls in: winter is January to March, and so on. */
export function seasonOf(date: Date): SeasonChoice {
  return {
    year: date.getFullYear(),
    season: SEASONS[Math.floor(date.getMonth() / 3)],
  };
}

function shift({ year, season }: SeasonChoice, by: number): SeasonChoice {
  const index = year * 4 + SEASONS.indexOf(season) + by;

  return { year: Math.floor(index / 4), season: SEASONS[index % 4] };
}

/** The seasons offered: the next one, this one, and the two years before. */
export function seasonChoices(now: Date): SeasonChoice[] {
  const current = seasonOf(now);
  const choices: SeasonChoice[] = [];

  for (let by = 1; by >= -8; by--) {
    choices.push(shift(current, by));
  }

  return choices;
}

export function seasonKey({ year, season }: SeasonChoice) {
  return `${season}-${year}`;
}

export function parseSeasonKey(key: string): SeasonChoice | null {
  const [season, year] = key.split('-');

  if (!SEASONS.includes(season as SeasonName) || !Number(year)) {
    return null;
  }

  return { season: season as SeasonName, year: Number(year) };
}

export const SEASON_QUERY_PATH = '/season';

const useSeasonAnime = (choice: SeasonChoice, audio: SeasonAudio) => {
  return useApiQuery<SeasonAnswer>({
    path: SEASON_QUERY_PATH,
    queryParams: { year: choice.year, season: choice.season, audio },
    queryOptions: {
      refetchOnWindowFocus: false,
      retry: false,
      staleTime: 5 * 60 * 1000,
    },
  });
};

export default useSeasonAnime;
