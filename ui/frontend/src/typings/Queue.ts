import ModelBase from 'App/ModelBase';
import DownloadProtocol from 'DownloadClient/DownloadProtocol';
import Episode from 'Episode/Episode';
import Language from 'Language/Language';
import { QualityModel } from 'Quality/Quality';
import { CustomFormat } from 'Settings/CustomFormats/CustomFormats/useCustomFormats';

export type QueueTrackedDownloadStatus = 'ok' | 'warning' | 'error';

export type QueueTrackedDownloadState =
  | 'downloading'
  | 'importBlocked'
  // Sonoko: hardlinked torrents whose library links the clean-up removed.
  | 'orphanedLanguage'
  | 'orphanedDuplicate'
  | 'importPending'
  | 'importing'
  | 'imported'
  | 'failedPending'
  | 'failed'
  | 'ignored';

export interface StatusMessage {
  title: string;
  messages: string[];
}

export interface QueueSeason {
  seasonNumber: number;
  episodeCount: number;
  episodesWithFilesCount: number;
}

interface Queue extends ModelBase {
  languages: Language[];
  quality: QualityModel;
  customFormats: CustomFormat[];
  customFormatScore: number;
  size: number;
  title: string;
  sizeLeft: number;
  timeLeft: string;
  estimatedCompletionTime: string;
  added?: string;
  status: string;
  trackedDownloadStatus: QueueTrackedDownloadStatus;
  trackedDownloadState: QueueTrackedDownloadState;
  statusMessages: StatusMessage[];
  errorMessage: string;
  downloadId: string;
  protocol: DownloadProtocol;
  downloadClient: string;
  outputPath: string;
  episodesWithFilesCount: number;
  seriesId?: number;
  episodeIds: number[];
  seasons: QueueSeason[];
  downloadClientHasPostImportCategory: boolean;
  isFullSeason: boolean;
  episodes?: Episode[];
  // Sonoko: the grab's state (or 'unknown' for an item Sonoko did not grab), and the client it is in.
  grabState?: string;
  downloadClientId?: number;
}

export default Queue;
