// Sonoko: the Wrong Links tab. Files that share an episode with another but seem to hold a different one, by the
// numbering of the files beside them and the titles in their names. Fix corrects the link in Shoko; nothing moves.
import React, { useCallback, useState } from 'react';
import ChooseEpisodeModal from 'Activity/Links/ChooseEpisodeModal';
import {
  episodeText,
  Suspect,
  useFixLink,
  useMarkLink,
  useSuspects,
} from 'Activity/Links/links';
import { errorText } from 'Activity/WrongAudio/WrongAudio';
import Alert from 'Components/Alert';
import Label from 'Components/Label';
import SpinnerIconButton from 'Components/Link/SpinnerIconButton';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import ConfirmModal from 'Components/Modal/ConfirmModal';
import TableRowCell from 'Components/Table/Cells/TableRowCell';
import Column from 'Components/Table/Column';
import Table from 'Components/Table/Table';
import TableBody from 'Components/Table/TableBody';
import TableRow from 'Components/Table/TableRow';
import { icons, kinds } from 'Helpers/Props';
import translate from 'Utilities/String/translate';
import styles from './Duplicates.module.css';

const COLUMNS: Column[] = [
  { name: 'file', label: () => translate('File'), isVisible: true },
  {
    name: 'current',
    label: () => translate('CurrentEpisode'),
    isVisible: true,
  },
  {
    name: 'proposed',
    label: () => translate('ProposedEpisode'),
    isVisible: true,
  },
  { name: 'reason', label: () => translate('Reason'), isVisible: true },
  { name: 'actions', label: '', isVisible: true },
];

function SuspectRow({ file, isMarked }: { file: Suspect; isMarked?: boolean }) {
  const [isFixOpen, setIsFixOpen] = useState(false);
  const [isChooseOpen, setIsChooseOpen] = useState(false);
  const fix = useFixLink(file.fileId);
  const mark = useMarkLink(file.fileId);
  const { mutate: sendFix } = fix;
  const { mutate: sendMark } = mark;

  const handleFixPress = useCallback(() => setIsFixOpen(true), []);
  const handleFixCancel = useCallback(() => setIsFixOpen(false), []);
  const handleChoosePress = useCallback(() => setIsChooseOpen(true), []);
  const handleChooseClose = useCallback(() => setIsChooseOpen(false), []);

  const handleChoose = useCallback(
    (eid: number) => {
      setIsFixOpen(false);
      sendFix(
        {
          eid,
          currentEid: file.episode.eid,
          size: file.size,
          ed2k: file.ed2k,
        },
        { onSuccess: () => setIsChooseOpen(false) }
      );
    },
    [file, sendFix]
  );

  const handleFixConfirm = useCallback(() => {
    if (file.proposed) {
      handleChoose(file.proposed.eid);
    }
  }, [file, handleChoose]);

  const handleMarkPress = useCallback(
    () => sendMark({ correct: !isMarked }),
    [isMarked, sendMark]
  );

  const problem = errorText(fix.error) || errorText(mark.error);

  return (
    <TableRow>
      <TableRowCell>
        <div className={styles.series}>{file.seriesTitle}</div>
        <div className={styles.path} title={file.path}>
          {file.name}
        </div>
        {problem && !isChooseOpen ? (
          <Alert kind={kinds.DANGER}>{problem}</Alert>
        ) : null}
      </TableRowCell>
      <TableRowCell>{episodeText(file.episode)}</TableRowCell>
      <TableRowCell>{episodeText(file.proposed)}</TableRowCell>
      <TableRowCell>
        {isMarked ? (
          <Label kind={kinds.SUCCESS}>{translate('MarkedCorrect')}</Label>
        ) : (
          <Label
            kind={file.confidence === 'high' ? kinds.DANGER : kinds.WARNING}
          >
            {file.confidence === 'high'
              ? translate('WrongLinkHigh')
              : translate('NeedsReview')}
          </Label>
        )}{' '}
        {file.reason}
        {file.outcome === 'mislinkSpare'
          ? ` ${translate('FixMakesSpare')}`
          : ''}
      </TableRowCell>
      <TableRowCell className={styles.actions}>
        {isMarked ? null : (
          <>
            <SpinnerIconButton
              name={icons.SHARED}
              title={translate('FixLink')}
              isDisabled={!file.proposed}
              isSpinning={fix.isPending}
              onPress={handleFixPress}
            />
            <SpinnerIconButton
              name={icons.EDIT}
              title={translate('ChooseEpisode')}
              isSpinning={fix.isPending}
              onPress={handleChoosePress}
            />
          </>
        )}
        <SpinnerIconButton
          name={isMarked ? icons.RESTART : icons.CHECK}
          title={
            isMarked
              ? translate('ClearCorrectMark')
              : translate('LinkIsCorrect')
          }
          isSpinning={mark.isPending}
          onPress={handleMarkPress}
        />
        <ConfirmModal
          isOpen={isFixOpen}
          kind={kinds.PRIMARY}
          title={translate('FixLink')}
          message={translate('FixLinkMessage', {
            name: file.name,
            current: episodeText(file.episode),
            proposed: episodeText(file.proposed),
          })}
          confirmLabel={translate('FixLink')}
          onConfirm={handleFixConfirm}
          onCancel={handleFixCancel}
        />
        <ChooseEpisodeModal
          isOpen={isChooseOpen}
          fileName={file.name}
          seriesId={file.seriesId}
          eid={file.proposed?.eid}
          confirmLabel={translate('FixLink')}
          isSaving={fix.isPending}
          error={errorText(fix.error)}
          onChoose={handleChoose}
          onModalClose={handleChooseClose}
        />
      </TableRowCell>
    </TableRow>
  );
}

function WrongLinks() {
  const { data, isFetching, isFetched, error } = useSuspects();

  return (
    <>
      {isFetching && !isFetched ? <LoadingIndicator /> : null}

      {error ? (
        <Alert kind={kinds.DANGER}>
          {errorText(error) || translate('WrongLinksLoadError')}
        </Alert>
      ) : null}

      {data ? (
        <>
          <Alert kind={kinds.INFO}>
            {data.records.length
              ? translate('WrongLinksHelpText')
              : translate('NoWrongLinks')}{' '}
            {translate('WrongLinksCounts', {
              whole: data.counts.wholeEpisodes,
              linked: data.counts.linkedEpisodes,
            })}
          </Alert>

          {data.records.length || data.marked.length ? (
            <Table columns={COLUMNS}>
              <TableBody>
                {data.records.map((file) => (
                  <SuspectRow key={file.fileId} file={file} />
                ))}
                {data.marked.map((file) => (
                  <SuspectRow key={file.fileId} file={file} isMarked={true} />
                ))}
              </TableBody>
            </Table>
          ) : null}
        </>
      ) : null}
    </>
  );
}

export default WrongLinks;
