import React from 'react';
import Icon, { IconKind, IconName } from 'Components/Icon';
import TableRowCell from 'Components/Table/Cells/TableRowCell';
import { icons, kinds } from 'Helpers/Props';
import {
  EpisodeFileDeletedHistory,
  GrabbedHistoryData,
  HistoryData,
  HistoryEventType,
} from 'typings/History';
import translate from 'Utilities/String/translate';
import styles from './HistoryEventTypeCell.module.css';

// Sonoko: events of the hand-off to Shoko (M4), with Sonarr's look.
const SONOKO_EVENTS: Record<string, [IconName, IconKind, string]> = {
  downloading: [icons.DOWNLOADING, kinds.DEFAULT, 'HistoryDownloadingTooltip'],
  placed: [icons.PENDING, kinds.INFO, 'HistoryPlacedTooltip'],
  needsTarget: [icons.FOLDER, kinds.WARNING, 'HistoryNeedsTargetTooltip'],
  importBlocked: [icons.FOLDER, kinds.WARNING, 'HistoryImportBlockedTooltip'],
  wrongAudio: [icons.WARNING, kinds.WARNING, 'HistoryWrongAudioTooltip'],
  importOtherEpisodes: [
    icons.DOWNLOADED,
    kinds.WARNING,
    'HistoryImportOtherTooltip',
  ],
  unrecognized: [icons.UNKNOWN, kinds.DANGER, 'HistoryUnrecognizedTooltip'],
  grabFailed: [icons.DOWNLOADING, kinds.DANGER, 'HistoryGrabFailedTooltip'],
  shokoNotified: [icons.REFRESH, kinds.DEFAULT, 'HistoryShokoNotifiedTooltip'],
  replacedFileRemoved: [
    icons.DELETE,
    kinds.DEFAULT,
    'HistoryReplacedRemovedTooltip',
  ],
  duplicateRemoved: [
    icons.DELETE,
    kinds.DEFAULT,
    'HistoryDuplicateRemovedTooltip',
  ],
  wrongAudioRemoved: [
    icons.DELETE,
    kinds.DEFAULT,
    'HistoryWrongAudioRemovedTooltip',
  ],
  fileMoved: [icons.MOVE, kinds.INFO, 'HistoryFileMovedTooltip'],
  sentToDump: [icons.MOVE, kinds.INFO, 'HistorySentToDumpTooltip'],
  fileRelinked: [icons.SHARED, kinds.INFO, 'HistoryFileRelinkedTooltip'],
  relinkUndone: [icons.SHARED, kinds.DEFAULT, 'HistoryRelinkUndoneTooltip'],
  fileRestored: [
    icons.INTERACTIVE_IMPORT,
    kinds.SUCCESS,
    'HistoryFileRestoredTooltip',
  ],
  restoreUndone: [icons.MOVE, kinds.DEFAULT, 'HistoryRestoreUndoneTooltip'],
  artworkChanged: [icons.ARTWORK, kinds.INFO, 'HistoryArtworkChangedTooltip'],
  artworkUndone: [icons.ARTWORK, kinds.DEFAULT, 'HistoryArtworkUndoneTooltip'],
  hardlinkRemoved: [icons.MOVE, kinds.WARNING, 'HistoryHardlinkRemovedTooltip'],
};

function getIconName(eventType: HistoryEventType, data: HistoryData) {
  switch (eventType) {
    case 'grabbed':
      return icons.DOWNLOADING;
    case 'seriesFolderImported':
      return icons.DRIVE;
    case 'downloadFolderImported':
      return icons.DOWNLOADED;
    case 'downloadFailed':
      return icons.DOWNLOADING;
    case 'episodeFileDeleted':
      return (data as EpisodeFileDeletedHistory).reason === 'MissingFromDisk'
        ? icons.FILE_MISSING
        : icons.DELETE;
    case 'episodeFileRenamed':
      return icons.ORGANIZE;
    case 'downloadIgnored':
      return icons.IGNORE;
    default:
      return SONOKO_EVENTS[eventType]?.[0] ?? icons.UNKNOWN;
  }
}

function getIconKind(eventType: HistoryEventType) {
  switch (eventType) {
    case 'downloadFailed':
      return kinds.DANGER;
    default:
      return SONOKO_EVENTS[eventType]?.[1] ?? kinds.DEFAULT;
  }
}

function getTooltip(eventType: HistoryEventType, data: HistoryData) {
  switch (eventType) {
    case 'grabbed':
      return translate('EpisodeGrabbedTooltip', {
        indexer: (data as GrabbedHistoryData).indexer,
        downloadClient: (data as GrabbedHistoryData).downloadClient,
      });
    case 'seriesFolderImported':
      return translate('SeriesFolderImportedTooltip');
    case 'downloadFolderImported':
      return translate('EpisodeImportedTooltip');
    case 'downloadFailed':
      return translate('DownloadFailedEpisodeTooltip');
    case 'episodeFileDeleted':
      return (data as EpisodeFileDeletedHistory).reason === 'MissingFromDisk'
        ? translate('EpisodeFileMissingTooltip')
        : translate('EpisodeFileDeletedTooltip');
    case 'episodeFileRenamed':
      return translate('EpisodeFileRenamedTooltip');
    case 'downloadIgnored':
      return translate('DownloadIgnoredEpisodeTooltip');
    default:
      return translate(SONOKO_EVENTS[eventType]?.[2] ?? 'UnknownEventTooltip');
  }
}

interface HistoryEventTypeCellProps {
  eventType: HistoryEventType;
  data: HistoryData;
}

function HistoryEventTypeCell({ eventType, data }: HistoryEventTypeCellProps) {
  const iconName = getIconName(eventType, data);
  const iconKind = getIconKind(eventType);
  const tooltip = getTooltip(eventType, data);

  return (
    <TableRowCell className={styles.cell} title={tooltip}>
      <Icon name={iconName} kind={iconKind} size={16} />
    </TableRowCell>
  );
}

export default HistoryEventTypeCell;
