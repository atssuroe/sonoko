// Sonoko: the Duplicates page. Each episode Shoko holds in two or more files, with the file to keep by quality,
// version and size marked. Deleting goes through Shoko, one file at a time; moving puts the file in the duplicates
// folder for checking (automatic only when Settings > Download Clients says so). An episode with a file whose link is in
// doubt keeps all its files until the Wrong Links tab settles it.
import React, { useCallback, useState } from 'react';
import { Tab, TabList, TabPanel, Tabs } from 'react-tabs';
import { useSuspects } from 'Activity/Links/links';
import MoveAllButton from 'Activity/WrongAudio/MoveAllButton';
import { useMoveLocation } from 'Activity/WrongAudio/useWrongAudio';
import { errorText, outcomeText } from 'Activity/WrongAudio/WrongAudio';
import Alert from 'Components/Alert';
import Label from 'Components/Label';
import SpinnerIconButton from 'Components/Link/SpinnerIconButton';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import ConfirmModal from 'Components/Modal/ConfirmModal';
import PageContent from 'Components/Page/PageContent';
import PageContentBody from 'Components/Page/PageContentBody';
import PageHeading from 'Components/Page/PageHeading';
import TableRowCell from 'Components/Table/Cells/TableRowCell';
import Column from 'Components/Table/Column';
import Table from 'Components/Table/Table';
import TableBody from 'Components/Table/TableBody';
import TableRow from 'Components/Table/TableRow';
import { icons, kinds } from 'Helpers/Props';
import formatBytes from 'Utilities/Number/formatBytes';
import translate from 'Utilities/String/translate';
import {
  DuplicateEpisode,
  DuplicateFile,
  useDeleteLocation,
  useDuplicates,
} from './useDuplicates';
import WrongLinks from './WrongLinks';
import styles from './Duplicates.module.css';

const COLUMNS: Column[] = [
  { name: 'episode', label: () => translate('Episode'), isVisible: true },
  { name: 'path', label: () => translate('Path'), isVisible: true },
  { name: 'group', label: () => translate('ReleaseGroup'), isVisible: true },
  { name: 'quality', label: () => translate('Quality'), isVisible: true },
  { name: 'size', label: () => translate('Size'), isVisible: true },
  { name: 'actions', label: '', isVisible: true },
];

