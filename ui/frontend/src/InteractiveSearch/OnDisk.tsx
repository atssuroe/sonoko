// Sonoko: files for this episode that are already on disk, in the dump folder or the duplicates folder, above what the
// indexers have.
import React, { useCallback, useState } from 'react';
import RestoreModal from 'Activity/DumpFolder/RestoreModal';
import {
  canRestore,
  DumpFile,
  useFilesForEpisode,
} from 'Activity/DumpFolder/useDumpFolder';
import Label from 'Components/Label';
import Button from 'Components/Link/Button';
import { kinds } from 'Helpers/Props';
import formatBytes from 'Utilities/Number/formatBytes';
import translate from 'Utilities/String/translate';
import InteractiveSearchPayload from './InteractiveSearchPayload';
import styles from './OnDisk.module.css';

const NO_FILES: DumpFile[] = [];

function OnDiskRow({
  file,
  onRestore,
}: {
  file: DumpFile;
  onRestore: (files: DumpFile[]) => void;
}) {
  const handlePress = useCallback(() => onRestore([file]), [file, onRestore]);

  return (
    <div className={styles.row}>
      <div className={styles.file}>
        {file.name}
        <div className={styles.detail}>
          {file.folder === 'dump'
            ? translate('DumpFolder')
            : translate('DuplicatesFolder')}{' '}
          · {file.quality}
          {file.version > 1 ? ` v${file.version}` : ''} ·{' '}
          {formatBytes(file.size)}
          {file.audioWarning ? ` · ${file.audioWarning}` : ''}
        </div>
      </div>
      <Button isDisabled={!canRestore(file)} onPress={handlePress}>
        {file.folder === 'dump' ? translate('Import') : translate('Restore')}
      </Button>
    </div>
  );
}

function OnDisk({
  searchPayload,
}: {
  searchPayload: InteractiveSearchPayload;
}) {
  const { data } = useFilesForEpisode(
    'episodeId' in searchPayload ? searchPayload.episodeId : undefined
  );
  const [restoring, setRestoring] = useState<DumpFile[]>(NO_FILES);
  const handleClose = useCallback(() => setRestoring(NO_FILES), []);

  const files = (data?.records ?? NO_FILES).filter(
    (file) => !file.ignored && (canRestore(file) || file.change)
  );

  if (!files.length) {
    return null;
  }

  return (
    <div className={styles.files}>
      <Label kind={kinds.SUCCESS}>{translate('AlreadyOnDisk')}</Label>
      {files.map((file) => (
        <OnDiskRow key={file.id} file={file} onRestore={setRestoring} />
      ))}
      <RestoreModal files={restoring} onModalClose={handleClose} />
    </div>
  );
}

export default OnDisk;
