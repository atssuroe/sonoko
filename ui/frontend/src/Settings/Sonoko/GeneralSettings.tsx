// Sonoko: Settings > General: the API key, and the one-time settings import from Sonarr (bible, "Importing settings
// from Sonarr"). Sonarr's own General page (host, proxy, updates, ...) has nothing for Sonoko to set.
import { useMutation } from '@tanstack/react-query';
import React, { useCallback, useState } from 'react';
import Alert from 'Components/Alert';
import FieldSet from 'Components/FieldSet';
import FormInput from 'Components/Form/FormInput';
import FormInputHelpText from 'Components/Form/FormInputHelpText';
import FormLabel from 'Components/Form/FormLabel';
import FormRow from 'Components/Form/FormRow';
import TextInput from 'Components/Form/TextInput';
import SpinnerButton from 'Components/Link/SpinnerButton';
import PageContentBody from 'Components/Page/PageContentBody';
import PageHeading from 'Components/Page/PageHeading';
import { inputTypes, kinds } from 'Helpers/Props';
import settingsStyles from 'Settings/Settings.module.css';
import SettingsPage from 'Settings/SettingsPage';
import { apiErrorText, usePostJson } from 'Settings/Shoko/connection';
import { FileInputChanged, InputChanged } from 'typings/inputs';
import { ApiError } from 'Utilities/Fetch/fetchJson';
import getQueryPath from 'Utilities/Fetch/getQueryPath';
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

/** Sonoko: uploads a Sonarr backup to the import. */
function useBackupImport() {
  return useMutation<ImportSummary, ApiError, File>({
    mutationFn: async (file) => {
      const formData = new FormData();
      formData.append('backup', file);

      const response = await fetch(
        getQueryPath('/config/sonarr/import/backup'),
        {
          method: 'POST',
          headers: {
            'X-Api-Key': window.Sonoko.apiKey,
            'X-Sonoko-Client': 'Sonoko',
          },
          body: formData,
        }
      );
      const body = await response.json().catch(() => undefined);

      if (!response.ok) {
        throw new ApiError(
          '/config/sonarr/import/backup',
          response.status,
          response.statusText,
          body
        );
      }

      return body as ImportSummary;
    },
  });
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
  const backupImport = useBackupImport();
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
    backupImport.reset();
    sonarrImport.post({ url, apiKey });
  }, [sonarrImport, url, apiKey, backupImport]);

  const [file, setFile] = useState<File | null>(null);

  const handleFileChange = useCallback(({ files }: FileInputChanged) => {
    setFile(files?.[0] ?? null);
  }, []);

  const handleBackupImportPress = useCallback(() => {
    if (file) {
      sonarrImport.reset();
      backupImport.mutate(file);
    }
  }, [file, backupImport, sonarrImport]);

  const summary = sonarrImport.result ?? backupImport.data;
  const importError = sonarrImport.error ?? backupImport.error;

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

            <div className={styles.backupRow}>
              <FormRow>
                <FormLabel>{translate('SonarrBackup')}</FormLabel>
                <FormInputHelpText text={translate('SonarrBackupHelpText')} />
                <TextInput
                  type="file"
                  name="sonarrBackup"
                  value=""
                  onChange={handleFileChange}
                />
              </FormRow>

              <SpinnerButton
                kind={kinds.PRIMARY}
                isSpinning={backupImport.isPending}
                isDisabled={!file}
                onPress={handleBackupImportPress}
              >
                {translate('ImportBackup')}
              </SpinnerButton>
            </div>

            {importError ? (
              <Alert className={styles.result} kind={kinds.DANGER}>
                {apiErrorText(importError)}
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
