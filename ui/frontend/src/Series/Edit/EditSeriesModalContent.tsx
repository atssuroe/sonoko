// Sonoko: a franchise's settings. Sonarr's path, quality profile, series type and season type have no use here.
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
import PendingChangesModal from 'Components/Modal/PendingChangesModal';
import useModalCloseGuard from 'Helpers/Hooks/useModalCloseGuard';
import { usePendingChangesStore } from 'Helpers/Hooks/usePendingChangesStore';
import usePrevious from 'Helpers/Hooks/usePrevious';
import useUnsavedChanges from 'Helpers/Hooks/useUnsavedChanges';
import { inputTypes, kinds, sizes } from 'Helpers/Props';
import {
  audioLanguageOptions,
  monitorNewEntriesOptions,
} from 'Series/Franchise/franchise';
import Series from 'Series/Series';
import { useSaveSeries, useSingleSeries } from 'Series/useSeries';
import { InputChanged } from 'typings/inputs';
import selectSettings from 'Utilities/selectSettings';
import translate from 'Utilities/String/translate';
import styles from './EditSeriesModalContent.module.css';

export interface EditSeriesModalContentProps {
  seriesId: number;
  onModalClose: () => void;
  onDeleteSeriesPress: () => void;
  // Sonoko: opens the Layout editor.
  onEditLayoutPress?: () => void;
}

function EditSeriesModalContent({
  seriesId,
  onModalClose,
  onDeleteSeriesPress,
  onEditLayoutPress,
}: EditSeriesModalContentProps) {
  const series = useSingleSeries(seriesId)!;

  const {
    title,
    monitored,
    monitorNewEntries = 'all',
    titleOverride,
    tags,
    audioLanguage,
  } = series;

  const { pendingChanges, setPendingChange, hasPendingChanges } =
    usePendingChangesStore<Series>({}, series);
  const { onClose, pendingChangesModalProps } = useUnsavedChanges({
    hasUnsavedChanges: hasPendingChanges,
    onDiscard: onModalClose,
  });

  useModalCloseGuard(onClose);

  const { saveSeries, isSaving, saveError } = useSaveSeries();
  const wasSaving = usePrevious(isSaving);

  const { settings, ...otherSettings } = useMemo(() => {
    return selectSettings(
      {
        monitored,
        monitorNewEntries,
        titleOverride: titleOverride ?? '',
        tags,
        audioLanguage: audioLanguage ?? 'default',
      },
      pendingChanges,
      saveError
    );
  }, [
    monitored,
    monitorNewEntries,
    titleOverride,
    tags,
    audioLanguage,
    pendingChanges,
    saveError,
  ]);

  const handleInputChange = useCallback(
    ({ name, value }: InputChanged) => {
      // @ts-expect-error name needs to be keyof Series
      setPendingChange(name, value);
    },
    [setPendingChange]
  );

  const handleSavePress = useCallback(() => {
    const changes = { ...pendingChanges };

    // Sonoko: "Library default" is stored as no rule of the franchise's own.
    if (changes.audioLanguage === 'default') {
      changes.audioLanguage = null;
    }

    saveSeries({
      ...series,
      ...changes,
    });
  }, [series, pendingChanges, saveSeries]);

  useEffect(() => {
    if (!isSaving && wasSaving && !saveError) {
      onModalClose();
    }
  }, [isSaving, wasSaving, saveError, onModalClose]);

  return (
    <ModalContent onModalClose={onClose}>
      <ModalHeader>{translate('EditSeriesModalHeader', { title })}</ModalHeader>

      <ModalBody>
        <Form {...otherSettings}>
          <FormRow size={sizes.MEDIUM}>
            <FormLabel>{translate('Monitored')}</FormLabel>

            <FormInputHelpText text={translate('MonitoredFranchiseHelpText')} />
            <FormInput
              type={inputTypes.CHECK}
              name="monitored"
              {...settings.monitored}
              onChange={handleInputChange}
            />
          </FormRow>

          <FormRow size={sizes.MEDIUM}>
            <FormLabel>{translate('MonitorNewEntries')}</FormLabel>

            <FormInputHelpText text={translate('MonitorNewEntriesHelpText')} />
            <FormInput
              type={inputTypes.SELECT}
              name="monitorNewEntries"
              values={monitorNewEntriesOptions()}
              {...settings.monitorNewEntries}
              onChange={handleInputChange}
            />
          </FormRow>

          <FormRow size={sizes.MEDIUM}>
            <FormLabel>{translate('AudioLanguage')}</FormLabel>

            <FormInputHelpText text={translate('AudioLanguageHelpText')} />
            <FormInput
              type={inputTypes.SELECT}
              name="audioLanguage"
              values={audioLanguageOptions()}
              {...settings.audioLanguage}
              onChange={handleInputChange}
            />
          </FormRow>

          <FormRow size={sizes.MEDIUM}>
            <FormLabel>{translate('TitleOverride')}</FormLabel>

            <FormInputHelpText text={translate('TitleOverrideHelpText')} />
            <FormInput
              type={inputTypes.TEXT}
              name="titleOverride"
              {...settings.titleOverride}
              onChange={handleInputChange}
            />
          </FormRow>

          <FormRow size={sizes.MEDIUM}>
            <FormLabel>{translate('Tags')}</FormLabel>

            <FormInput
              type={inputTypes.TAG}
              name="tags"
              {...settings.tags}
              onChange={handleInputChange}
            />
          </FormRow>
        </Form>
      </ModalBody>

      <ModalFooter>
        <Button
          className={styles.deleteButton}
          kind={kinds.DANGER}
          onPress={onDeleteSeriesPress}
        >
          {translate('Delete')}
        </Button>

        {onEditLayoutPress ? (
          <Button onPress={onEditLayoutPress}>{translate('EditLayout')}</Button>
        ) : null}

        <Button onPress={onModalClose}>{translate('Cancel')}</Button>

        <SpinnerErrorButton
          error={saveError}
          isSpinning={isSaving}
          onPress={handleSavePress}
        >
          {translate('Save')}
        </SpinnerErrorButton>
      </ModalFooter>

      <PendingChangesModal {...pendingChangesModalProps} />
    </ModalContent>
  );
}

export default EditSeriesModalContent;
