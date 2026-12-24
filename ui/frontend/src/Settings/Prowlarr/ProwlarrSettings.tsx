// Sonoko: Settings > Indexers: the Prowlarr connection, torrent RSS feeds, and Prowlarr's indexers (read-only; they are managed in
// Prowlarr) with Sonoko's own settings for each (bible, "Indexers via Prowlarr").
import { useMutation, useQueryClient } from '@tanstack/react-query';
import React, { useCallback, useRef, useState } from 'react';
import Alert from 'Components/Alert';
import FieldSet from 'Components/FieldSet';
import CheckInput from 'Components/Form/CheckInput';
import Form from 'Components/Form/Form';
import FormInput from 'Components/Form/FormInput';
import FormInputHelpText from 'Components/Form/FormInputHelpText';
import FormLabel from 'Components/Form/FormLabel';
import FormRow from 'Components/Form/FormRow';
import Label from 'Components/Label';
import SpinnerButton from 'Components/Link/SpinnerButton';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import PageContentBody from 'Components/Page/PageContentBody';
import PageHeading from 'Components/Page/PageHeading';
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import { inputTypes, kinds } from 'Helpers/Props';
import IndexerOptions from 'Settings/Indexers/Options/IndexerOptions';
import settingsStyles from 'Settings/Settings.module.css';
import SettingsPage from 'Settings/SettingsPage';
import { apiErrorText, usePostJson } from 'Settings/Shoko/connection';
import { useManageSettings } from 'Settings/useSettings';
import { CheckInputChanged, InputChanged } from 'typings/inputs';
import { SettingsStateChange } from 'typings/Settings/SettingsState';
import fetchJson, { ApiError } from 'Utilities/Fetch/fetchJson';
import getQueryPath from 'Utilities/Fetch/getQueryPath';
import translate from 'Utilities/String/translate';
import TorrentFeeds from './TorrentFeeds';
import styles from './ProwlarrSettings.module.css';

interface ProwlarrConfig {
  url: string;
  apiKey: string;
}

interface IndexerModel {
  id: number;
  name: string;
  protocol: string;
  prowlarrPriority: number;
  prowlarrEnabled: boolean;
  disabledTill: string | null;
  enableRss: boolean;
  enableAutomaticSearch: boolean;
  enableInteractiveSearch: boolean;
  priority: number;
}

const INDEXERS = '/indexer';

function useEditIndexer() {
  const queryClient = useQueryClient();

  return useMutation<IndexerModel, ApiError, Partial<IndexerModel>>({
    mutationFn: ({ id, ...body }) =>
      fetchJson<IndexerModel, Partial<IndexerModel>>({
        path: getQueryPath(`${INDEXERS}/${id}`),
        method: 'PUT',
        body,
        headers: {
          'X-Api-Key': window.Sonoko.apiKey,
          'X-Sonoko-Client': 'Sonoko',
        },
      }),
    onSuccess: (updated) => {
      queryClient.setQueryData<IndexerModel[]>([INDEXERS], (old = []) =>
        old.map((indexer) => (indexer.id === updated.id ? updated : indexer))
      );
    },
  });
}

function IndexerRow({ indexer }: { indexer: IndexerModel }) {
  const { mutate } = useEditIndexer();
  const backingOff =
    indexer.disabledTill && new Date(indexer.disabledTill) > new Date();

  const handleCheck = useCallback(
    ({ name, value }: CheckInputChanged) => {
      mutate({ id: indexer.id, [name]: value });
    },
    [indexer.id, mutate]
  );

  const handlePriority = useCallback(
    ({ value }: InputChanged<number | null>) => {
      if (value && value >= 1 && value <= 50) {
        mutate({ id: indexer.id, priority: value });
      }
    },
    [indexer.id, mutate]
  );

  return (
    <tr className={styles.row}>
      <td className={styles.name}>
        {indexer.name}
        {indexer.prowlarrEnabled ? null : (
          <Label kind={kinds.DISABLED}>{translate('DisabledInProwlarr')}</Label>
        )}
        {backingOff ? (
          <Label kind={kinds.WARNING}>{translate('BackingOff')}</Label>
        ) : null}
      </td>
      <td>{indexer.protocol}</td>
      <td>{indexer.prowlarrPriority}</td>
      <td>
        <CheckInput
          name="enableRss"
          value={indexer.enableRss}
          onChange={handleCheck}
        />
      </td>
      <td>
        <CheckInput
          name="enableAutomaticSearch"
          value={indexer.enableAutomaticSearch}
          onChange={handleCheck}
        />
      </td>
      <td>
        <CheckInput
          name="enableInteractiveSearch"
          value={indexer.enableInteractiveSearch}
          onChange={handleCheck}
        />
      </td>
      <td className={styles.priority}>
        <FormInput
          type={inputTypes.NUMBER}
          name="priority"
          value={indexer.priority}
          min={1}
          max={50}
          onChange={handlePriority}
        />
      </td>
    </tr>
  );
}

