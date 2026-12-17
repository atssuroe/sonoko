// Sonoko: choose which files of a multi-file torrent are downloaded. Sonoko picks the grab's episodes' video files
// when the torrent's file list arrives; this changes the choice.
import { useQueryClient } from '@tanstack/react-query';
import React, { useCallback, useEffect, useState } from 'react';
import Alert from 'Components/Alert';
import CheckInput from 'Components/Form/CheckInput';
import Button from 'Components/Link/Button';
import SpinnerButton from 'Components/Link/SpinnerButton';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import Modal from 'Components/Modal/Modal';
import ModalBody from 'Components/Modal/ModalBody';
import ModalContent from 'Components/Modal/ModalContent';
import ModalFooter from 'Components/Modal/ModalFooter';
import ModalHeader from 'Components/Modal/ModalHeader';
import useApiMutation from 'Helpers/Hooks/useApiMutation';
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import { kinds } from 'Helpers/Props';
import { CheckInputChanged } from 'typings/inputs';
import formatBytes from 'Utilities/Number/formatBytes';
import translate from 'Utilities/String/translate';
import styles from './SonokoQueueModal.module.css';

interface TorrentFile {
  index: number;
  name: string;
  size: number;
  progress: number;
  wanted: boolean;
}

interface TorrentFilesModalProps {
  isOpen: boolean;
  grabId: number;
  title: string;
  onModalClose: () => void;
}

function TorrentFilesContent({
  grabId,
  title,
  onModalClose,
}: Omit<TorrentFilesModalProps, 'isOpen'>) {
  const queryClient = useQueryClient();
  const path = `/queue/${grabId}/files`;
  const { data, isFetching, error } = useApiQuery<TorrentFile[]>({ path });
  const [wanted, setWanted] = useState<Set<number>>(new Set());

  useEffect(() => {
    if (data) {
      setWanted(
        new Set(data.filter((file) => file.wanted).map((file) => file.index))
      );
    }
  }, [data]);

  const {
    mutate,
    isPending,
    error: saveError,
  } = useApiMutation<TorrentFile[], { wanted: number[] }>({
    path,
    method: 'PUT',
    mutationOptions: {
      onSuccess: () => {
        queryClient.invalidateQueries({ queryKey: [path] });
        onModalClose();
      },
    },
  });

  const handleCheck = useCallback(({ name, value }: CheckInputChanged) => {
    const index = Number(name);
    setWanted((current) => {
      const next = new Set(current);

      if (value) {
        next.add(index);
      } else {
        next.delete(index);
      }

      return next;
    });
  }, []);

  const handleSave = useCallback(() => {
    mutate({ wanted: Array.from(wanted) });
  }, [mutate, wanted]);

  return (
    <ModalContent onModalClose={onModalClose}>
      <ModalHeader>{translate('ChooseFilesFor', { title })}</ModalHeader>

      <ModalBody>
        {isFetching && !data ? <LoadingIndicator /> : null}

        {error ? (
          <Alert kind={kinds.DANGER}>
            {error.statusBody?.message ?? translate('TorrentFilesLoadError')}
          </Alert>
        ) : null}

        {saveError ? (
          <Alert kind={kinds.DANGER}>
            {saveError.statusBody?.message ??
              translate('TorrentFilesSaveError')}
          </Alert>
        ) : null}

        {data?.length === 0 ? (
          <Alert kind={kinds.INFO}>
            {translate('TorrentFilesNotYetKnown')}
          </Alert>
        ) : null}

        {data?.map((file) => (
          <label key={file.index} className={styles.row}>
            <CheckInput
              containerClassName={styles.check}
              name={String(file.index)}
              value={wanted.has(file.index)}
              onChange={handleCheck}
            />
            <span className={styles.name}>{file.name}</span>
            <span className={styles.detail}>
              {formatBytes(file.size)} · {Math.round(file.progress * 100)}%
            </span>
          </label>
        ))}
      </ModalBody>

      <ModalFooter>
        <Button onPress={onModalClose}>{translate('Cancel')}</Button>
        <SpinnerButton
          kind={kinds.PRIMARY}
          isSpinning={isPending}
          isDisabled={!data?.length || wanted.size === 0}
          onPress={handleSave}
        >
          {translate('Save')}
        </SpinnerButton>
      </ModalFooter>
    </ModalContent>
  );
}

function TorrentFilesModal({ isOpen, ...props }: TorrentFilesModalProps) {
  return (
    <Modal isOpen={isOpen} onModalClose={props.onModalClose}>
      {isOpen ? <TorrentFilesContent {...props} /> : null}
    </Modal>
  );
}

export default TorrentFilesModal;
