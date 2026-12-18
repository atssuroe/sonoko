import ModelBase from 'App/ModelBase';
import ReleaseType from 'InteractiveImport/ReleaseType';
import Language from 'Language/Language';
import Quality from 'Quality/Quality';

export type SeriesType = 'anime' | 'daily' | 'standard';
export type SeriesMonitor =
  | 'all'
  | 'future'
  | 'missing'
  | 'existing'
  | 'recent'
  | 'pilot'
  | 'firstSeason'
  | 'lastSeason'
  | 'monitorSpecials'
  | 'unmonitorSpecials'
  | 'none';

export type SeriesStatus = 'continuing' | 'ended' | 'upcoming' | 'deleted';

export type MonitorNewItems = 'all' | 'none';

export type CoverType = 'poster' | 'banner' | 'fanart' | 'season';

export interface Image {
  coverType: CoverType;
  url: string;
  remoteUrl: string;
}

export interface Statistics {
  seasonCount: number;
  episodeCount: number;
  episodeFileCount: number;
  percentOfEpisodes: number;
  previousAiring?: Date;
  releaseGroups: string[];
  releaseTypes: ReleaseType[];
  episodeFileQualities: Quality[];
  sizeOnDisk: number;
  totalEpisodeCount: number;
  monitoredEpisodeCount: number;
}

export interface Season {
  monitored: boolean;
  seasonNumber: number;
  statistics: Statistics;
  title?: string;
  // Sonoko: a season is one AniDB entry of the franchise.
  aid?: number;
  kind?: string;
  relationBadge?: string | null;
  mainLineSeason?: number | null;
  hidden?: boolean;
  mergedIntoAid?: number | null;
  airRange?: AirRange | null;
  anidbEpisodeCount?: number | null;
  shokoSeriesId?: number | null;
  images?: Image[];
}

export interface AirRange {
  start?: string | null;
  end?: string | null;
  approx: boolean;
}

/** A relation from an entry to an anime outside the franchise. */
export interface FranchiseLink {
  aid: number;
  relatedAid: number;
  type: string;
  relatedTitle?: string | null;
  relatedSeriesId?: number | null;
}

export type MonitorNewEntries = 'all' | 'main_only' | 'none';

export interface Ratings {
  votes: number;
  value: number;
}

export interface AlternateTitle {
  seasonNumber: number;
  sceneSeasonNumber?: number;
  title: string;
  sceneOrigin: 'unknown' | 'unknown:tvdb' | 'mixed' | 'tvdb';
  comment?: string;
}

export interface SeriesAddOptions {
  monitor: SeriesMonitor;
  searchForMissingEpisodes: boolean;
  searchForCutoffUnmetEpisodes: boolean;
}

export interface Translation {
  language: Language;
  title: string;
  overview: string;
}

export interface SeasonType {
  name: string;
  type: string;
  seasonNumbers: number[];
  episodeCount: number;
}

interface Series extends ModelBase {
  added: string;
  alternateTitles: AlternateTitle[];
  certification: string;
  cleanTitle: string;
  ended: boolean;
  firstAired?: string;
  lastAired?: string;
  genres: string[];
  images: Image[];
  imdbId?: string;
  monitored: boolean;
  monitorNewItems: MonitorNewItems;
  network: string;
  originalCountry: string;
  originalLanguage: Language;
  language: Language;
  overview: string;
  path: string;
  pendingPath?: string;
  previousAiring?: string;
  nextAiring?: string;
  qualityProfileId: number;
  ratings: Ratings;
  rootFolderPath: string;
  runtime: number;
  seasonFolder: boolean;
  seasons: Season[];
  seriesType: SeriesType;
  sortTitle: string;
  statistics?: Statistics;
  status: SeriesStatus;
  tags: number[];
  title: string;
  originalTitle?: string;
  titleSlug: string;
  tvdbId: number;
  tvMazeId: number;
  tvRageId: number;
  tmdbId: number;
  useSceneNumbering: boolean;
  seasonType?: string;
  seasonTypes?: SeasonType[];
  translations: Translation[];
  year: number;
  addOptions: SeriesAddOptions;
  // Sonoko: a series is a franchise.
  monitorNewEntries?: MonitorNewEntries;
  // Sonoko: english | japanese | any; null follows the library's default.
  audioLanguage?: string | null;
  anchorAid?: number;
  titleOverride?: string | null;
  sortDirection?: 'asc' | 'desc' | null;
  needsReview?: boolean;
  shokoUrl?: string | null;
  links?: FranchiseLink[];
  // Sonoko: related anime the franchise takes in once Shoko has them (on /series/{id} only).
  waitingFor?: WaitingAnime[];
}

export interface WaitingAnime {
  aid: number;
  fromAid: number;
  relation: string;
  requestedAt?: string | null;
}

export default Series;
