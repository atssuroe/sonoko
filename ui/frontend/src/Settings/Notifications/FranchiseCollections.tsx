// Sonoko: Settings > Connect > Franchise Collections. A Jellyfin collection for each franchise, so its shows and films
// stay shows and films. Preview Changes lists what a sync would do, and whether Jellyfin and Shokofin are set up for it;
// Sync Now does it; the Sync Franchise Collections task keeps them up to date.
import React, { useCallback, useState } from 'react';
import {
  useCommand,
  useCommandExecuting,
  useExecuteCommand,
} from 'Commands/useCommands';
import Alert from 'Components/Alert';
import FieldSet from 'Components/FieldSet';
import FormInput from 'Components/Form/FormInput';
import FormInputHelpText from 'Components/Form/FormInputHelpText';
import FormLabel from 'Components/Form/FormLabel';
import FormRow from 'Components/Form/FormRow';
import Button from 'Components/Link/Button';
import SpinnerButton from 'Components/Link/SpinnerButton';
import ConfirmModal from 'Components/Modal/ConfirmModal';
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import { inputTypes, kinds } from 'Helpers/Props';
import styles from 'Settings/Shoko/ShokoSettings.module.css';
import { useManageSettings } from 'Settings/useSettings';
import { CheckInputChanged } from 'typings/inputs';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import translate from 'Utilities/String/translate';

const SYNC = 'SyncFranchiseCollections';

interface CollectionSettings {
  enabled: boolean;
}

interface Preview {
  setup: {
    groupsMovies: boolean;
    groupsShows: boolean;
    /** Shokofin's names for its library structure and the collections it makes. */
    structure: string | null;
    shokofinCollections: string | null;
    blocked: boolean;
  };
  /** How many of Sonoko's there are. */
  count: number;
  create: { seriesId: number; title: string; add: string[] }[];
  update: {
    seriesId: number;
    title: string;
    newTitle: string | null;
    add: string[];
    remove: string[];
  }[];
  delete: string[];
  taken: string[];
}

function updateText({ newTitle, add, remove }: Preview['update'][number]) {
  return [
    newTitle ? translate('CollectionsRenames', { name: newTitle }) : null,
    add.length ? translate('CollectionsAdds', { items: add.join(', ') }) : null,
    remove.length
      ? translate('CollectionsRemoves', { items: remove.join(', ') })
      : null,
  ]
    .filter(Boolean)
    .join(' ');
}

function CollectionsPreview() {
  const { data, error, isFetching } = useApiQuery<Preview>({
    path: '/jellyfin/collections',
    queryOptions: { refetchOnWindowFocus: false, retry: false, gcTime: 0 },
  });

  if (isFetching && !data) {
    return (
      <div className={styles.groupsSummary}>
        {translate('CollectionsReading')}
      </div>
    );
  }

  if (error) {
    return <Alert kind={kinds.DANGER}>{getErrorMessage(error)}</Alert>;
  }

  if (!data) {
    return null;
  }

  const { setup, create, update, taken } = data;
  const isGrouped = setup.groupsMovies && setup.groupsShows;

  return (
    <div className={styles.groupsPreview}>
      {setup.blocked ? (
        <Alert kind={kinds.DANGER}>{translate('CollectionsBlocked')}</Alert>
      ) : null}

      {setup.structure === 'Shoko_Groups' ? (
        <Alert kind={kinds.WARNING}>
          {translate('CollectionsShokoGroups')}
        </Alert>
      ) : null}

      <Alert kind={isGrouped ? kinds.SUCCESS : kinds.INFO}>
        {translate(isGrouped ? 'CollectionsGrouped' : 'CollectionsNotGrouped')}
      </Alert>

      {taken.length ? (
        <Alert kind={kinds.WARNING}>
          {translate('CollectionsTaken', { names: taken.join(', ') })}
        </Alert>
      ) : null}

      <div className={styles.groupsSummary}>
        {translate('CollectionsSummary', {
          count: data.count,
          create: create.length,
          update: update.length,
          remove: data.delete.length,
        })}
      </div>

      <ul className={styles.groupsList}>
        {create.map(({ seriesId, title, add }) => (
          <li key={`c${seriesId}`}>
            <span className={styles.groupsFranchise}>{title}</span>
            {': '}
            {translate('CollectionsCreates', { items: add.join(', ') })}
          </li>
        ))}
        {update.map((change) => (
          <li key={`u${change.seriesId}`}>
            <span className={styles.groupsFranchise}>{change.title}</span>
            {': '}
            {updateText(change)}
          </li>
        ))}
        {data.delete.map((name, index) => (
          <li key={`d${index}`}>
            <span className={styles.groupsFranchise}>{name}</span>
            {': '}
            {translate('CollectionsDeletes')}
          </li>
        ))}
      </ul>
    </div>
  );
}

