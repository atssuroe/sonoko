// Sonoko: Import for queue items. Sonarr's manual import has no counterpart here: Shoko identifies files, not
// Sonoko. Import hands a finished download to Shoko now (a torrent waiting to finish seeding stops waiting), tries a
// blocked hand-off again, or tells Shoko about an unrecognized download's files again. The window lists what
// happened to each item, or what it needs instead, and offers to take off the queue those Import cannot move on
// (their files stay where they are; the download client keeps the download).
import React, { useCallback, useEffect, useState } from 'react';
import Alert from 'Components/Alert';
import Icon from 'Components/Icon';
import Button from 'Components/Link/Button';
import SpinnerButton from 'Components/Link/SpinnerButton';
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
  /** It can be taken off the queue from here. */
  removable: boolean;
}

interface ImportQueueModalProps {
  /** The queue items to import; the window is open while there are any. */
  ids: number[];
  /** Titles by queue ID, for items the answer names without one. */
  titles: Record<number, string>;
  onModalClose: () => void;
}

interface ImportResultRowProps {
  result: ImportResult;
  title: string;
  isRemoved: boolean;
  isRemoving: boolean;
  onRemove: (variables: { ids: number[] }) => void;
}

function ImportResultRow({
  result,
  title,
  isRemoved,
  isRemoving,
  onRemove,
}: ImportResultRowProps) {
  const handleRemove = useCallback(() => {
    onRemove({ ids: [result.id] });
  }, [onRemove, result.id]);

  let iconName = icons.INFO;
  let iconKind: 'success' | 'warning' | 'default' = 'warning';

  if (result.ok) {
    iconName = icons.CHECK;
    iconKind = 'success';
  } else if (isRemoved) {
    iconName = icons.REMOVE;
    iconKind = 'default';
  }

  return (
    <li className={styles.result}>
      <Icon name={iconName} kind={iconKind} />
      <div className={styles.resultBody}>
        <div className={styles.resultTitle}>{title}</div>
        <div className={styles.detail}>
          {isRemoved ? translate('RemovedFromQueue') : result.message}
        </div>
      </div>
      {result.removable && !isRemoved ? (
        <div className={styles.resultAction}>
          <SpinnerButton
            kind={kinds.DANGER}
            size="small"
            isSpinning={isRemoving}
            onPress={handleRemove}
          >
            {translate('RemoveFromQueue')}
          </SpinnerButton>
        </div>
      ) : null}
    </li>
  );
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

  const [removed, setRemoved] = useState<Set<number>>(() => new Set());
  const remove = useApiMutation<unknown, { ids: number[] }>({
    path: '/queue/bulk',
    method: 'DELETE',
    queryParams: { removeFromClient: false, blocklist: false },
    mutationOptions: {
      onSuccess: (_data, { ids: done }) => {
        setRemoved((current) => new Set([...current, ...done]));
        forceRefreshQueue();
      },
    },
  });
  const removable = (data ?? []).filter(
    (result) => result.removable && !removed.has(result.id)
  );

  const handleRemove = useCallback(
    (variables: { ids: number[] }) => {
      remove.mutate(variables);
    },
    [remove]
  );

  const handleRemoveAll = useCallback(() => {
    remove.mutate({ ids: removable.map((result) => result.id) });
  }, [remove, removable]);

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

        {remove.error ? (
          <Alert kind={kinds.DANGER}>{getErrorMessage(remove.error)}</Alert>
        ) : null}

        {data ? (
          <ul className={styles.results}>
            {data.map((result) => (
              <ImportResultRow
                key={result.id}
                result={result}
                title={result.title || titles[result.id] || `#${result.id}`}
                isRemoved={removed.has(result.id)}
                isRemoving={remove.isPending}
                onRemove={handleRemove}
              />
            ))}
          </ul>
        ) : null}
      </ModalBody>

      <ModalFooter>
        {removable.length > 1 ? (
          <SpinnerButton
            className={styles.removeAll}
            kind={kinds.DANGER}
            isSpinning={remove.isPending}
            onPress={handleRemoveAll}
          >
            {translate('RemoveAllFromQueue', { count: removable.length })}
          </SpinnerButton>
        ) : null}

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
