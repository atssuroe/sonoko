// Sonoko: Move All on Activity > Wrong Audio and Activity > Duplicates. Runs the MoveWrongAudio or MoveDuplicates
// command (a background job), then shows its result and reloads the list. Disabled until the folder is set.
import { useQueryClient } from '@tanstack/react-query';
import React, { useCallback, useState } from 'react';
import Command from 'Commands/Command';
import { useCommand, useExecuteCommand } from 'Commands/useCommands';
import Alert from 'Components/Alert';
import Icon from 'Components/Icon';
import Link from 'Components/Link/Link';
import SpinnerButton from 'Components/Link/SpinnerButton';
import ConfirmModal from 'Components/Modal/ConfirmModal';
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import { icons, kinds } from 'Helpers/Props';
import { isCommandExecuting } from 'Utilities/Command';
import translate from 'Utilities/String/translate';
import styles from './MoveAllButton.module.css';

interface MoveAllButtonProps {
  commandName: 'MoveWrongAudio' | 'MoveDuplicates';
  folderSetting: 'wrongAudioFolder' | 'duplicatesFolder';
  folderLabel: string;
  /** What Move All does, beside the button, with the folder set. */
  hintKey: 'MoveAllInto' | 'MoveAllDuplicatesInto';
  message: string;
}

/** Red when nothing moved, amber when some files could not move, green otherwise. */
function resultKind(result: Command) {
  if (result.status === 'failed') {
    return kinds.DANGER;
  }

  return result.message?.includes('could not move')
    ? kinds.WARNING
    : kinds.SUCCESS;
}

function MoveAllButton({
  commandName,
  folderSetting,
  folderLabel,
  hintKey,
  message,
}: MoveAllButtonProps) {
  const queryClient = useQueryClient();
  const executeCommand = useExecuteCommand();
  const command = useCommand(commandName);
  const isRunning = isCommandExecuting(command);
  const [isConfirmOpen, setIsConfirmOpen] = useState(false);
  const [result, setResult] = useState<Command | null>(null);

  const { data: handoff } = useApiQuery<Record<string, unknown>>({
    path: '/settings/handoff',
  });
  const folder = String(handoff?.[folderSetting] ?? '').trim();

  const handlePress = useCallback(() => setIsConfirmOpen(true), []);
  const handleCancel = useCallback(() => setIsConfirmOpen(false), []);

  const handleConfirm = useCallback(() => {
    setIsConfirmOpen(false);
    setResult(null);
    executeCommand({ name: commandName }, (finished) => {
      setResult(finished);
      queryClient.invalidateQueries({ queryKey: ['/wrongaudio'] });
      queryClient.invalidateQueries({ queryKey: ['/duplicates'] });
      queryClient.invalidateQueries({ queryKey: ['/health'] });
    });
  }, [commandName, executeCommand, queryClient]);

  return (
    <div className={styles.moveAll}>
      <div className={styles.row}>
        <SpinnerButton
          kind={kinds.PRIMARY}
          isSpinning={isRunning}
          isDisabled={!folder || isRunning}
          onPress={handlePress}
        >
          <Icon name={icons.MOVE} className={styles.icon} />
          {translate('MoveAll')}
        </SpinnerButton>

        <span className={styles.hint}>
          {folder ? (
            translate(hintKey, { folder })
          ) : (
            <>
              {translate('MoveAllNoFolder', { folder: folderLabel })}{' '}
              <Link to="/settings/downloadclients">
                {translate('Settings')} &gt; {translate('DownloadClients')}
              </Link>
            </>
          )}
        </span>
      </div>

      {result ? (
        <Alert kind={resultKind(result)}>{result.message}</Alert>
      ) : null}

      <ConfirmModal
        isOpen={isConfirmOpen}
        kind={kinds.PRIMARY}
        title={translate('MoveAll')}
        message={message}
        confirmLabel={translate('MoveAll')}
        onConfirm={handleConfirm}
        onCancel={handleCancel}
      />
    </div>
  );
}

export default MoveAllButton;