function FranchiseCollections() {
  const { settings, updateSetting, saveSettings, isSaving, saveError } =
    useManageSettings<CollectionSettings>('/settings/collections');
  const executeCommand = useExecuteCommand();
  const isSyncing = useCommandExecuting(SYNC);
  const lastSync = useCommand(SYNC);
  const [previewKey, setPreviewKey] = useState(0);
  const [isRemoveOpen, setIsRemoveOpen] = useState(false);
  const hasChanges = !!settings.enabled?.pending;

  const handleChange = useCallback(
    ({ value }: CheckInputChanged) => {
      updateSetting('enabled', value);
    },
    [updateSetting]
  );
  const handlePreview = useCallback(() => {
    setPreviewKey((key) => key + 1);
  }, []);
  const handleSync = useCallback(() => {
    setPreviewKey(0);
    executeCommand({ name: SYNC, remove: false });
  }, [executeCommand]);
  const handleRemovePress = useCallback(() => setIsRemoveOpen(true), []);
  const handleRemoveCancel = useCallback(() => setIsRemoveOpen(false), []);
  const handleRemove = useCallback(() => {
    setIsRemoveOpen(false);
    setPreviewKey(0);
    executeCommand({ name: SYNC, remove: true });
  }, [executeCommand]);

  return (
    <FieldSet legend={translate('FranchiseCollections')}>
      <Alert kind={kinds.INFO}>{translate('FranchiseCollectionsInfo')}</Alert>

      <FormRow>
        <FormLabel>{translate('FranchiseCollectionsEnable')}</FormLabel>
        <FormInputHelpText
          text={translate('FranchiseCollectionsEnableHelpText')}
        />
        <FormInput
          type={inputTypes.CHECK}
          name="enabled"
          onChange={handleChange}
          {...settings.enabled}
        />
      </FormRow>

      {saveError ? (
        <Alert kind={kinds.DANGER}>{getErrorMessage(saveError)}</Alert>
      ) : null}

      <div className={styles.groupsButtons}>
        <SpinnerButton
          kind={kinds.PRIMARY}
          isSpinning={isSaving}
          isDisabled={!hasChanges}
          onPress={saveSettings}
        >
          {translate('Save')}
        </SpinnerButton>

        <Button onPress={handlePreview}>
          {translate('ShokoGroupsPreview')}
        </Button>

        <SpinnerButton
          isSpinning={isSyncing}
          isDisabled={!settings.enabled?.value || hasChanges || isSyncing}
          onPress={handleSync}
        >
          {translate('ShokoGroupsSyncNow')}
        </SpinnerButton>

        <Button
          kind={kinds.DANGER}
          isDisabled={isSyncing || !!settings.enabled?.value}
          onPress={handleRemovePress}
        >
          {translate('CollectionsRemoveAll')}
        </Button>
      </div>

      {previewKey > 0 ? <CollectionsPreview key={previewKey} /> : null}

      {!previewKey && lastSync?.message && !isSyncing ? (
        <Alert
          className={styles.groupsResult}
          kind={lastSync.status === 'completed' ? kinds.INFO : kinds.DANGER}
        >
          {lastSync.message}
        </Alert>
      ) : null}

      <ConfirmModal
        isOpen={isRemoveOpen}
        kind={kinds.DANGER}
        title={translate('CollectionsRemoveAll')}
        message={translate('CollectionsRemoveAllMessage')}
        confirmLabel={translate('CollectionsRemoveAll')}
        onConfirm={handleRemove}
        onCancel={handleRemoveCancel}
      />
    </FieldSet>
  );
}

export default FranchiseCollections;
