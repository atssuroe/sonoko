// Sonoko: the path map dialog.
import React from 'react';
import Modal from 'Components/Modal/Modal';
import { sizes } from 'Helpers/Props';
import EditPathMapModalContent, {
  EditPathMapModalContentProps,
} from './EditPathMapModalContent';

interface EditPathMapModalProps extends EditPathMapModalContentProps {
  isOpen: boolean;
}

function EditPathMapModal({
  isOpen,
  onModalClose,
  ...otherProps
}: EditPathMapModalProps) {
  return (
    <Modal size={sizes.MEDIUM} isOpen={isOpen} onModalClose={onModalClose}>
      <EditPathMapModalContent {...otherProps} onModalClose={onModalClose} />
    </Modal>
  );
}

export default EditPathMapModal;
