// Sonoko: a file in the dump folder or the duplicates folder.
import React, { useCallback, useState } from 'react';
import ChooseEpisodeModal from 'Activity/Links/ChooseEpisodeModal';
import { episodeText } from 'Activity/Links/links';
import { errorText } from 'Activity/WrongAudio/WrongAudio';
import Alert from 'Components/Alert';
import CheckInput from 'Components/Form/CheckInput';
import Label, { LabelProps } from 'Components/Label';
import SpinnerIconButton from 'Components/Link/SpinnerIconButton';
import RelativeDateCell from 'Components/Table/Cells/RelativeDateCell';
import TableRowCell from 'Components/Table/Cells/TableRowCell';
import TableRow from 'Components/Table/TableRow';
import { icons, kinds } from 'Helpers/Props';
import { CheckInputChanged } from 'typings/inputs';
import formatBytes from 'Utilities/Number/formatBytes';
import translate from 'Utilities/String/translate';
import UndoChangeButton from './UndoChangeButton';
import {
  canRestore,
  CheckResult,
  DumpFile,
  useEditDumpFile,
  useRestoreFiles,
  useStartCheck,
} from './useDumpFolder';
import styles from './DumpFolder.module.css';

export const RESULTS: Record<
  CheckResult | 'unchecked',
  [string, LabelProps['kind']]
> = {
  unchecked: ['NotChecked', kinds.DEFAULT],
  wanted: ['Wanted', kinds.SUCCESS],
  missing: ['MissingNotMonitored', kinds.INFO],
  afterLinkFix: ['WantedAfterLinkFix', kinds.WARNING],
  downloading: ['Downloading', kinds.INFO],
  needsReview: ['NeedsReview', kinds.WARNING],
  inLibrary: ['InLibrary', kinds.DEFAULT],
  unidentified: ['Unidentified', kinds.DEFAULT],
};

interface DumpFileRowProps {
  file: DumpFile;
  isSelected: boolean;
  /** Say which folder: the rows come from both. */
  showFolder?: boolean;
  onSelectedChange: (id: number, isSelected: boolean) => void;
  onRestore: (files: DumpFile[]) => void;
}

