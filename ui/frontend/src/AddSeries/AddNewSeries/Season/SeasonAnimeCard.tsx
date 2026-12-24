// Sonoko: one anime of the season on Add New: its poster, which opens the add dialog.
import React, { useCallback, useState } from 'react';
import Link from 'Components/Link/Link';
import { kindName } from 'Series/Franchise/franchise';
import SeriesPoster from 'Series/SeriesPoster';
import { useUiSettingsValues } from 'Settings/UI/useUiSettings';
import formatDate from 'Utilities/Date/formatDate';
import translate from 'Utilities/String/translate';
import AddNewSeriesModal from '../AddNewSeriesModal';
import { SeasonAnime, SeasonAudio } from './useSeasonAnime';
import styles from './SeasonAnime.module.css';

interface SeasonAnimeCardProps {
  anime: SeasonAnime;
  audio: SeasonAudio;
}

function SeasonAnimeCard({ anime, audio }: SeasonAnimeCardProps) {
  const { title, englishTitle, kind, episodeCount, premiere, images } = anime;
  const { shortDateFormat } = useUiSettingsValues();
  const [isModalOpen, setIsModalOpen] = useState(false);
  const kindLabel = kindName(kind);

  const handlePress = useCallback(() => {
    setIsModalOpen(true);
  }, []);

  const handleModalClose = useCallback(() => {
    setIsModalOpen(false);
  }, []);

  return (
    <div className={styles.card}>
      <Link
        className={styles.cardLink}
        aria-label={translate('AddSeriesWithTitle', { title })}
        onPress={handlePress}
      >
        <div className={styles.posterFrame}>
          <SeriesPoster
            className={styles.poster}
            images={images}
            size={250}
            lazy={false}
            overflow={true}
            title={title}
          />
        </div>

        <div className={styles.cardTitle} title={title}>
          {title}
        </div>

        {englishTitle ? (
          <div className={styles.cardSubtitle} title={englishTitle}>
            {englishTitle}
          </div>
        ) : null}

        <div className={styles.cardMeta}>
          {[
            kindLabel,
            episodeCount
              ? translate('SeasonEpisodeCount', { count: episodeCount })
              : null,
          ]
            .filter(Boolean)
            .join(' · ')}
        </div>

        {premiere ? (
          <div className={styles.cardMeta}>
            {translate(
              audio === 'dub' ? 'DubPremiere' : 'SeasonAnimePremiere',
              {
                date: formatDate(premiere, shortDateFormat),
              }
            )}
          </div>
        ) : null}
      </Link>

      <AddNewSeriesModal
        isOpen={isModalOpen}
        anime={anime}
        onModalClose={handleModalClose}
      />
    </div>
  );
}

export default SeasonAnimeCard;
