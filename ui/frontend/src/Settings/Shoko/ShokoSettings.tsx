// Sonoko: Settings > Shoko: the connection, the plugin repository Sonoko serves, Shoko's managed folders, and
// Shoko's path maps.
import React, { useCallback } from 'react';
import Alert from 'Components/Alert';
import DescriptionList from 'Components/DescriptionList/DescriptionList';
import DescriptionListItem from 'Components/DescriptionList/DescriptionListItem';
import FieldSet from 'Components/FieldSet';
import Form from 'Components/Form/Form';
import FormInput from 'Components/Form/FormInput';
import FormInputHelpText from 'Components/Form/FormInputHelpText';
import FormLabel from 'Components/Form/FormLabel';
import FormRow from 'Components/Form/FormRow';
import ClipboardButton from 'Components/Link/ClipboardButton';
import SpinnerButton from 'Components/Link/SpinnerButton';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import PageContentBody from 'Components/Page/PageContentBody';
import PageHeading from 'Components/Page/PageHeading';
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import { inputTypes, kinds } from 'Helpers/Props';
import settingsStyles from 'Settings/Settings.module.css';
import SettingsPage from 'Settings/SettingsPage';
import { useManageSettings } from 'Settings/useSettings';
import useSystemStatus from 'System/Status/useSystemStatus';
import { InputChanged } from 'typings/inputs';
import translate from 'Utilities/String/translate';
import { apiErrorText, usePostJson } from './connection';
import PathMaps from './PathMaps/PathMaps';
import ShokoGroups from './ShokoGroups';
import styles from './ShokoSettings.module.css';

export interface ShokoConfig {
  url: string;
  username: string;
  password: string;
  apiKey: string;
  device: string;
  configured: boolean;
}

interface ShokoFolder {
  id: number;
  name: string;
  path: string;
  dropSource: boolean;
  dropDestination: boolean;
}

interface ShokoTestResult {
  version: string;
  plugin: { version: string | null; enabled: boolean } | null;
}

function ShokoStatusList() {
  const { data } = useSystemStatus();
  const shoko = data.shoko;

  if (!shoko) {
    return null;
  }

  let connection = translate('ShokoNotConfigured');

  if (shoko.configured) {
    connection = shoko.reachable
      ? translate('ShokoReachable', { version: shoko.version ?? '?' })
      : translate('ShokoUnreachable', { error: shoko.lastError ?? '' });
  }

  return (
    <DescriptionList>
      <DescriptionListItem title={translate('Connection')} data={connection} />
      <DescriptionListItem
        title={translate('ShokoEvents')}
        data={
          shoko.signalrConnected
            ? translate('Connected')
            : shoko.signalrError ?? translate('NotConnected')
        }
      />
      <DescriptionListItem
        title={translate('CompanionPlugin')}
        data={
          shoko.plugin
            ? `${shoko.plugin.version ?? '?'}${
                shoko.plugin.enabled ? '' : ` (${translate('Disabled')})`
              }`
            : translate('NotInstalled')
        }
      />
      <DescriptionListItem
        title={translate('LastMirror')}
        data={
          shoko.mirror.running
            ? translate('Running')
            : shoko.mirror.lastCompletedAt ?? translate('Never')
        }
      />
    </DescriptionList>
  );
}

interface PluginRepository {
  path: string;
  versions: string[];
  folders: string[];
}

function noop() {
  // The address is read-only.
}

function PluginRepositoryFields() {
  const { data } = useApiQuery<PluginRepository>({ path: '/plugin' });

  if (!data) {
    return null;
  }

  const url = `${window.location.protocol}//${window.location.host}${window.Sonoko.urlBase}${data.path}`;

  return (
    <FieldSet legend={translate('PluginRepository')}>
      {data.versions.length ? null : (
        <Alert kind={kinds.WARNING}>
          {translate('PluginRepositoryEmpty', {
            folders: data.folders.join(', '),
          })}
        </Alert>
      )}

      <FormRow>
        <FormLabel>{translate('Url')}</FormLabel>
        <FormInputHelpText text={translate('PluginRepositoryHelpText')} />
        <FormInput
          type={inputTypes.TEXT}
          name="pluginRepositoryUrl"
          value={url}
          readOnly={true}
          buttons={[
            <ClipboardButton key="copy" value={url} kind={kinds.DEFAULT} />,
          ]}
          onChange={noop}
        />
      </FormRow>

      {data.versions.length ? (
        <FormRow>
          <FormLabel>{translate('PluginRepositoryVersions')}</FormLabel>
          <span className={styles.pluginVersions}>
            {data.versions.join(', ')}
          </span>
        </FormRow>
      ) : null}
    </FieldSet>
  );
}

