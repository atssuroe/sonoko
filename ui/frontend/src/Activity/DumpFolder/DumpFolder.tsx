// Sonoko: Activity > Dump Folder. The files outside the library that Sonoko knows of: downloads set aside in the dump folder
// and extra copies in the duplicates folder. Checking compares them with the episodes the library misses and changes
// nothing; Restore and Import bring a file back and link it to its episode.
import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { useSearchParams } from 'react-router-dom';
import { errorText } from 'Activity/WrongAudio/WrongAudio';
import { useCommands } from 'Commands/useCommands';
import Alert from 'Components/Alert';
import SelectInput from 'Components/Form/SelectInput';
import Button from 'Components/Link/Button';
import Link from 'Components/Link/Link';
import SpinnerButton from 'Components/Link/SpinnerButton';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import PageContent from 'Components/Page/PageContent';
import PageContentBody from 'Components/Page/PageContentBody';
import PageHeading from 'Components/Page/PageHeading';
import Column from 'Components/Table/Column';
import Table from 'Components/Table/Table';
import TableBody from 'Components/Table/TableBody';
import { kinds } from 'Helpers/Props';
import { useSingleSeries } from 'Series/useSeries';
import { InputChanged } from 'typings/inputs';
import formatBytes from 'Utilities/Number/formatBytes';
import translate from 'Utilities/String/translate';
import DumpFileRow, { RESULTS } from './DumpFileRow';
import RestoreModal from './RestoreModal';
import {
  canRestore,
  CheckScope,
  DumpFile,
  FolderKind,
  FolderState,
  useDumpFolder,
  useStartCheck,
  useStopCheck,
} from './useDumpFolder';
import styles from './DumpFolder.module.css';

const COLUMNS: Column[] = [
  { name: 'select', label: '', isVisible: true },
  { name: 'file', label: () => translate('File'), isVisible: true },
  { name: 'result', label: () => translate('Result'), isVisible: true },
  { name: 'quality', label: () => translate('Quality'), isVisible: true },
  { name: 'size', label: () => translate('Size'), isVisible: true },
  { name: 'added', label: () => translate('Added'), isVisible: true },
  { name: 'checked', label: () => translate('Checked'), isVisible: true },
  { name: 'actions', label: '', isVisible: true },
];

const NO_FILES: DumpFile[] = [];

/** By series, then episode, so the files of one episode are together. */
function byEpisode(a: DumpFile, b: DumpFile) {
  return (
    (a.seriesTitle ?? '').localeCompare(b.seriesTitle ?? '') ||
    (a.episode?.aid ?? 0) - (b.episode?.aid ?? 0) ||
    (a.episode?.number ?? 0) - (b.episode?.number ?? 0) ||
    a.name.localeCompare(b.name)
  );
}

interface SectionProps {
  title: string;
  /** Not for the files of both folders. */
  folder?: FolderState;
  rows: DumpFile[];
  selected: Set<number>;
  onSelectedChange: (id: number, isSelected: boolean) => void;
  onRestore: (files: DumpFile[]) => void;
}

function Section({
  title,
  folder,
  rows,
  selected,
  onSelectedChange,
  onRestore,
}: SectionProps) {
  return (
    <>
      <div className={styles.heading}>
        <h2>{title}</h2>
        {folder?.state === 'ok' ? (
          <span className={styles.hint}>
            {translate('FolderTotals', {
              count: folder.count,
              size: formatBytes(folder.size),
            })}{' '}
            · {folder.path}
          </span>
        ) : null}
      </div>

      {folder && folder.state !== 'ok' ? (
        <Alert kind={folder.state === 'unset' ? kinds.INFO : kinds.WARNING}>
          {folder.state === 'unset'
            ? translate('FolderNotSet')
            : translate('FolderMissing', { path: folder.path ?? '' })}{' '}
          <Link to="/settings/downloadclients">
            {translate('Settings')} &gt; {translate('DownloadClients')}
          </Link>
        </Alert>
      ) : null}

      {folder?.state === 'ok' && !rows.length ? (
        <Alert kind={kinds.INFO}>
          {folder.count
            ? translate('NoFilesForFilter')
            : translate('FolderEmpty')}
        </Alert>
      ) : null}

      {rows.length ? (
        <Table columns={COLUMNS}>
          <TableBody>
            {rows.map((file) => (
              <DumpFileRow
                key={file.id}
                file={file}
                isSelected={selected.has(file.id)}
                showFolder={!folder}
                onSelectedChange={onSelectedChange}
                onRestore={onRestore}
              />
            ))}
          </TableBody>
        </Table>
      ) : null}
    </>
  );
}

