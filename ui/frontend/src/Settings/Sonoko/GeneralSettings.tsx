// Sonoko: Settings > General: the API key, and the one-time settings import from Sonarr (bible, "Importing settings
// from Sonarr"). Sonarr's own General page (host, proxy, updates, ...) has nothing for Sonoko to set.
import React, { useCallback, useState } from 'react';
import Alert from 'Components/Alert';
import FieldSet from 'Components/FieldSet';
import FormInput from 'Components/Form/FormInput';
import FormInputHelpText from 'Components/Form/FormInputHelpText';
import FormLabel from 'Components/Form/FormLabel';
import FormRow from 'Components/Form/FormRow';
import SpinnerButton from 'Components/Link/SpinnerButton';
import PageContentBody from 'Components/Page/PageContentBody';
import PageHeading from 'Components/Page/PageHeading';
import { inputTypes, kinds } from 'Helpers/Props';
import settingsStyles from 'Settings/Settings.module.css';
import SettingsPage from 'Settings/SettingsPage';
import { apiErrorText, usePostJson } from 'Settings/Shoko/connection';
import { InputChanged } from 'typings/inputs';
import translate from 'Utilities/String/translate';
import styles from './GeneralSettings.module.css';

interface Counts {
  added: number;
  updated: number;
  skipped: number;
}

interface ImportSummary {
  sonarrVersion: string;
  tags: number;
  qualityDefinitions: number;
  customFormats: Counts;
  qualityProfiles: Counts;
  releaseProfiles: Counts;
  delayProfiles: Counts;
  downloadClients: Counts;
  warnings: string[];
}

function ignoreChange() {
  // The API key is shown, not edited.
}

function countsText(counts: Counts) {
  return translate('ImportCounts', { ...counts });
}

function GeneralSettings() {
  const [url, setUrl] = useState('');
  const [apiKey, setApiKey] = useState('');
  const sonarrImport = usePostJson<
    { url: string; apiKey: string },
    ImportSummary
  >('/config/sonarr/import');

  const handleUrlChange = useCallback(({ value }: InputChanged<string>) => {
    setUrl(value);
  }, []);

  const handleApiKeyChange = useCallback(({ value }: InputChanged<string>) => {
    setApiKey(value);
  }, []);

  const handleImportPress = useCallback(() => {
    sonarrImport.post({ url, apiKey });
  }, [sonarrImport, url, apiKey]);

  const summary = sonarrImport.result;

  return (
    <SettingsPage title={translate('GeneralSettings')} showSave={false}>
      <PageContentBody>
        <div className={settingsStyles.section}>
          <PageHeading
            scope={translate('Settings')}
            title={translate('General')}
          />

          <FieldSet legend={translate('Security')}>
            <FormRow>
              <FormLabel>{translate('ApiKey')}</FormLabel>
              <FormInputHelpText text={translate('SonokoApiKeyHelpText')} />
              <FormInput
                type={inputTypes.TEXT}
                name="apiKey"
                value={window.Sonoko.apiKey}
                readOnly={true}
                onChange={ignoreChange}
              />
            </FormRow>
          </FieldSet>

          <FieldSet legend={translate('ImportFromSonarr')}>
            <Alert kind={kinds.INFO}>{translate('ImportFromSonarrInfo')}</Alert>

            <FormRow>
              <FormLabel>{translate('SonarrUrl')}</FormLabel>
              <FormInput
                type={inputTypes.TEXT}
                name="sonarrUrl"
                value={url}
                placeholder="http://sonarr:8989"
                onChange={handleUrlChange}
              />
            </FormRow>

            <FormRow>
              <FormLabel>{translate('SonarrApiKey')}</FormLabel>
              <FormInput
                type={inputTypes.PASSWORD}
                name="sonarrApiKey"
                value={apiKey}
                onChange={handleApiKeyChange}
              />
            </FormRow>

            <SpinnerButton
              kind={kinds.PRIMARY}
              isSpinning={sonarrImport.isPending}
              isDisabled={!url.trim() || !apiKey.trim()}
              onPress={handleImportPress}
            >
              {translate('Import')}
            </SpinnerButton>

            {sonarrImport.error ? (
              <Alert className={styles.result} kind={kinds.DANGER}>
                {apiErrorText(sonarrImport.error)}
              </Alert>
            ) : null}

            {summary ? (
              <div className={styles.result}>
                <Alert kind={kinds.SUCCESS}>
                  {translate('ImportedFromSonarr', {
                    version: summary.sonarrVersion,
                  })}
                </Alert>
                <ul className={styles.counts}>
                  <li>
                    {translate('Tags')}: {summary.tags}
                  </li>
                  <li>
                    {translate('QualityDefinitions')}:{' '}
                    {summary.qualityDefinitions}
                  </li>
                  <li>
                    {translate('CustomFormats')}:{' '}
                    {countsText(summary.customFormats)}
                  </li>
                  <li>
                    {translate('QualityProfiles')}:{' '}
                    {countsText(summary.qualityProfiles)}
                  </li>
                  <li>
                    {translate('ReleaseProfiles')}:{' '}
                    {countsText(summary.releaseProfiles)}
                  </li>
                  <li>
                    {translate('DelayProfiles')}:{' '}
                    {countsText(summary.delayProfiles)}
                  </li>
                  <li>
                    {translate('DownloadClients')}:{' '}
                    {countsText(summary.downloadClients)}
                  </li>
                </ul>
                {summary.warnings.length ? (
                  <Alert kind={kinds.WARNING}>
                    <ul className={styles.warnings}>
                      {summary.warnings.map((warning) => (
                        <li key={warning}>{warning}</li>
                      ))}
                    </ul>
                  </Alert>
                ) : null}
              </div>
            ) : null}
          </FieldSet>
        </div>
      </PageContentBody>
    </SettingsPage>
  );
}

export default GeneralSettings;
