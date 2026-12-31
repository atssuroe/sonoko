// Sonoko: Settings > Shoko > Shoko Groups. Keeps franchises and Shoko's groups in step, in the direction chosen (off by
// default): franchises drive groups, groups drive franchises, or franchises place new series and groups win after.
// Preview Changes lists what a sync in the chosen direction would do, without changing anything; Sync Now runs the
// saved direction; the Sync Shoko Groups task runs it every 6 hours.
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
import SpinnerButton from 'Components/Link/SpinnerButton';
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import { inputTypes, kinds } from 'Helpers/Props';
import { useManageSettings } from 'Settings/useSettings';
import { CheckInputChanged } from 'typings/inputs';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import translate from 'Utilities/String/translate';
import styles from './ShokoSettings.module.css';

interface GroupSettings {
  groupSync: string;
  nameGroupsAfterFranchises: boolean;
}

interface FranchiseChange {
  aid: number;
  anime: string;
  fromFranchise: string;
  group: string;
  to:
    | { kind: 'franchise'; franchiseId: number; franchise: string }
    | { kind: 'own' }
    | { kind: 'with'; leader: number; leaderName: string };
}

const modeOptions = [
  {
    key: 'off',
    get value() {
      return translate('ShokoGroupsModeOff');
    },
  },
  {
    key: 'franchises',
    get value() {
      return translate('ShokoGroupsModeFranchises');
    },
  },
  {
    key: 'groups',
    get value() {
      return translate('ShokoGroupsModeGroups');
    },
  },
  {
    key: 'hybrid',
    get value() {
      return translate('ShokoGroupsModeHybrid');
    },
  },
];

interface GroupChange {
  franchiseId: number;
  franchise: string;
  action: 'create' | 'update';
  groupId: number | null;
  groupName: string | null;
  newName: string | null;
  series: number[];
  seriesNames: string[];
  fromGroups: string[];
}

interface DetailChange {
  franchiseId: number;
  franchise: string;
  change: string;
}

interface GroupPreview {
  groupChanges: GroupChange[];
  franchiseChanges: FranchiseChange[];
  detailChanges: DetailChange[];
  seriesMoved: number;
  groupsCreated: number;
  regrouped: boolean;
}

function franchiseChangeText(change: FranchiseChange) {
  if (change.to.kind === 'own') {
    return translate('ShokoGroupsSplits', {
      from: change.fromFranchise,
      group: change.group,
    });
  }

  return translate('ShokoGroupsJoins', {
    from: change.fromFranchise,
    to:
      change.to.kind === 'franchise'
        ? change.to.franchise
        : translate('ShokoGroupsLeaderFranchise', {
            name: change.to.leaderName,
          }),
    group: change.group,
  });
}

const SYNC = 'SyncShokoGroups';

function changeText(change: GroupChange) {
  const moved = change.series.length
    ? translate('ShokoGroupsMoves', {
        count: change.series.length,
        from: change.fromGroups.length
          ? change.fromGroups.join(', ')
          : translate('ShokoGroupsNoGroup'),
      })
    : '';
  const renamed = change.newName
    ? translate('ShokoGroupsRenames', { name: change.newName })
    : '';

  if (change.action === 'create') {
    return translate('ShokoGroupsCreates', { moved, renamed });
  }

  return translate('ShokoGroupsUpdates', {
    group: change.groupName ?? `#${change.groupId}`,
    moved,
    renamed,
  });
}

