// Sonoko: Settings > Connect > Jellyfin. A URL and an API key made in Jellyfin (Dashboard > API Keys), so System >
// Status can show Jellyfin's state and the Shokofin plugin's: its live link to Shoko, its settings, and whether a
// library scan is holding back new files. The Artwork pages and Franchise Collections use it too.
import React, { useCallback, useState } from 'react';
import Alert from 'Components/Alert';
import FieldSet from 'Components/FieldSet';
import FormInput from 'Components/Form/FormInput';
import FormInputHelpText from 'Components/Form/FormInputHelpText';
import FormLabel from 'Components/Form/FormLabel';
import FormRow from 'Components/Form/FormRow';
import SpinnerButton from 'Components/Link/SpinnerButton';
import useApiMutation from 'Helpers/Hooks/useApiMutation';
import { inputTypes, kinds } from 'Helpers/Props';
import { useManageSettings } from 'Settings/useSettings';
import { InputChanged } from 'typings/inputs';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import translate from 'Utilities/String/translate';
import styles from './JellyfinSettings.module.css';

interface JellyfinSettingsModel {
  url: string;
  apiKey: string;
}

interface TestResult {
  serverName: string;
  version: string;
  shokofinVersion: string | null;
  shokofinConnected: boolean | null;
}

function testText(result: TestResult) {
  const jellyfin = translate('JellyfinTestJellyfin', {
    name: result.serverName,
    version: result.version,
  });

  if (!result.shokofinVersion) {
    return `${jellyfin} ${translate('JellyfinTestNoShokofin')}`;
  }

  return `${jellyfin} ${translate(
    result.shokofinConnected
      ? 'JellyfinTestShokofinConnected'
      : 'JellyfinTestShokofinDisconnected',
    { version: result.shokofinVersion }
  )}`;
}

function JellyfinSettings() {
  const { settings, updateSetting, saveSettings, isSaving, saveError } =
    useManageSettings<JellyfinSettingsModel>('/settings/jellyfin');
  const [result, setResult] = useState<TestResult | null>(null);

  const {
    mutate: test,
    isPending: isTesting,
    error: testError,
  } = useApiMutation<TestResult, JellyfinSettingsModel>({
    path: '/jellyfin/test',
    method: 'POST',
    mutationOptions: {
      onSuccess: (answer) => setResult(answer),
      onError: () => setResult(null),
    },
  });

  const handleInputChange = useCallback(
    ({ name, value }: InputChanged) => {
      setResult(null);
      updateSetting(name as keyof JellyfinSettingsModel, value as string);
    },
    [updateSetting]
  );

  const handleTest = useCallback(() => {
    test({
      url: settings.url?.value ?? '',
      apiKey: settings.apiKey?.value ?? '',
    });
  }, [settings, test]);

  const hasChanges = !!settings.url?.pending || !!settings.apiKey?.pending;

  return (
    <FieldSet legend={translate('Jellyfin')}>
      <Alert kind={kinds.INFO}>{translate('JellyfinSettingsInfo')}</Alert>

      <FormRow>
        <FormLabel>{translate('Url')}</FormLabel>
        <FormInputHelpText text={translate('JellyfinUrlHelpText')} />
        <FormInput
          type={inputTypes.TEXT}
          name="url"
          onChange={handleInputChange}
          {...settings.url}
        />
      </FormRow>

      <FormRow>
        <FormLabel>{translate('ApiKey')}</FormLabel>
        <FormInputHelpText text={translate('JellyfinApiKeyHelpText')} />
        <FormInput
          type={inputTypes.PASSWORD}
          name="apiKey"
          onChange={handleInputChange}
          {...settings.apiKey}
        />
      </FormRow>

      {saveError ? (
        <Alert className={styles.result} kind={kinds.DANGER}>
          {getErrorMessage(saveError)}
        </Alert>
      ) : null}

      {testError ? (
        <Alert className={styles.result} kind={kinds.DANGER}>
          {getErrorMessage(testError)}
        </Alert>
      ) : null}

      {result ? (
        <Alert
          className={styles.result}
          kind={
            result.shokofinVersion && result.shokofinConnected
              ? kinds.SUCCESS
              : kinds.WARNING
          }
        >
          {testText(result)}
        </Alert>
      ) : null}

      <div className={styles.buttons}>
        <SpinnerButton
          kind={kinds.PRIMARY}
          isSpinning={isSaving}
          isDisabled={!hasChanges}
          onPress={saveSettings}
        >
          {translate('Save')}
        </SpinnerButton>

        <SpinnerButton
          isSpinning={isTesting}
          isDisabled={!settings.url?.value}
          onPress={handleTest}
        >
          {translate('Test')}
        </SpinnerButton>
      </div>
    </FieldSet>
  );
}

export default JellyfinSettings;
