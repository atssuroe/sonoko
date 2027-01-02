// Sonoko: what Restore or Import is about to do, file by file, then what came of each.
import React, { useCallback } from 'react';
import { episodeText } from 'Activity/Links/links';
import { errorText } from 'Activity/WrongAudio/WrongAudio';
import Alert from 'Components/Alert';
import Button from 'Components/Link/Button';
import SpinnerButton from 'Components/Link/SpinnerButton';
import Modal from 'Components/Modal/Modal';
import ModalBody from 'Components/Modal/ModalBody';
import ModalContent from 'Components/Modal/ModalContent';
import ModalFooter from 'Components/Modal/ModalFooter';
import ModalHeader from 'Components/Modal/ModalHeader';
import { kinds } from 'Helpers/Props';
import translate from 'Utilities/String/translate';
import { DumpFile, useRestoreFiles } from './useDumpFolder';
import styles from './DumpFolder.module.css';

interface RestoreModalProps {
  /** The files to bring back; the window is open while there are any. */
  files: DumpFile[];
  onModalClose: () => void;
}

function RestoreContent({ files, onModalClose }: RestoreModalProps) {
  const { mutate, data, error, isPending } = useRestoreFiles();
  const isImport = files.every((file) => file.folder === 'dump');

  const handleConfirm = useCallback(() => {
    mutate({
      items: files.flatMap((file) =>
        file.episode ? [{ id: file.id, eid: file.episode.eid }] : []
      ),
    });
  }, [files, mutate]);

  return (
    <ModalContent onModalClose={onModalClose}>
      <ModalHeader>
        {isImport ? translate('Import') : translate('Restore')}
      </ModalHeader>

      <ModalBody>
        <p>{translate('RestoreMessage')}</p>

        {error ? <Alert kind={kinds.DANGER}>{errorText(error)}</Alert> : null}

        <ul className={styles.list}>
          {files.map((file) => {
            const result = data?.find(({ id }) => id === file.id);

            return (
              <li key={file.id} className={styles.listItem}>
                <div className={styles.name}>{file.name}</div>
                <div className={styles.hint}>
                  {file.seriesTitle} · {episodeText(file.episode)}
                </div>
                {file.result === 'downloading' ? (
                  <Alert kind={kinds.WARNING}>
                    {translate('RestoreWhileDownloading')}
                  </Alert>
                ) : null}
                {file.audioWarning ? (
                  <Alert kind={kinds.WARNING}>{file.audioWarning}</Alert>
                ) : null}
                {result ? (
                  <Alert kind={result.ok ? kinds.SUCCESS : kinds.DANGER}>
                    {result.message}
                  </Alert>
                ) : null}
              </li>
            );
          })}
        </ul>
      </ModalBody>

      <ModalFooter>
        <Button onPress={onModalClose}>
          {data ? translate('Close') : translate('Cancel')}
        </Button>
        {data ? null : (
          <SpinnerButton
            kind={kinds.PRIMARY}
            isSpinning={isPending}
            onPress={handleConfirm}
          >
            {isImport ? translate('Import') : translate('Restore')}
          </SpinnerButton>
        )}
      </ModalFooter>
    </ModalContent>
  );
}

function RestoreModal(props: RestoreModalProps) {
  return (
    <Modal isOpen={props.files.length > 0} onModalClose={props.onModalClose}>
      {props.files.length ? <RestoreContent {...props} /> : null}
    </Modal>
  );
}

export default RestoreModal;
