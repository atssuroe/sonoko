import React, { useCallback } from 'react';
import Button from 'Components/Link/Button';
import ModalBody from 'Components/Modal/ModalBody';
import ModalContent from 'Components/Modal/ModalContent';
import ModalFooter from 'Components/Modal/ModalFooter';
import ModalHeader from 'Components/Modal/ModalHeader';
import { kinds } from 'Helpers/Props';
import { useDeleteSeries, useSingleSeries } from 'Series/useSeries';
import translate from 'Utilities/String/translate';
import styles from './DeleteSeriesModalContent.module.css';

export interface DeleteSeriesModalContentProps {
  seriesId: number;
  onModalClose: () => void;
}

function DeleteSeriesModalContent({
  seriesId,
  onModalClose,
}: DeleteSeriesModalContentProps) {
  const { title } = useSingleSeries(seriesId)!;

  const { deleteSeries } = useDeleteSeries(seriesId, {});

  const handleDeleteSeriesConfirmed = useCallback(() => {
    deleteSeries();

    onModalClose();
  }, [deleteSeries, onModalClose]);

  return (
    <ModalContent onModalClose={onModalClose}>
      <ModalHeader>
        {translate('DeleteSeriesModalHeader', { title })}
      </ModalHeader>

      <ModalBody>
        {/* Sonoko: Shoko owns the files; deleting a franchise only forgets it here. */}
        <div className={styles.message}>
          {translate('DeleteFranchiseHelpText')}
        </div>
      </ModalBody>

      <ModalFooter>
        <Button onPress={onModalClose}>{translate('Close')}</Button>

        <Button kind={kinds.DANGER} onPress={handleDeleteSeriesConfirmed}>
          {translate('Delete')}
        </Button>
      </ModalFooter>
    </ModalContent>
  );
}

export default DeleteSeriesModalContent;
