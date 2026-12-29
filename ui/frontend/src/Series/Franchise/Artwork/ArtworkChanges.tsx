// Sonoko: the pictures chosen for a franchise, newest first, each with a way back.
import React, { useCallback } from 'react';
import Alert from 'Components/Alert';
import SpinnerButton from 'Components/Link/SpinnerButton';
import { kinds } from 'Helpers/Props';
import formatDateTime from 'Utilities/Date/formatDateTime';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import translate from 'Utilities/String/translate';
import { LABELS } from './ArtworkPicture';
import { Artwork, ArtworkChange, ArtworkSetChange } from './useArtwork';
import { ArtworkResult, useUndoArtwork } from './useArtworkChange';
import styles from './ArtworkChanges.module.css';

interface ChangeActionProps {
  id: number;
  state: ArtworkChange['state'];
  canUndo: boolean;
  isUndoing: boolean;
  isDisabled: boolean;
  onUndo: (id: number) => void;
}

function ChangeAction({
  id,
  state,
  canUndo,
  isUndoing,
  isDisabled,
  onUndo,
}: ChangeActionProps) {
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

function SetRow({
  change,
  isUndoing,
  onUndo,
}: {
  change: ArtworkSetChange;
  isUndoing: boolean;
  onUndo: (batch: number) => void;
}) {
  return (
    <li className={styles.change}>
      <div className={styles.what}>
        {translate('ArtworkSetApplied', { label: change.label })}
        <span className={styles.when}>
          {[
            formatDateTime(change.at, 'MMM D YYYY', 'h:mm A'),
            ...change.slots.map(
              ({ slot, count }) => `${translate(LABELS[slot])} (${count})`
            ),
          ].join(' · ')}
        </span>
      </div>
      <ChangeAction
        id={change.batch}
        state={change.state}
        canUndo={change.canUndo}
        isUndoing={isUndoing}
        isDisabled={isUndoing}
        onUndo={onUndo}
      />
    </li>
  );
}

interface ArtworkChangesProps {
  seriesId: number;
  changes: Artwork['changes'];
  isUndoingSet: boolean;
  names: Map<string, string>;
  onDone: (result: ArtworkResult) => void;
  onUndoSet: (batch: number) => void;
}

function ArtworkChanges({
  seriesId,
  changes,
  isUndoingSet,
  names,
  onDone,
  onUndoSet,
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
        {changes.map((change) =>
          'batch' in change ? (
            <SetRow
              key={`set-${change.batch}`}
              change={change}
              isUndoing={isUndoingSet}
              onUndo={onUndoSet}
            />
          ) : (
            <li key={change.id} className={styles.change}>
              <div className={styles.what}>
                {translate('ArtworkChangeOf', {
                  label: translate(LABELS[change.slot]),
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
                id={change.id}
                state={change.state}
                canUndo={change.canUndo}
                isUndoing={isPending && variables === change.id}
                isDisabled={isPending || isUndoingSet}
                onUndo={handleUndo}
              />
            </li>
          )
        )}
      </ul>
    </section>
  );
}

export default ArtworkChanges;
