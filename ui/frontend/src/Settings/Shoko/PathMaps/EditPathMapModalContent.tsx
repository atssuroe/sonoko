// Sonoko: adds or edits a path map.
import React, { useCallback, useEffect, useMemo } from 'react';
import Form from 'Components/Form/Form';
import FormInput from 'Components/Form/FormInput';
import FormInputHelpText from 'Components/Form/FormInputHelpText';
import FormLabel from 'Components/Form/FormLabel';
import FormRow from 'Components/Form/FormRow';
import Button from 'Components/Link/Button';
import SpinnerErrorButton from 'Components/Link/SpinnerErrorButton';
import ModalBody from 'Components/Modal/ModalBody';
import ModalContent from 'Components/Modal/ModalContent';
import ModalFooter from 'Components/Modal/ModalFooter';
import ModalHeader from 'Components/Modal/ModalHeader';
import usePrevious from 'Helpers/Hooks/usePrevious';
import { inputTypes, kinds } from 'Helpers/Props';
import { useDownloadClients } from 'Settings/DownloadClients/DownloadClients/useDownloadClients';
import { InputChanged } from 'typings/inputs';
import translate from 'Utilities/String/translate';
import { newPathMap, PathMapService, useManagePathMap } from './usePathMaps';
import styles from './EditPathMapModalContent.module.css';

export interface EditPathMapModalContentProps {
  id?: number;
  service: PathMapService;
  onDeletePress?: () => void;
  onModalClose: () => void;
}

function EditPathMapModalContent({
  id,
  service,
  onDeletePress,
  onModalClose,
}: EditPathMapModalContentProps) {
  const { data: clients } = useDownloadClients();
  const firstClient = clients[0]?.id ?? null;

  const defaults = useMemo(
    () => newPathMap(service, service === 'shoko' ? null : firstClient),
    [service, firstClient]
  );

  const {
    item,
    isSaving,
    saveError,
    validationErrors,
    validationWarnings,
    updateValue,
    saveProvider,
  } = useManagePathMap(id ?? 0, defaults);

  const { downloadClientId, remotePath, localPath } = item;
  const wasSaving = usePrevious(isSaving);

  const clientOptions = useMemo(
    () => clients.map((client) => ({ key: client.id, value: client.name })),
    [clients]
  );

  const handleInputChange = useCallback(
    (change: InputChanged) => {
      // @ts-expect-error - change is not typed for every field
      updateValue(change.name, change.value);
    },
    [updateValue]
  );

  const handleSavePress = useCallback(() => {
    saveProvider();
  }, [saveProvider]);

  useEffect(() => {
    if (wasSaving && !isSaving && !saveError) {
      onModalClose();
    }
  }, [isSaving, wasSaving, saveError, onModalClose]);

  const isShoko = service === 'shoko';

  return (
    <ModalContent onModalClose={onModalClose}>
      <ModalHeader>
        {id ? translate('EditPathMap') : translate('AddPathMap')}
      </ModalHeader>

      <ModalBody className={styles.body}>
        <Form
          validationErrors={validationErrors}
          validationWarnings={validationWarnings}
        >
          {isShoko ? null : (
            <FormRow>
              <FormLabel>{translate('DownloadClient')}</FormLabel>

              <FormInput
                type={inputTypes.SELECT}
                name="downloadClientId"
                {...downloadClientId}
                value={downloadClientId.value ?? 0}
                values={clientOptions}
                onChange={handleInputChange}
              />
            </FormRow>
          )}

          <FormRow>
            <FormLabel>{translate('RemotePath')}</FormLabel>

            <FormInputHelpText
              text={
                isShoko
                  ? translate('PathMapShokoRemoteHelpText')
                  : translate('PathMapClientRemoteHelpText')
              }
            />

            <FormInput
              type={inputTypes.TEXT}
              name="remotePath"
              {...remotePath}
              onChange={handleInputChange}
            />
          </FormRow>

          <FormRow>
            <FormLabel>{translate('LocalPath')}</FormLabel>

            <FormInputHelpText text={translate('PathMapLocalHelpText')} />

            <FormInput
              type={inputTypes.TEXT}
              name="localPath"
              {...localPath}
              onChange={handleInputChange}
            />
          </FormRow>
        </Form>
      </ModalBody>

      <ModalFooter>
        {id ? (
          <Button
            className={styles.deleteButton}
            kind={kinds.DANGER}
            onPress={onDeletePress}
          >
            {translate('Delete')}
          </Button>
        ) : null}

        <Button onPress={onModalClose}>{translate('Cancel')}</Button>

        <SpinnerErrorButton
          isSpinning={isSaving}
          error={saveError}
          onPress={handleSavePress}
        >
          {translate('Save')}
        </SpinnerErrorButton>
      </ModalFooter>
    </ModalContent>
  );
}

export default EditPathMapModalContent;