function FileRow({
  episode,
  file,
}: {
  episode: DuplicateEpisode;
  file: DuplicateFile;
}) {
  const [isConfirmOpen, setIsConfirmOpen] = useState(false);
  const [isMoveOpen, setIsMoveOpen] = useState(false);
  const { mutate, isPending, error } = useDeleteLocation(file.locationId ?? 0);
  const move = useMoveLocation('duplicates', file.locationId ?? 0);

  const handleMovePress = useCallback(() => setIsMoveOpen(true), []);
  const handleMoveCancel = useCallback(() => setIsMoveOpen(false), []);
  const handleMoveConfirm = useCallback(() => {
    setIsMoveOpen(false);
    move.mutate();
  }, [move]);

  const handleDeletePress = useCallback(() => setIsConfirmOpen(true), []);
  const handleCancel = useCallback(() => setIsConfirmOpen(false), []);
  const handleConfirm = useCallback(() => {
    setIsConfirmOpen(false);
    mutate();
  }, [mutate]);

  return (
    <TableRow>
      <TableRowCell>
        {episode.episodeNumber ?? ''} ({translate('AniDbEpisodeId')}{' '}
        {episode.eid})
      </TableRowCell>
      <TableRowCell>
        {file.path}
        {error ? (
          <Alert kind={kinds.DANGER}>
            {error.statusBody?.message ?? translate('DuplicateDeleteError')}
          </Alert>
        ) : null}
        {move.error ? (
          <Alert kind={kinds.DANGER}>{errorText(move.error)}</Alert>
        ) : null}
        {move.data ? (
          <Alert kind={kinds.SUCCESS}>{outcomeText(move.data)}</Alert>
        ) : null}
      </TableRowCell>
      <TableRowCell>{file.releaseGroup ?? ''}</TableRowCell>
      <TableRowCell>
        {file.quality}
        {file.version > 1 ? ` v${file.version}` : ''}{' '}
        {file.keep ? (
          <Label kind={kinds.SUCCESS}>{translate('KeepBest')}</Label>
        ) : null}
        {file.copy ? <Label>{translate('IdenticalCopy')}</Label> : null}
        {file.suspect ? (
          <Label kind={kinds.WARNING}>{translate('CheckLink')}</Label>
        ) : null}
      </TableRowCell>
      <TableRowCell>{formatBytes(file.size)}</TableRowCell>
      <TableRowCell>
        <SpinnerIconButton
          name={icons.MOVE}
          title={
            episode.checkLink
              ? translate('CheckLinkFirst')
              : translate('MoveToDuplicatesFolder')
          }
          isSpinning={move.isPending}
          isDisabled={!file.locationId || episode.checkLink}
          onPress={handleMovePress}
        />
        <ConfirmModal
          isOpen={isMoveOpen}
          kind={kinds.PRIMARY}
          title={translate('MoveToDuplicatesFolder')}
          message={translate('MoveFileMessage', { path: file.path })}
          confirmLabel={translate('Move')}
          onConfirm={handleMoveConfirm}
          onCancel={handleMoveCancel}
        />
        <SpinnerIconButton
          name={icons.DELETE}
          title={
            episode.checkLink
              ? translate('CheckLinkFirst')
              : translate('DeleteThroughShoko')
          }
          isSpinning={isPending}
          isDisabled={!file.locationId || episode.checkLink}
          onPress={handleDeletePress}
        />
        <ConfirmModal
          isOpen={isConfirmOpen}
          kind={kinds.DANGER}
          title={translate('DeleteThroughShoko')}
          message={translate('DeleteDuplicateMessage', { path: file.path })}
          confirmLabel={translate('Delete')}
          onConfirm={handleConfirm}
          onCancel={handleCancel}
        />
      </TableRowCell>
    </TableRow>
  );
}

function InLibrary() {
  const { data, isFetching, isFetched, error } = useDuplicates();

  return (
    <>
      {isFetching && !isFetched ? <LoadingIndicator /> : null}

      {error ? (
        <Alert kind={kinds.DANGER}>{translate('DuplicatesLoadError')}</Alert>
      ) : null}

      {isFetched && !error && !data?.length ? (
        <Alert kind={kinds.INFO}>{translate('NoDuplicates')}</Alert>
      ) : null}

      {data?.length ? (
        <>
          <Alert kind={kinds.INFO}>{translate('DuplicatesHelpText')}</Alert>
          <MoveAllButton
            commandName="MoveDuplicates"
            folderSetting="duplicatesFolder"
            folderLabel={translate('DuplicatesFolder')}
            hintKey="MoveAllDuplicatesInto"
            message={translate('MoveAllDuplicatesMessage')}
          />
          <Table columns={COLUMNS}>
            <TableBody>
              {data.flatMap((episode) =>
                episode.files.map((file) => (
                  <FileRow
                    key={`${episode.eid}-${
                      file.locationId ?? file.shokoFileId
                    }`}
                    episode={episode}
                    file={file}
                  />
                ))
              )}
            </TableBody>
          </Table>
        </>
      ) : null}
    </>
  );
}

function Duplicates() {
  const { data: suspects } = useSuspects();

  return (
    <PageContent title={translate('Duplicates')}>
      <PageContentBody>
        <PageHeading
          scope={translate('Activity')}
          title={translate('Duplicates')}
        />

        <Tabs>
          <TabList className={styles.tabList}>
            <Tab className={styles.tab} selectedClassName={styles.selectedTab}>
              {translate('InLibrary')}
            </Tab>
            <Tab className={styles.tab} selectedClassName={styles.selectedTab}>
              {suspects?.records.length
                ? translate('WrongLinksCount', {
                    count: suspects.records.length,
                  })
                : translate('WrongLinks')}
            </Tab>
          </TabList>

          <TabPanel>
            <InLibrary />
          </TabPanel>

          <TabPanel>
            <WrongLinks />
          </TabPanel>
        </Tabs>
      </PageContentBody>
    </PageContent>
  );
}

export default Duplicates;
