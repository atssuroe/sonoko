import ModelBase from 'App/ModelBase';
import Series from 'Series/Series';

interface Episode extends ModelBase {
  seriesId: number;
  tvdbId: number;
  episodeFileId: number;
  seasonNumber: number;
  episodeNumber: number;
  airDate: string;
  airDateUtc?: string;
  lastSearchTime?: string;
  runtime: number;
  absoluteEpisodeNumber?: number;
  sceneSeasonNumber?: number;
  sceneEpisodeNumber?: number;
  sceneAbsoluteEpisodeNumber?: number;
  overview: string;
  title: string;
  episodeFile?: object;
  hasFile: boolean;
  monitored: boolean;
  grabbed?: boolean;
  unverifiedSceneNumbering: boolean;
  series?: Series;
  finaleType?: string;
  // Sonoko: AniDB's episode and Shoko's view of its files.
  aid?: number;
  // Sonoko: the entry's title, shown where Sonarr shows a season number.
  seasonTitle?: string;
  eid?: number;
  episodeType?: string;
  status?: string;
  fileCount?: number;
  shokoEpisodeId?: number | null;
}

export default Episode;