function ShokoFolders() {
  const { data = [], isFetched } = useApiQuery<ShokoFolder[]>({
    path: '/shoko/folder',
  });

  return (
    <FieldSet legend={translate('ShokoFolders')}>
      {isFetched && !data.length ? (
        <Alert kind={kinds.INFO}>{translate('ShokoFoldersNone')}</Alert>
      ) : null}
      {data.map((folder) => (
        <div key={folder.id} className={styles.folder}>
          <span className={styles.folderName}>{folder.name}</span>
          <span className={styles.folderPath}>{folder.path}</span>
          <span className={styles.folderRoles}>
            {[
              folder.dropSource ? translate('DropSource') : null,
              folder.dropDestination ? translate('DropDestination') : null,
            ]
              .filter(Boolean)
              .join(', ')}
          </span>
        </div>
      ))}
    </FieldSet>
  );
}

function ShokoSettings() {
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
  } = useManageSettings<ShokoConfig>('/config/shoko');

  const test = usePostJson<Partial<ShokoConfig>, ShokoTestResult>(
    '/config/shoko/test'
  );

  const handleInputChange = useCallback(
    (change: InputChanged) => {
      // @ts-expect-error name needs to be keyof ShokoConfig
      updateSetting(change.name, change.value);
      test.reset();
    },
    [updateSetting, test]
  );

  const handleSavePress = useCallback(() => {
    saveSettings();
  }, [saveSettings]);

  const handleTestPress = useCallback(() => {
    test.post({
      url: settings.url?.value,
      apiKey: settings.apiKey?.value,
      username: settings.username?.value,
      password: settings.password?.value,
      device: settings.device?.value,
    });
  }, [settings, test]);

  return (
    <SettingsPage
      title={translate('ShokoSettings')}
      hasPendingChanges={hasPendingChanges}
      isSaving={isSaving}
      onSavePress={handleSavePress}
    >
      <PageContentBody>
        <div className={settingsStyles.section}>
          <PageHeading
            scope={translate('Settings')}
            title={translate('Shoko')}
          />

          {isFetching && !isFetched ? <LoadingIndicator /> : null}

          {!isFetching && error ? (
            <Alert kind={kinds.DANGER}>
              {translate('ShokoSettingsLoadError')}
            </Alert>
          ) : null}

          <FieldSet legend={translate('Status')}>
            <ShokoStatusList />
          </FieldSet>

          {hasSettings && isFetched && !error ? (
            <Form
              id="shokoSettings"
              validationErrors={validationErrors}
              validationWarnings={validationWarnings}
            >
              <FieldSet legend={translate('Connection')}>
                {saveError ? (
                  <Alert kind={kinds.DANGER}>{apiErrorText(saveError)}</Alert>
                ) : null}

                <FormRow>
                  <FormLabel>{translate('Url')}</FormLabel>
                  <FormInputHelpText text={translate('ShokoUrlHelpText')} />
                  <FormInput
                    type={inputTypes.TEXT}
                    name="url"
                    onChange={handleInputChange}
                    {...settings.url}
                  />
                </FormRow>

                <FormRow>
                  <FormLabel>{translate('ApiKey')}</FormLabel>
                  <FormInputHelpText text={translate('ShokoApiKeyHelpText')} />
                  <FormInput
                    type={inputTypes.PASSWORD}
                    name="apiKey"
                    onChange={handleInputChange}
                    {...settings.apiKey}
                  />
                </FormRow>

                <FormRow>
                  <FormLabel>{translate('Username')}</FormLabel>
                  <FormInputHelpText
                    text={translate('ShokoUsernameHelpText')}
                  />
                  <FormInput
                    type={inputTypes.TEXT}
                    name="username"
                    onChange={handleInputChange}
                    {...settings.username}
                  />
                </FormRow>

                <FormRow>
                  <FormLabel>{translate('Password')}</FormLabel>
                  <FormInput
                    type={inputTypes.PASSWORD}
                    name="password"
                    onChange={handleInputChange}
                    {...settings.password}
                  />
                </FormRow>

                <FormRow>
                  <FormLabel>{translate('ShokoDevice')}</FormLabel>
                  <FormInputHelpText text={translate('ShokoDeviceHelpText')} />
                  <FormInput
                    type={inputTypes.TEXT}
                    name="device"
                    onChange={handleInputChange}
                    {...settings.device}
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
                      {translate('ShokoTestOk', {
                        version: test.result.version,
                        plugin: test.result.plugin?.version
                          ? translate('ShokoTestPlugin', {
                              version: test.result.plugin.version,
                            })
                          : translate('ShokoTestNoPlugin'),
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

          <PluginRepositoryFields />

          <ShokoFolders />

          <PathMaps service="shoko" />

          <ShokoGroups />
        </div>
      </PageContentBody>
    </SettingsPage>
  );
}

export default ShokoSettings;
