// Sonoko: the Layout editor's modal.
import React from 'react';
import Modal from 'Components/Modal/Modal';
import { sizes } from 'Helpers/Props';
import FranchiseLayoutModalContent, {
  FranchiseLayoutModalContentProps,
} from './FranchiseLayoutModalContent';

interface FranchiseLayoutModalProps extends FranchiseLayoutModalContentProps {
  isOpen: boolean;
}

function FranchiseLayoutModal({
  isOpen,
  onModalClose,
  ...otherProps
}: FranchiseLayoutModalProps) {
  return (
    <Modal isOpen={isOpen} size={sizes.LARGE} onModalClose={onModalClose}>
      <FranchiseLayoutModalContent
        {...otherProps}
        onModalClose={onModalClose}
      />
    </Modal>
  );
}

export default FranchiseLayoutModal;
