// Sonoko: Add New's seasonal anime: a season of AnimeSchedule.net's list, subbed or dubbed, without the anime the
// library already has (in a franchise, in Shoko's collection, or related to a franchise).
import React, { useCallback, useMemo } from 'react';
import Alert from 'Components/Alert';
import SelectInput from 'Components/Form/SelectInput';
import Link from 'Components/Link/Link';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import { kinds } from 'Helpers/Props';
import { InputChanged } from 'typings/inputs';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import translate from 'Utilities/String/translate';
import SeasonAnimeCard from './SeasonAnimeCard';
import useSeasonAnime, {
  parseSeasonKey,
  SeasonAudio,
  SeasonChoice,
  seasonChoices,
  seasonKey,
} from './useSeasonAnime';
import styles from './SeasonAnime.module.css';

const SEASON_LABELS = {
  winter: 'SeasonWinter',
  spring: 'SeasonSpring',
  summer: 'SeasonSummer',
  fall: 'SeasonFall',
};

export function seasonLabel(choice: SeasonChoice) {
  return translate(SEASON_LABELS[choice.season], { year: choice.year });
}

interface AudioSwitchProps {
  audio: SeasonAudio;
  onChange: (audio: SeasonAudio) => void;
}

/** The Subbed / Dubbed switch at the top of Add New. */
export function AudioSwitch({ audio, onChange }: AudioSwitchProps) {
  const handleSub = useCallback(() => onChange('sub'), [onChange]);
  const handleDub = useCallback(() => onChange('dub'), [onChange]);

  return (
    <div className={styles.switch} role="group" aria-label={translate('Audio')}>
      <button
        type="button"
        className={audio === 'sub' ? styles.switchOn : styles.switchOff}
        aria-pressed={audio === 'sub'}
        onClick={handleSub}
      >
        {translate('Subbed')}
      </button>
      <button
        type="button"
        className={audio === 'dub' ? styles.switchOn : styles.switchOff}
        aria-pressed={audio === 'dub'}
        onClick={handleDub}
      >
        {translate('Dubbed')}
      </button>
    </div>
  );
}

interface SeasonSelectProps {
  choice: SeasonChoice;
  onChange: (choice: SeasonChoice) => void;
}

export function SeasonSelect({ choice, onChange }: SeasonSelectProps) {
  const values = useMemo(
    () =>
      seasonChoices(new Date()).map((option) => ({
        key: seasonKey(option),
        value: seasonLabel(option),
      })),
    []
  );

  const handleChange = useCallback(
    ({ value }: InputChanged<string>) => {
      const next = parseSeasonKey(value);

      if (next) {
        onChange(next);
      }
    },
    [onChange]
  );

  return (
    <SelectInput
      className={styles.seasonSelect}
      name="season"
      value={seasonKey(choice)}
      values={values}
      onChange={handleChange}
    />
  );
}

interface SeasonAnimeProps {
  choice: SeasonChoice;
  audio: SeasonAudio;
}

function SeasonAnime({ choice, audio }: SeasonAnimeProps) {
  const { data, error, isFetching } = useSeasonAnime(choice, audio);
  const label = seasonLabel(choice);
  const message = error ? getErrorMessage(error) : null;
  const needsToken = !!message && message.includes('AnimeSchedule.net');

  return (
    <section className={styles.season}>
      <div className={styles.resultsLabel}>
        {translate(
          audio === 'dub' ? 'SeasonDubbedTitle' : 'SeasonSubbedTitle',
          {
            season: label,
          }
        )}
      </div>

      {isFetching && !data ? <LoadingIndicator /> : null}

      {needsToken ? (
        <Alert kind={kinds.INFO}>
          {translate('SeasonAnimeNeedsToken')}{' '}
          <Link to="/settings/general">
            {translate('SeasonAnimeOpenSettings')}
          </Link>
        </Alert>
      ) : null}

      {message && !needsToken ? (
        <Alert kind={kinds.DANGER}>{message}</Alert>
      ) : null}

      {data && !error ? (
        <>
          <div className={styles.summary}>
            {translate(
              data.inLibrary
                ? 'SeasonAnimeSummaryWithLibrary'
                : 'SeasonAnimeSummary',
              { count: data.anime.length, inLibrary: data.inLibrary }
            )}
          </div>

          {data.anime.length ? (
            <div className={styles.grid}>
              {data.anime.map((anime) => (
                <SeasonAnimeCard key={anime.aid} anime={anime} audio={audio} />
              ))}
            </div>
          ) : (
            <div className={styles.empty}>
              {translate(
                data.inLibrary ? 'SeasonAnimeAllInLibrary' : 'SeasonAnimeNone'
              )}
            </div>
          )}
        </>
      ) : null}

      <div className={styles.credit}>
        {translate('AnimeScheduleCredit')}{' '}
        <Link to="https://animeschedule.net">AnimeSchedule.net</Link>
      </div>
    </section>
  );
}

export default SeasonAnime;
