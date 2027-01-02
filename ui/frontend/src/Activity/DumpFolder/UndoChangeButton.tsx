// Sonoko: Undo for a relink, restore or import. Asks again before it leaves an episode without its only file, and shows
// both versions when the link has changed since.
import React, { useCallback, useState } from 'react';
import { recordText, undoRefusal, useUndoChange } from 'Activity/Links/links';
import { errorText } from 'Activity/WrongAudio/WrongAudio';
import Alert from 'Components/Alert';
import SpinnerIconButton from 'Components/Link/SpinnerIconButton';
import ConfirmModal from 'Components/Modal/ConfirmModal';
import { icons, kinds } from 'Helpers/Props';
import translate from 'Utilities/String/translate';

interface UndoChangeButtonProps {
  changeId: number | string;
  message: string;
}

function UndoChangeButton({ changeId, message }: UndoChangeButtonProps) {
  const [isOpen, setIsOpen] = useState(false);
  const { mutate, reset, error, isPending } = useUndoChange(changeId);
  const refusal = undoRefusal(error);
  const isOnlyCopy = !!refusal?.onlyCopy;

  const handlePress = useCallback(() => setIsOpen(true), []);

  const handleCancel = useCallback(() => {
    setIsOpen(false);
    reset();
  }, [reset]);

  const handleConfirm = useCallback(() => {
    mutate({ onlyCopy: isOnlyCopy }, { onSuccess: () => setIsOpen(false) });
  }, [isOnlyCopy, mutate]);

  return (
    <>
      <SpinnerIconButton
        name={icons.RESTART}
        title={translate('UndoChange')}
        isSpinning={isPending}
        onPress={handlePress}
      />
      <ConfirmModal
        isOpen={isOpen}
        kind={isOnlyCopy ? kinds.DANGER : kinds.PRIMARY}
        title={translate('UndoChange')}
        message={
          <>
            <p>{message}</p>
            {error ? (
              <Alert kind={isOnlyCopy ? kinds.WARNING : kinds.DANGER}>
                {errorText(error)}
                {refusal && 'current' in refusal ? (
                  <>
                    <br />
                    {translate('LinkVersions', {
                      saved: recordText(refusal.saved),
                      current: recordText(refusal.current),
                    })}
                  </>
                ) : null}
              </Alert>
            ) : null}
          </>
        }
        confirmLabel={
          isOnlyCopy ? translate('UndoAnyway') : translate('UndoChange')
        }
        isSpinning={isPending}
        onConfirm={handleConfirm}
        onCancel={handleCancel}
      />
    </>
  );
}

export default UndoChangeButton;