function Indexers() {
  const { data = [], isFetched } = useApiQuery<IndexerModel[]>({
    path: INDEXERS,
  });

  return (
    <FieldSet legend={translate('Indexers')}>
      <Alert kind={kinds.INFO}>{translate('ProwlarrIndexersInfo')}</Alert>

      {isFetched && !data.length ? (
        <div className={styles.empty}>{translate('ProwlarrNoIndexers')}</div>
      ) : null}

      {data.length ? (
        <table className={styles.table}>
          <thead>
            <tr>
              <th>{translate('Name')}</th>
              <th>{translate('Protocol')}</th>
              <th>{translate('ProwlarrPriority')}</th>
              <th>{translate('Rss')}</th>
              <th>{translate('AutomaticSearch')}</th>
              <th>{translate('InteractiveSearch')}</th>
              <th>{translate('Priority')}</th>
            </tr>
          </thead>
          <tbody>
            {data.map((indexer) => (
              <IndexerRow key={indexer.id} indexer={indexer} />
            ))}
          </tbody>
        </table>
      ) : null}
    </FieldSet>
  );
}

function ProwlarrSettings() {
  const {
    isFetching,
    isFetched,
    error,
    hasPendingChanges,
    hasSettings,
    settings,
    isSaving,
    saveError,
    validationErrors,
    validationWarnings,
    saveSettings,
    updateSetting,
  } = useManageSettings<ProwlarrConfig>('/config/prowlarr');

  const test = usePostJson<
    ProwlarrConfig,
    { version: string; indexers: number }
  >('/config/prowlarr/test');

  const handleInputChange = useCallback(
    (change: InputChanged) => {
      // @ts-expect-error name needs to be keyof ProwlarrConfig
      updateSetting(change.name, change.value);
      test.reset();
    },
    [updateSetting, test]
  );

  // Sonarr's indexer options (with Sonoko's search settings) save with the page.
  const saveOptions = useRef<() => void>(() => {});
  const [optionsState, setOptionsState] = useState({
    isSaving: false,
    hasPendingChanges: false,
  });

  const setOptionsSave = useCallback((save: () => void) => {
    saveOptions.current = save;
  }, []);

  const handleOptionsStateChange = useCallback(
    ({ isSaving, hasPendingChanges }: SettingsStateChange) => {
      setOptionsState({ isSaving, hasPendingChanges });
    },
    []
  );

  const handleSavePress = useCallback(() => {
    if (hasPendingChanges) {
      saveSettings();
    }

    if (optionsState.hasPendingChanges) {
      saveOptions.current();
    }
  }, [saveSettings, hasPendingChanges, optionsState.hasPendingChanges]);

  const handleTestPress = useCallback(() => {
    test.post({ url: settings.url?.value, apiKey: settings.apiKey?.value });
  }, [settings, test]);

  return (
    <SettingsPage
      title={translate('IndexerSettings')}
      hasPendingChanges={hasPendingChanges || optionsState.hasPendingChanges}
      isSaving={isSaving || optionsState.isSaving}
      onSavePress={handleSavePress}
    >
      <PageContentBody>
        <div className={settingsStyles.section}>
          <PageHeading
            scope={translate('Settings')}
            title={translate('Indexers')}
          />

          {isFetching && !isFetched ? <LoadingIndicator /> : null}

          {!isFetching && error ? (
            <Alert kind={kinds.DANGER}>
              {translate('ProwlarrSettingsLoadError')}
            </Alert>
          ) : null}

          {hasSettings && isFetched && !error ? (
            <Form
              id="prowlarrSettings"
              validationErrors={validationErrors}
              validationWarnings={validationWarnings}
            >
              <FieldSet legend="Prowlarr">
                {saveError && !validationErrors.length ? (
                  <Alert kind={kinds.DANGER}>{apiErrorText(saveError)}</Alert>
                ) : null}

                <FormRow>
                  <FormLabel>{translate('Url')}</FormLabel>
                  <FormInputHelpText text={translate('ProwlarrUrlHelpText')} />
                  <FormInput
                    type={inputTypes.TEXT}
                    name="url"
                    onChange={handleInputChange}
                    {...settings.url}
                  />
                </FormRow>

                <FormRow>
                  <FormLabel>{translate('ApiKey')}</FormLabel>
                  <FormInputHelpText
                    text={translate('ProwlarrApiKeyHelpText')}
                  />
                  <FormInput
                    type={inputTypes.PASSWORD}
                    name="apiKey"
                    onChange={handleInputChange}
                    {...settings.apiKey}
                  />
                </FormRow>

                <div className={styles.testRow}>
                  <SpinnerButton
                    isSpinning={test.isPending}
                    onPress={handleTestPress}
                  >
                    {translate('Test')}
                  </SpinnerButton>

                  {test.result ? (
                    <span className={styles.testOk}>
                      {translate('ProwlarrTestOk', {
                        version: test.result.version,
                        count: test.result.indexers,
                      })}
                    </span>
                  ) : null}

                  {test.error ? (
                    <span className={styles.testFailed}>
                      {apiErrorText(test.error)}
                    </span>
                  ) : null}
                </div>
              </FieldSet>
            </Form>
          ) : null}

          <Indexers />

          <TorrentFeeds />

          <IndexerOptions
            setChildSave={setOptionsSave}
            onChildStateChange={handleOptionsStateChange}
          />
        </div>
      </PageContentBody>
    </SettingsPage>
  );
}

export default ProwlarrSettings;
