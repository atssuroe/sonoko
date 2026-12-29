// Sonoko: which TMDB season an anime was taken for, as TMDB, fanart.tv and MediUX count seasons, and setting another.
import React, { useCallback } from 'react';
import Alert from 'Components/Alert';
import SelectInput from 'Components/Form/Select/EnhancedSelectInput';
import { kinds } from 'Helpers/Props';
import { InputChanged } from 'typings/inputs';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import translate from 'Utilities/String/translate';
import { ArtworkSeason, useSetArtworkSeason } from './useArtworkChange';
import styles from './ArtworkChooserModal.module.css';

// What stands for leaving it to the episodes, beside the seasons' numbers.
const AUTOMATIC = -1;

interface ArtworkSeasonMatchProps {
  seriesId: number;
  season: ArtworkSeason;
  isDisabled: boolean;
}

function ArtworkSeasonMatch({
  seriesId,
  season,
  isDisabled,
}: ArtworkSeasonMatchProps) {
  const { aid, show, number, byHand, certain, agreement, seasons, others } =
    season;
  const { mutate, isPending, error } = useSetArtworkSeason(seriesId);

  const handleChange = useCallback(
    ({ value }: InputChanged<number>) => {
      mutate({ aid, number: value === AUTOMATIC ? null : value });
    },
    [aid, mutate]
  );

  const values = [
    { key: AUTOMATIC, value: translate('ArtworkSeasonAutomatic') },
    ...seasons.map((known) => ({
      key: known.number,
      value: known.title || String(known.number),
    })),
  ];

  return (
    <div className={styles.season}>
      <label className={styles.seasonLabel}>
        <span>{translate('ArtworkSeason', { show })}</span>
        <SelectInput
          name="season"
          value={byHand ? number : AUTOMATIC}
          values={values}
          isDisabled={isDisabled || isPending}
          onChange={handleChange}
        />
      </label>
      {byHand ? null : (
        <Alert kind={certain ? kinds.INFO : kinds.WARNING}>
          {translate(certain ? 'ArtworkSeasonCertain' : 'ArtworkSeasonUnsure', {
            season:
              seasons.find((known) => known.number === number)?.title ??
              String(number),
            agreement: agreement ?? 0,
          })}
        </Alert>
      )}
      {others.length ? (
        <Alert kind={kinds.INFO}>
          {translate('ArtworkSeasonShared', { others: others.join(', ') })}
        </Alert>
      ) : null}
      {error ? (
        <Alert kind={kinds.DANGER}>{getErrorMessage(error)}</Alert>
      ) : null}
    </div>
  );
}

export default ArtworkSeasonMatch;
