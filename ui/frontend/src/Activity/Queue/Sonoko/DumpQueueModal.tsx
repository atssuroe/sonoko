// Sonoko: Send to Dump Folder. Shows what would move, what stays and why, before anything does; the sending then runs as
// a background job, and the window shows what came of it.
import React, { useCallback, useEffect, useState } from 'react';
import { useCommands } from 'Commands/useCommands';
import Alert from 'Components/Alert';
import CheckInput from 'Components/Form/CheckInput';
import Button from 'Components/Link/Button';
import SpinnerButton from 'Components/Link/SpinnerButton';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import Modal from 'Components/Modal/Modal';
import ModalBody from 'Components/Modal/ModalBody';
import ModalContent from 'Components/Modal/ModalContent';
import ModalFooter from 'Components/Modal/ModalFooter';
import ModalHeader from 'Components/Modal/ModalHeader';
import useApiMutation from 'Helpers/Hooks/useApiMutation';
import { kinds } from 'Helpers/Props';
import { CheckInputChanged } from 'typings/inputs';
import formatBytes from 'Utilities/Number/formatBytes';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import translate from 'Utilities/String/translate';
import { forceRefreshQueue } from '../queueRefresh';
import styles from './SonokoQueueModal.module.css';

interface DumpPlan {
  id: number;
  title: string;
  /** Why it stays as it is. */
  skip?: string;
  files: { name: string; size: number }[];
  /** Files that stay in the library: each the only copy of an episode. */
  kept: string[];
  size: number;
  keepsSeeding: boolean;
  stopsSeeding: boolean;
}

interface DumpPreview {
  items: DumpPlan[];
  size: number;
}

interface DumpBody {
  ids: number[];
  search?: boolean;
  blocklist?: boolean;
  preview?: boolean;
}

interface DumpQueueModalProps {
  /** The queue items to send; the window is open while there are any. */
  ids: number[];
  /** Titles by queue ID, for items the answer names without one. */
  titles: Record<number, string>;
  onModalClose: () => void;
}

function PlanRow({ plan, title }: { plan: DumpPlan; title: string }) {
  return (
    <li className={styles.result}>
      <div className={styles.resultBody}>
        <div className={styles.resultTitle}>{title}</div>
        {plan.skip ? (
          <div className={styles.detail}>
            {translate('DumpSkipped', { reason: plan.skip })}
          </div>
        ) : (
          <div className={styles.detail}>
            {plan.files.map((file) => (
              <div key={file.name}>
                {file.name} ({formatBytes(file.size)})
              </div>
            ))}
            {plan.keepsSeeding ? translate('DumpKeepsSeeding') : null}
            {plan.stopsSeeding ? translate('DumpStopsSeeding') : null}
          </div>
        )}
        {plan.kept.length ? (
          <Alert kind={kinds.WARNING}>
            {translate('DumpKeptFiles', { files: plan.kept.join(', ') })}
          </Alert>
        ) : null}
      </div>
    </li>
  );
}

function DumpQueueContent({ ids, titles, onModalClose }: DumpQueueModalProps) {
  const [search, setSearch] = useState(false);
  const [blocklist, setBlocklist] = useState(false);
  const preview = useApiMutation<DumpPreview, DumpBody>({
    path: '/queue/dump',
    method: 'POST',
  });
  const send = useApiMutation<{ id: number }, DumpBody>({
    path: '/queue/dump',
    method: 'POST',
  });
  const { mutate: askPreview } = preview;
  const { mutate: startSending } = send;
  const { data: commands } = useCommands();
  const job = commands.find((command) => command.id === send.data?.id);
  const isDone = job?.status === 'completed' || job?.status === 'failed';
  const count = preview.data?.items.filter((item) => !item.skip).length ?? 0;

  useEffect(() => {
    askPreview({ ids, preview: true });
    // Once, when the window opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (isDone) {
      forceRefreshQueue();
    }
  }, [isDone]);

  const handleSearchChange = useCallback(
    ({ value }: CheckInputChanged) => setSearch(!!value),
    []
  );
  const handleBlocklistChange = useCallback(
    ({ value }: CheckInputChanged) => setBlocklist(!!value),
    []
  );
  const handleConfirm = useCallback(
    () => startSending({ ids, search, blocklist }),
    [blocklist, ids, search, startSending]
  );

  const error = preview.error ?? send.error;

  return (
    <ModalContent onModalClose={onModalClose}>
      <ModalHeader>{translate('SendToDumpFolder')}</ModalHeader>

      <ModalBody>
        {preview.isPending ? <LoadingIndicator /> : null}

        {error ? (
          <Alert kind={kinds.DANGER}>{getErrorMessage(error)}</Alert>
        ) : null}

        {preview.data ? (
          <>
            <p>
              {translate('DumpTotals', {
                count,
                size: formatBytes(preview.data.size),
              })}
            </p>
            <ul className={styles.results}>
              {preview.data.items.map((plan) => (
                <PlanRow
                  key={plan.id}
                  plan={plan}
                  title={plan.title || titles[plan.id] || `#${plan.id}`}
                />
              ))}
            </ul>

            {send.data ? null : (
              <>
                <CheckInput
                  name="search"
                  value={search}
                  helpText={translate('DumpSearchHelpText')}
                  onChange={handleSearchChange}
                />
                <CheckInput
                  name="blocklist"
                  value={blocklist}
                  helpText={translate('DumpBlocklistHelpText')}
                  onChange={handleBlocklistChange}
                />
              </>
            )}
          </>
        ) : null}

        {isDone ? (
          <Alert kind={job?.status === 'failed' ? kinds.DANGER : kinds.SUCCESS}>
            {job?.message}
          </Alert>
        ) : null}
      </ModalBody>

      <ModalFooter>
        <Button onPress={onModalClose}>
          {send.data ? translate('Close') : translate('Cancel')}
        </Button>
        {isDone ? null : (
          <SpinnerButton
            kind={kinds.PRIMARY}
            isSpinning={send.isPending || !!send.data}
            isDisabled={!count}
            onPress={handleConfirm}
          >
            {translate('SendToDumpFolder')}
          </SpinnerButton>
        )}
      </ModalFooter>
    </ModalContent>
  );
}

function DumpQueueModal(props: DumpQueueModalProps) {
  return (
    <Modal isOpen={props.ids.length > 0} onModalClose={props.onModalClose}>
      {props.ids.length ? <DumpQueueContent {...props} /> : null}
    </Modal>
  );
}

export default DumpQueueModal;
