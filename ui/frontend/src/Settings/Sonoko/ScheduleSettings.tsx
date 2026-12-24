// Sonoko: Settings > General > AnimeSchedule.net: the application token for Add New's seasonal anime and the calendar,
// and where subbed episodes' release times come from.
import React, { useCallback } from 'react';
import Alert from 'Components/Alert';
import FieldSet from 'Components/FieldSet';
import FormInput from 'Components/Form/FormInput';
import FormInputHelpText from 'Components/Form/FormInputHelpText';
import FormLabel from 'Components/Form/FormLabel';
import FormRow from 'Components/Form/FormRow';
import Link from 'Components/Link/Link';
import SpinnerButton from 'Components/Link/SpinnerButton';
import { inputTypes, kinds } from 'Helpers/Props';
import { useManageSettings } from 'Settings/useSettings';
import { InputChanged } from 'typings/inputs';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import translate from 'Utilities/String/translate';
import styles from './GeneralSettings.module.css';

interface ScheduleSettingsModel {
  animeScheduleToken: string;
  subSchedule: string;
}

const subScheduleOptions = [
  {
    key: 'shoko',
    get value() {
      return translate('SubScheduleShoko');
    },
  },
  {
    key: 'animeschedule',
    get value() {
      return translate('SubScheduleAnimeSchedule');
    },
  },
];

function ScheduleSettings() {
  const { settings, updateSetting, saveSettings, isSaving, saveError } =
    useManageSettings<ScheduleSettingsModel>('/settings/schedule');

  const handleInputChange = useCallback(
    ({ name, value }: InputChanged) => {
      updateSetting(name as keyof ScheduleSettingsModel, value as string);
    },
    [updateSetting]
  );

  const hasChanges =
    !!settings.animeScheduleToken?.pending || !!settings.subSchedule?.pending;

  return (
    <FieldSet legend={translate('AnimeScheduleSettings')}>
      <Alert kind={kinds.INFO}>
        {translate('AnimeScheduleSettingsInfo')}{' '}
        <Link to="https://animeschedule.net/api/v3/documentation">
          {translate('AnimeScheduleApiTab')}
        </Link>
      </Alert>

      <FormRow>
        <FormLabel>{translate('AnimeScheduleToken')}</FormLabel>
        <FormInputHelpText text={translate('AnimeScheduleTokenHelpText')} />
        <FormInput
          type={inputTypes.PASSWORD}
          name="animeScheduleToken"
          onChange={handleInputChange}
          {...settings.animeScheduleToken}
        />
      </FormRow>

      <FormRow>
        <FormLabel>{translate('SubSchedule')}</FormLabel>
        <FormInputHelpText text={translate('SubScheduleHelpText')} />
        <FormInput
          type={inputTypes.SELECT}
          name="subSchedule"
          values={subScheduleOptions}
          onChange={handleInputChange}
          {...settings.subSchedule}
        />
      </FormRow>

      {saveError ? (
        <Alert className={styles.result} kind={kinds.DANGER}>
          {getErrorMessage(saveError)}
        </Alert>
      ) : null}

      <SpinnerButton
        kind={kinds.PRIMARY}
        isSpinning={isSaving}
        isDisabled={!hasChanges}
        onPress={saveSettings}
      >
        {translate('Save')}
      </SpinnerButton>
    </FieldSet>
  );
}

export default ScheduleSettings;
