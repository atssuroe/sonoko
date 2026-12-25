// Sonoko: Import for queue items. Sonarr's manual import has no counterpart here: Shoko identifies files, not
// Sonoko. Import hands a finished download to Shoko now (a torrent waiting to finish seeding stops waiting), tries a
// blocked hand-off again, or tells Shoko about an unrecognized download's files again. The window lists what
// happened to each item, or what it needs instead.
import React, { useEffect } from 'react';
import Alert from 'Components/Alert';
import Icon from 'Components/Icon';
import Button from 'Components/Link/Button';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import Modal from 'Components/Modal/Modal';
import ModalBody from 'Components/Modal/ModalBody';
import ModalContent from 'Components/Modal/ModalContent';
import ModalFooter from 'Components/Modal/ModalFooter';
import ModalHeader from 'Components/Modal/ModalHeader';
import useApiMutation from 'Helpers/Hooks/useApiMutation';
import { icons, kinds } from 'Helpers/Props';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import translate from 'Utilities/String/translate';
import { forceRefreshQueue } from '../queueRefresh';
import styles from './SonokoQueueModal.module.css';

interface ImportResult {
  id: number;
  title: string;
  ok: boolean;
  message: string;
}

interface ImportQueueModalProps {
  /** The queue items to import; the window is open while there are any. */
  ids: number[];
  /** Titles by queue ID, for items the answer names without one. */
  titles: Record<number, string>;
  onModalClose: () => void;
}

function ImportQueueContent({
  ids,
  titles,
  onModalClose,
}: ImportQueueModalProps) {
  const { mutate, data, error, isPending } = useApiMutation<
    ImportResult[],
    { ids: number[] }
  >({
    path: '/queue/import',
    method: 'POST',
    mutationOptions: {
      onSuccess: () => {
        forceRefreshQueue();
      },
    },
  });

  useEffect(() => {
    mutate({ ids });
    // Once, when the window opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return (
    <ModalContent onModalClose={onModalClose}>
      <ModalHeader>{translate('ImportToShoko')}</ModalHeader>

      <ModalBody>
        {isPending ? <LoadingIndicator /> : null}

        {error ? (
          <Alert kind={kinds.DANGER}>{getErrorMessage(error)}</Alert>
        ) : null}

        {data ? (
          <ul className={styles.results}>
            {data.map((result) => (
              <li key={result.id} className={styles.result}>
                <Icon
                  name={result.ok ? icons.CHECK : icons.INFO}
                  kind={result.ok ? kinds.SUCCESS : kinds.WARNING}
                />
                <div>
                  <div className={styles.resultTitle}>
                    {result.title || titles[result.id] || `#${result.id}`}
                  </div>
                  <div className={styles.detail}>{result.message}</div>
                </div>
              </li>
            ))}
          </ul>
        ) : null}
      </ModalBody>

      <ModalFooter>
        <Button onPress={onModalClose}>{translate('Close')}</Button>
      </ModalFooter>
    </ModalContent>
  );
}

function ImportQueueModal(props: ImportQueueModalProps) {
  return (
    <Modal isOpen={props.ids.length > 0} onModalClose={props.onModalClose}>
      {props.ids.length ? <ImportQueueContent {...props} /> : null}
    </Modal>
  );
}

export default ImportQueueModal;
