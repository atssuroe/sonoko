// Sonoko: the pictures chosen for a franchise, newest first, each with a way back.
import React, { useCallback } from 'react';
import Alert from 'Components/Alert';
import SpinnerButton from 'Components/Link/SpinnerButton';
import { kinds } from 'Helpers/Props';
import formatDateTime from 'Utilities/Date/formatDateTime';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import translate from 'Utilities/String/translate';
import { ArtworkChange, ArtworkSlot } from './useArtwork';
import { ArtworkResult, useUndoArtwork } from './useArtworkChange';
import styles from './ArtworkChanges.module.css';

const LABELS: Partial<Record<ArtworkSlot, string>> = {
  primary: 'ArtworkPoster',
  backdrop: 'ArtworkBackdrop',
  logo: 'ArtworkLogo',
};

interface ChangeActionProps {
  change: ArtworkChange;
  isUndoing: boolean;
  isDisabled: boolean;
  onUndo: (id: number) => void;
}

function ChangeAction({
  change,
  isUndoing,
  isDisabled,
  onUndo,
}: ChangeActionProps) {
  const { id, state, canUndo } = change;
  const handlePress = useCallback(() => onUndo(id), [onUndo, id]);

  if (canUndo) {
    return (
      <SpinnerButton
        isSpinning={isUndoing}
        isDisabled={isDisabled}
        onPress={handlePress}
      >
        {translate('ArtworkUndo')}
      </SpinnerButton>
    );
  }

  return (
    <span className={styles.when}>
      {translate(state === 'undone' ? 'ArtworkUndone' : 'ArtworkReplaced')}
    </span>
  );
}

interface ArtworkChangesProps {
  seriesId: number;
  changes: ArtworkChange[];
  names: Map<string, string>;
  onDone: (result: ArtworkResult) => void;
}

function ArtworkChanges({
  seriesId,
  changes,
  names,
  onDone,
}: ArtworkChangesProps) {
  const { mutate, isPending, variables, error } = useUndoArtwork(seriesId);

  const handleUndo = useCallback(
    (id: number) => mutate(id, { onSuccess: onDone }),
    [mutate, onDone]
  );

  if (!changes.length) {
    return null;
  }

  return (
    <section className={styles.changes}>
      <h2 className={styles.title}>{translate('ArtworkChanges')}</h2>

      {error ? (
        <Alert kind={kinds.DANGER}>
          {getErrorMessage(error, translate('ArtworkFailed'))}
        </Alert>
      ) : null}

      <ul className={styles.list}>
        {changes.map((change) => (
          <li key={change.id} className={styles.change}>
            <div className={styles.what}>
              {translate('ArtworkChangeOf', {
                label: translate(LABELS[change.slot] ?? 'ArtworkPoster'),
                items: change.items
                  .map(({ id, name }) => names.get(id) ?? name ?? id)
                  .join(', '),
              })}
              <span className={styles.when}>
                {formatDateTime(change.at, 'MMM D YYYY', 'h:mm A')}
                {change.state === 'pending'
                  ? ` · ${translate('ArtworkChangeCutOff')}`
                  : ''}
              </span>
            </div>
            <ChangeAction
              change={change}
              isUndoing={isPending && variables === change.id}
              isDisabled={isPending}
              onUndo={handleUndo}
            />
          </li>
        ))}
      </ul>
    </section>
  );
}

export default ArtworkChanges;