export function GroupsPreview({ mode }: { mode: string }) {
  const { data, error, isFetching } = useApiQuery<GroupPreview>({
    path: '/shoko/groups/preview',
    queryParams: { mode },
    queryOptions: { refetchOnWindowFocus: false, retry: false, gcTime: 0 },
  });

  if (isFetching && !data) {
    return (
      <div className={styles.groupsSummary}>
        {translate('ShokoGroupsReading')}
      </div>
    );
  }

  if (error) {
    return <Alert kind={kinds.DANGER}>{getErrorMessage(error)}</Alert>;
  }

  if (!data) {
    return null;
  }

  const total =
    data.groupChanges.length +
    data.franchiseChanges.length +
    data.detailChanges.length;

  return (
    <div className={styles.groupsPreview}>
      {data.regrouped ? (
        <Alert kind={kinds.WARNING}>{translate('ShokoGroupsRegrouped')}</Alert>
      ) : null}

      <div className={styles.groupsSummary}>
        {total ? null : translate('ShokoGroupsAllInStep')}
        {data.franchiseChanges.length
          ? translate('ShokoGroupsPreviewFranchises', {
              count: data.franchiseChanges.length,
            })
          : null}
        {data.franchiseChanges.length && data.groupChanges.length ? ' ' : null}
        {data.groupChanges.length
          ? translate('ShokoGroupsPreviewGroups', {
              count: data.groupChanges.length,
              created: data.groupsCreated,
              moved: data.seriesMoved,
            })
          : null}
        {data.detailChanges.length
          ? ` ${translate('ShokoGroupsPreviewDetails', {
              count: data.detailChanges.length,
            })}`
          : null}
      </div>

      {total ? (
        <ul className={styles.groupsList}>
          {data.franchiseChanges.map((change) => (
            <li key={`f${change.aid}`}>
              <span className={styles.groupsFranchise}>{change.anime}</span>
              {': '}
              {franchiseChangeText(change)}
            </li>
          ))}
          {data.groupChanges.map((change) => (
            <li key={`g${change.franchiseId}`}>
              <span className={styles.groupsFranchise}>{change.franchise}</span>
              {': '}
              {changeText(change)}
            </li>
          ))}
          {data.detailChanges.map((change, index) => (
            <li key={`d${index}`}>
              <span className={styles.groupsFranchise}>{change.franchise}</span>
              {': '}
              {change.change}
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}

function ShokoGroups() {
  const { settings, updateSetting, saveSettings, isSaving, saveError } =
    useManageSettings<GroupSettings>('/settings/groups');
  const mode = settings.groupSync?.value ?? 'off';
  const savedMode = settings.groupSync?.pending
    ? settings.groupSync.previousValue
    : mode;
  const executeCommand = useExecuteCommand();
  const isSyncing = useCommandExecuting(SYNC);
  const lastSync = useCommand(SYNC);
  const [previewKey, setPreviewKey] = useState(0);

  const handleModeChange = useCallback(
    ({ value }: { value: string }) => {
      setPreviewKey(0);
      updateSetting('groupSync', value);
    },
    [updateSetting]
  );

  const handleCheck = useCallback(
    ({ name, value }: CheckInputChanged) => {
      updateSetting(name as keyof GroupSettings, value);
    },
    [updateSetting]
  );

  const handlePreview = useCallback(() => {
    setPreviewKey((key) => key + 1);
  }, []);

  const handleSync = useCallback(() => {
    setPreviewKey(0);
    executeCommand({ name: SYNC });
  }, [executeCommand]);

  const hasChanges =
    !!settings.groupSync?.pending ||
    !!settings.nameGroupsAfterFranchises?.pending;

  return (
    <FieldSet legend={translate('ShokoGroups')}>
      <Alert kind={kinds.INFO}>{translate('ShokoGroupsInfo')}</Alert>

      <FormRow>
        <FormLabel>{translate('ShokoGroupsMode')}</FormLabel>
        <FormInputHelpText text={translate('ShokoGroupsModeHelpText')} />
        <FormInput
          type={inputTypes.SELECT}
          name="groupSync"
          values={modeOptions}
          onChange={handleModeChange}
          {...settings.groupSync}
        />
      </FormRow>

      <FormRow>
        <FormLabel>{translate('NameGroupsAfterFranchises')}</FormLabel>
        <FormInput
          type={inputTypes.CHECK}
          name="nameGroupsAfterFranchises"
          helpText={translate('NameGroupsAfterFranchisesHelpText')}
          onChange={handleCheck}
          {...settings.nameGroupsAfterFranchises}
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

        <SpinnerButton
          isSpinning={false}
          isDisabled={mode === 'off'}
          onPress={handlePreview}
        >
          {translate('ShokoGroupsPreview')}
        </SpinnerButton>

        <SpinnerButton
          kind={kinds.WARNING}
          isSpinning={isSyncing}
          isDisabled={savedMode === 'off' || hasChanges}
          onPress={handleSync}
        >
          {translate('ShokoGroupsSyncNow')}
        </SpinnerButton>
      </div>

      {previewKey > 0 ? <GroupsPreview key={previewKey} mode={mode} /> : null}

      {!previewKey && lastSync?.message && !isSyncing ? (
        <Alert
          className={styles.groupsResult}
          kind={lastSync.status === 'failed' ? kinds.DANGER : kinds.SUCCESS}
        >
          {lastSync.message}
        </Alert>
      ) : null}
    </FieldSet>
  );
}

export default ShokoGroups;
