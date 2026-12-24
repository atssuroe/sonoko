import { useManageSettings, useSettings } from 'Settings/useSettings';

export interface IndexerSettingsModel {
  minimumAge: number;
  retention: number;
  maximumSize: number;
  rssSyncInterval: number;
  // Sonoko: search and decision settings.
  minimumSeeders: number;
  autoGrabConfidence: number;
  batchMinCoverage: number;
  maxQueriesPerSearch: number;
  enableRss: boolean;
  // Sonoko: Anime Tosho, looked up by AniDB IDs.
  animeToshoEnabled: boolean;
  animeToshoUrl: string;
  animeToshoTorrent: boolean;
  animeToshoUsenet: boolean;
  animeToshoPriority: number;
  animeToshoAutomatic: boolean;
  // Sonoko: the audio-language rule's library default and its evidence.
  audioLanguage: string;
  dubTerms: string[];
  dubGroups: string[];
  verifyAudioTracks: boolean;
  learnDubGroups: boolean;
  audioCheckScope: string;
  catchupPause: number;
  researchOnDelete: boolean;
}

const PATH = '/settings/indexer';

export const useIndexerSettings = () => {
  return useSettings<IndexerSettingsModel>(PATH);
};

export const useManageIndexerSettings = () => {
  return useManageSettings<IndexerSettingsModel>(PATH);
};