function DumpFileRow({
  file,
  isSelected,
  showFolder,
  onSelectedChange,
  onRestore,
}: DumpFileRowProps) {
  const [isChooseOpen, setIsChooseOpen] = useState(false);
  const check = useStartCheck();
  const edit = useEditDumpFile(file.id);
  const retry = useRestoreFiles();
  const { mutate: sendCheck } = check;
  const { mutate: sendEdit } = edit;
  const { mutate: sendRetry } = retry;
  const { change } = file;
  const isRestorable = canRestore(file);
  const [resultLabel, resultKind] = RESULTS[file.result ?? 'unchecked'];

  const handleSelectedChange = useCallback(
    ({ value }: CheckInputChanged) => onSelectedChange(file.id, !!value),
    [file.id, onSelectedChange]
  );
  const handleCheckPress = useCallback(
    () => sendCheck({ ids: [file.id] }),
    [file.id, sendCheck]
  );
  const handleRestorePress = useCallback(
    () => onRestore([file]),
    [file, onRestore]
  );
  const handleChoosePress = useCallback(() => setIsChooseOpen(true), []);
  const handleChooseClose = useCallback(() => setIsChooseOpen(false), []);
  const handleChoose = useCallback(
    (eid: number) =>
      sendEdit({ eid }, { onSuccess: () => setIsChooseOpen(false) }),
    [sendEdit]
  );
  const handleIgnorePress = useCallback(
    () => sendEdit({ ignored: !file.ignored }),
    [file.ignored, sendEdit]
  );
  const handleHoldPress = useCallback(
    () => sendEdit({ searchHeld: false }),
    [sendEdit]
  );
  const handleRetryPress = useCallback(() => {
    if (change) {
      sendRetry({ retry: [change.id] });
    }
  }, [change, sendRetry]);

  const problem =
    errorText(check.error) || errorText(edit.error) || errorText(retry.error);

  return (
    <TableRow className={file.ignored ? styles.ignored : undefined}>
      <TableRowCell className={styles.select}>
        {isRestorable ? (
          <CheckInput
            name={`select-${file.id}`}
            ariaLabel={translate('SelectRow')}
            value={isSelected}
            onChange={handleSelectedChange}
          />
        ) : null}
      </TableRowCell>
      <TableRowCell>
        <div className={styles.hint}>
          {file.seriesTitle ?? translate('UnknownSeries')}
        </div>
        <div className={styles.name} title={file.path}>
          {file.name}
        </div>
        {showFolder ? (
          <Label outline={true} dot={false}>
            {file.folder === 'dump'
              ? translate('DumpFolder')
              : translate('DuplicatesFolder')}
          </Label>
        ) : null}
        {file.beingWritten ? (
          <Label kind={kinds.INFO}>{translate('StillBeingWritten')}</Label>
        ) : null}
        {file.searchHeld ? (
          <Label kind={kinds.INFO}>{translate('SearchHeld')}</Label>
        ) : null}
        {file.audioWarning ? (
          <Label kind={kinds.WARNING} title={file.audioWarning}>
            {translate('WrongAudio')}
          </Label>
        ) : null}
        {problem && !isChooseOpen ? (
          <Alert kind={kinds.DANGER}>{problem}</Alert>
        ) : null}
      </TableRowCell>
      <TableRowCell>
        {change ? (
          <>
            <Label kind={change.error ? kinds.WARNING : kinds.INFO}>
              {change.state === 'waiting'
                ? translate('WaitingForShoko')
                : translate('BringingBack')}
            </Label>{' '}
            {change.error}
          </>
        ) : (
          <>
            <Label kind={resultKind}>{translate(resultLabel)}</Label>
            {file.best && file.group ? (
              <Label kind={kinds.SUCCESS}>{translate('KeepBest')}</Label>
            ) : null}{' '}
            {episodeText(file.episode)}
            {file.reason ? (
              <div className={styles.hint}>{file.reason}</div>
            ) : null}
          </>
        )}
      </TableRowCell>
      <TableRowCell>
        {file.quality}
        {file.version > 1 ? ` v${file.version}` : ''}
      </TableRowCell>
      <TableRowCell className={styles.noWrap}>
        {formatBytes(file.size)}
      </TableRowCell>
      <RelativeDateCell date={file.added} />
      <RelativeDateCell date={file.result ? file.checkedAt : undefined} />
      <TableRowCell className={styles.actions}>
        {change ? (
          <>
            {change.state === 'waiting' ? (
              <SpinnerIconButton
                name={icons.REFRESH}
                title={translate('WaitAgain')}
                isSpinning={retry.isPending}
                onPress={handleRetryPress}
              />
            ) : null}
            {change.error ? (
              <UndoChangeButton
                changeId={change.id}
                message={translate('UndoRestoreMessage', { name: file.name })}
              />
            ) : null}
          </>
        ) : (
          <>
            <SpinnerIconButton
              name={icons.SEARCH}
              title={translate('CheckFile')}
              isSpinning={check.isPending}
              onPress={handleCheckPress}
            />
            <SpinnerIconButton
              name={icons.INTERACTIVE_IMPORT}
              title={
                file.folder === 'dump'
                  ? translate('Import')
                  : translate('Restore')
              }
              isDisabled={!isRestorable}
              onPress={handleRestorePress}
            />
            <SpinnerIconButton
              name={icons.EDIT}
              title={translate('ChooseEpisode')}
              isSpinning={edit.isPending}
              onPress={handleChoosePress}
            />
            {file.searchHeld ? (
              <SpinnerIconButton
                name={icons.RSS}
                title={translate('ReleaseSearchHold')}
                isSpinning={edit.isPending}
                onPress={handleHoldPress}
              />
            ) : null}
            <SpinnerIconButton
              name={file.ignored ? icons.VIEW : icons.IGNORE}
              title={
                file.ignored
                  ? translate('StopIgnoring')
                  : translate('IgnoreFile')
              }
              isSpinning={edit.isPending}
              onPress={handleIgnorePress}
            />
          </>
        )}
        <ChooseEpisodeModal
          isOpen={isChooseOpen}
          fileName={file.name}
          seriesId={file.seriesId}
          eid={file.episode?.eid}
          confirmLabel={translate('ChooseEpisode')}
          isSaving={edit.isPending}
          error={errorText(edit.error)}
          onChoose={handleChoose}
          onModalClose={handleChooseClose}
        />
      </TableRowCell>
    </TableRow>
  );
}

export default DumpFileRow;
