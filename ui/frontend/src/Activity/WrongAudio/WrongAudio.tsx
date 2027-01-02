// Sonoko: Activity > Wrong Audio. Library files whose audio tracks (from Shoko's media info) lack the language their
// franchise's audio rule wants. Each can be kept, moved into the wrong-audio folder for checking, or deleted through
// Shoko. A hardlink of a torrent still seeding is only unlinked from the library.
import React, { useCallback, useState } from 'react';
import Alert from 'Components/Alert';
import Label from 'Components/Label';
import Link from 'Components/Link/Link';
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
import { ApiError } from 'Utilities/Fetch/fetchJson';
import formatBytes from 'Utilities/Number/formatBytes';
import translate from 'Utilities/String/translate';
import MoveAllButton from './MoveAllButton';
import {
  MoveOutcome,
  useDeleteWrongAudio,
  useKeepFile,
  useMoveLocation,
  useWrongAudio,
  WrongAudioFile,
} from './useWrongAudio';

const COLUMNS: Column[] = [
  { name: 'series', label: () => translate('Series'), isVisible: true },
  { name: 'path', label: () => translate('Path'), isVisible: true },
  { name: 'audio', label: () => translate('AudioTracks'), isVisible: true },
  { name: 'wanted', label: () => translate('Wanted'), isVisible: true },
  { name: 'size', label: () => translate('Size'), isVisible: true },
  { name: 'actions', label: '', isVisible: true },
];

function wantedLabel(wanted: string) {
  if (wanted === 'english') {
    return translate('English');
  }

  return wanted === 'japanese' ? translate('Japanese') : wanted;
}

export function errorText(error: ApiError | null) {
  const body = error?.statusBody as { message?: string } | undefined;

  return body?.message ?? error?.message ?? '';
}

export function outcomeText(outcome: MoveOutcome | undefined) {
  if (!outcome) {
    return '';
  }

  if (outcome.moved) {
    return translate('FileMovedTo', { path: outcome.path ?? '' });
  }

  return outcome.orphaned
    ? translate('HardlinkRemovedOrphaned')
    : translate('HardlinkRemoved');
}

function FileRow({ file }: { file: WrongAudioFile }) {
  const [confirm, setConfirm] = useState<'delete' | 'move' | null>(null);
  const keep = useKeepFile(file.shokoFileId);
  const remove = useDeleteWrongAudio(file.locationId);
  const move = useMoveLocation('wrongaudio', file.locationId);
  const error = keep.error ?? remove.error ?? move.error;

  const handleKeepPress = useCallback(() => {
    keep.mutate({ kept: true });
  }, [keep]);

  const handleMovePress = useCallback(() => setConfirm('move'), []);
  const handleDeletePress = useCallback(() => setConfirm('delete'), []);
  const handleCancel = useCallback(() => setConfirm(null), []);

  const handleConfirm = useCallback(() => {
    if (confirm === 'delete') {
      remove.mutate();
    } else {
      move.mutate();
    }

    setConfirm(null);
  }, [confirm, remove, move]);

  return (
    <TableRow>
      <TableRowCell>
        <Link to={`/series/${file.seriesId}`}>{file.seriesTitle}</Link>
      </TableRowCell>
      <TableRowCell>
        {file.path}
        {error ? <Alert kind={kinds.DANGER}>{errorText(error)}</Alert> : null}
      </TableRowCell>
      <TableRowCell>
        {file.audioTracks.map((track) => (
          <Label key={track} kind={kinds.DEFAULT}>
            {track}
          </Label>
        ))}
      </TableRowCell>
      <TableRowCell>{wantedLabel(file.wanted)}</TableRowCell>
      <TableRowCell>{formatBytes(file.size)}</TableRowCell>
      <TableRowCell>
        <SpinnerIconButton
          name={icons.CHECK}
          title={translate('KeepFile')}
          isSpinning={keep.isPending}
          onPress={handleKeepPress}
        />
        <SpinnerIconButton
          name={icons.MOVE}
          title={translate('MoveToWrongAudioFolder')}
          isSpinning={move.isPending}
          onPress={handleMovePress}
        />
        <SpinnerIconButton
          name={icons.DELETE}
          title={translate('DeleteThroughShoko')}
          isSpinning={remove.isPending}
          onPress={handleDeletePress}
        />
        <ConfirmModal
          isOpen={confirm !== null}
          kind={confirm === 'delete' ? kinds.DANGER : kinds.PRIMARY}
          title={
            confirm === 'delete'
              ? translate('DeleteThroughShoko')
              : translate('MoveToWrongAudioFolder')
          }
          message={
            confirm === 'delete'
              ? translate('DeleteDuplicateMessage', { path: file.path })
              : translate('MoveFileMessage', { path: file.path })
          }
          confirmLabel={
            confirm === 'delete' ? translate('Delete') : translate('Move')
          }
          onConfirm={handleConfirm}
          onCancel={handleCancel}
        />
      </TableRowCell>
    </TableRow>
  );
}

function WrongAudio() {
  const { data, isFetching, isFetched, error } = useWrongAudio();

  return (
    <PageContent title={translate('WrongAudio')}>
      <PageContentBody>
        <PageHeading
          scope={translate('Activity')}
          title={translate('WrongAudio')}
        />

        {isFetching && !isFetched ? <LoadingIndicator /> : null}

        {error ? (
          <Alert kind={kinds.DANGER}>{translate('WrongAudioLoadError')}</Alert>
        ) : null}

        {isFetched && !error && !data?.length ? (
          <Alert kind={kinds.INFO}>{translate('NoWrongAudio')}</Alert>
        ) : null}

        {data?.length ? (
          <>
            <Alert kind={kinds.INFO}>{translate('WrongAudioHelpText')}</Alert>
            <MoveAllButton
              commandName="MoveWrongAudio"
              folderSetting="wrongAudioFolder"
              folderLabel={translate('WrongAudioFolder')}
              hintKey="MoveAllInto"
              message={translate('MoveAllWrongAudioMessage', {
                count: data.length,
              })}
            />
            <Table columns={COLUMNS}>
              <TableBody>
                {data.map((file) => (
                  <FileRow key={file.locationId} file={file} />
                ))}
              </TableBody>
            </Table>
          </>
        ) : null}
      </PageContentBody>
    </PageContent>
  );
}

export default WrongAudio;