function DumpFolder() {
  const [params] = useSearchParams();
  const seriesId = Number(params.get('seriesId')) || undefined;
  const series = useSingleSeries(seriesId);
  const { data, isFetched, error } = useDumpFolder(seriesId);
  const start = useStartCheck();
  const stop = useStopCheck();
  const { mutate: sendStart } = start;
  const { mutate: sendStop } = stop;
  const { data: commands } = useCommands();
  const [jobId, setJobId] = useState<number>();
  const [finishedId, setFinishedId] = useState<number>();
  const [result, setResult] = useState('all');
  const [folder, setFolder] = useState('all');
  const [selected, setSelected] = useState<Set<number>>(() => new Set());
  const [restoring, setRestoring] = useState<DumpFile[]>(NO_FILES);

  const records = data?.records ?? NO_FILES;
  const job = commands.find((command) => command.id === jobId);
  const isJobDone = job?.status === 'completed' || job?.status === 'failed';
  const isChecking = !!data?.check || start.isPending;

  // After a check: show what can come back, with the best file of each episode selected.
  useEffect(() => {
    if (!isJobDone || !jobId || finishedId === jobId || data?.check) {
      return;
    }

    setFinishedId(jobId);

    if (job?.status === 'completed') {
      setResult('wanted');
      setSelected(
        new Set(
          records
            .filter((file) => file.best && file.result === 'wanted')
            .map((file) => file.id)
        )
      );
    }
  }, [isJobDone, jobId, finishedId, job, records, data?.check]);

  const handleCheck = useCallback(
    (scope: CheckScope) =>
      sendStart(scope, { onSuccess: ({ id }) => setJobId(id) }),
    [sendStart]
  );
  const handleCheckDuplicates = useCallback(
    () => handleCheck({ folder: 'duplicates' }),
    [handleCheck]
  );
  const handleCheckDump = useCallback(
    () => handleCheck({ folder: 'dump' }),
    [handleCheck]
  );
  const handleCheckSeries = useCallback(
    () => handleCheck({ seriesId }),
    [handleCheck, seriesId]
  );
  const handleStopPress = useCallback(() => sendStop(), [sendStop]);
  const handleResultChange = useCallback(
    ({ value }: InputChanged<string>) => setResult(value),
    []
  );
  const handleFolderChange = useCallback(
    ({ value }: InputChanged<string>) => setFolder(value),
    []
  );
  const handleSelectedChange = useCallback(
    (id: number, isSelected: boolean) => {
      setSelected((current) => {
        const next = new Set(current);

        if (isSelected) {
          next.add(id);
        } else {
          next.delete(id);
        }

        return next;
      });
    },
    []
  );

  const shown = useMemo(
    () =>
      records
        .filter(
          (file) =>
            (folder === 'all' || file.folder === folder) &&
            (result === 'all' ||
              (result === 'ignored'
                ? file.ignored
                : !file.ignored && (file.result ?? 'unchecked') === result) ||
              // On its way, whatever it was.
              !!file.change)
        )
        .sort(byEpisode),
    [records, folder, result]
  );

  // Several files that could fill one episode: together, whichever folder they are in.
  const several = useMemo(() => {
    const counts = new Map<number, number>();

    for (const file of shown) {
      if (file.group && canRestore(file)) {
        counts.set(file.group, (counts.get(file.group) ?? 0) + 1);
      }
    }

    return shown.filter(
      (file) =>
        file.group && canRestore(file) && (counts.get(file.group) ?? 0) > 1
    );
  }, [shown]);

  const chosen = shown.filter(
    (file) => selected.has(file.id) && canRestore(file)
  );

  const handleRestoreSelected = useCallback(
    () => setRestoring(chosen),
    [chosen]
  );
  const handleRestoreClose = useCallback(() => {
    setRestoring(NO_FILES);
    setSelected(new Set());
  }, []);

  const resultOptions = [
    { key: 'all', value: translate('AllResults') },
    ...Object.entries(RESULTS).map(([key, [label]]) => ({
      key,
      value: translate(label),
    })),
    { key: 'ignored', value: translate('Ignored') },
  ];
  const folderOptions = [
    { key: 'all', value: translate('BothFolders') },
    { key: 'dump', value: translate('DumpFolder') },
    { key: 'duplicates', value: translate('DuplicatesFolder') },
  ];

  const section = (kind: FolderKind, title: string) =>
    data && folder !== (kind === 'dump' ? 'duplicates' : 'dump') ? (
      <Section
        title={title}
        folder={data.folders[kind]}
        rows={shown.filter(
          (file) => file.folder === kind && !several.includes(file)
        )}
        selected={selected}
        onSelectedChange={handleSelectedChange}
        onRestore={setRestoring}
      />
    ) : null;

  return (
    <PageContent title={translate('DumpFolder')}>
      <PageContentBody>
        <PageHeading
          scope={translate('Activity')}
          title={translate('DumpFolder')}
          subtitle={
            series
              ? translate('DumpFolderOneSeries', { title: series.title })
              : translate('DumpFolderHelpText')
          }
        />

        <div className={styles.bar}>
          {seriesId ? (
            <>
              <SpinnerButton
                kind={kinds.PRIMARY}
                isSpinning={isChecking}
                onPress={handleCheckSeries}
              >
                {translate('CheckThisSeries')}
              </SpinnerButton>
              <Link to="/activity/dumpfolder">{translate('ShowAllFiles')}</Link>
            </>
          ) : (
            <>
              <SpinnerButton
                kind={kinds.PRIMARY}
                isSpinning={isChecking}
                isDisabled={data?.folders.duplicates.state !== 'ok'}
                onPress={handleCheckDuplicates}
              >
                {translate('CheckDuplicatesFolder')}
              </SpinnerButton>
              <SpinnerButton
                kind={kinds.PRIMARY}
                isSpinning={isChecking}
                isDisabled={data?.folders.dump.state !== 'ok'}
                onPress={handleCheckDump}
              >
                {translate('CheckDumpFolder')}
              </SpinnerButton>
            </>
          )}

          <Button isDisabled={!chosen.length} onPress={handleRestoreSelected}>
            {translate('RestoreSelected', { count: chosen.length })}
          </Button>

          <div className={styles.filter}>
            <SelectInput
              name="result"
              value={result}
              values={resultOptions}
              onChange={handleResultChange}
            />
          </div>
          <div className={styles.filter}>
            <SelectInput
              name="folder"
              value={folder}
              values={folderOptions}
              onChange={handleFolderChange}
            />
          </div>
        </div>

        {data?.check ? (
          <Alert kind={kinds.INFO}>
            {translate('CheckProgress', {
              done: data.check.done,
              total: data.check.total,
            })}{' '}
            {data.check.file}{' '}
            <Link onPress={handleStopPress}>{translate('StopCheck')}</Link>
          </Alert>
        ) : null}

        {!data?.check && isJobDone ? (
          <Alert kind={job?.status === 'failed' ? kinds.DANGER : kinds.SUCCESS}>
            {job?.message}
          </Alert>
        ) : null}

        {start.error ? (
          <Alert kind={kinds.DANGER}>{errorText(start.error)}</Alert>
        ) : null}

        {isFetched ? null : <LoadingIndicator />}

        {error ? (
          <Alert kind={kinds.DANGER}>
            {errorText(error) || translate('DumpFolderLoadError')}
          </Alert>
        ) : null}

        {several.length ? (
          <Section
            title={translate('SeveralFilesForOneEpisode')}
            rows={several}
            selected={selected}
            onSelectedChange={handleSelectedChange}
            onRestore={setRestoring}
          />
        ) : null}

        {section('dump', translate('DumpFolder'))}
        {section('duplicates', translate('DuplicatesFolder'))}

        <RestoreModal files={restoring} onModalClose={handleRestoreClose} />
      </PageContentBody>
    </PageContent>
  );
}

export default DumpFolder;
