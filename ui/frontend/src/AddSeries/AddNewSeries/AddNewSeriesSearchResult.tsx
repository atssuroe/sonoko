// Sonoko: one AniDB anime found by Add New.
import React, { useCallback, useState } from 'react';
import { useAppDimension } from 'App/appStore';
import Icon from 'Components/Icon';
import Link from 'Components/Link/Link';
import { icons } from 'Helpers/Props';
import { anidbAnimeUrl, kindName } from 'Series/Franchise/franchise';
import SeriesPoster from 'Series/SeriesPoster';
import getSeriesPath from 'Utilities/Series/getSeriesPath';
import translate from 'Utilities/String/translate';
import AddNewSeriesModal from './AddNewSeriesModal';
import { LookupResult } from './useAddSeries';
import styles from './AddNewSeriesSearchResult.module.css';

interface AddNewSeriesSearchResultProps {
  anime: LookupResult;
}

function AddNewSeriesSearchResult({ anime }: AddNewSeriesSearchResultProps) {
  const {
    aid,
    title,
    kind,
    year,
    episodeCount,
    cached,
    collected,
    seriesId,
    seriesTitleSlug,
    overview,
    images,
  } = anime;

  const isSmallScreen = useAppDimension('isSmallScreen');
  const [isModalOpen, setIsModalOpen] = useState(false);
  const kindLabel = kindName(kind);

  const handlePress = useCallback(() => {
    setIsModalOpen(true);
  }, []);

  const handleModalClose = useCallback(() => {
    setIsModalOpen(false);
  }, []);

  const handleAniDbLinkPress = useCallback((event: React.SyntheticEvent) => {
    event.stopPropagation();
  }, []);

  const linkProps =
    seriesId && seriesTitleSlug
      ? { to: getSeriesPath({ id: seriesId, titleSlug: seriesTitleSlug }) }
      : { onPress: handlePress };

  return (
    <div className={styles.searchResult}>
      <Link
        className={styles.underlay}
        aria-label={
          seriesId ? title : translate('AddSeriesWithTitle', { title })
        }
        {...linkProps}
      />

      <div className={styles.overlay}>
        {isSmallScreen ? null : (
          <SeriesPoster
            className={styles.poster}
            images={images}
            size={250}
            overflow={true}
            lazy={false}
            title={title}
          />
        )}

        <div className={styles.content}>
          <div className={styles.titleRow}>
            <div className={styles.titleContainer}>
              <div className={styles.title}>
                {title}

                {!title.includes(String(year)) && year ? (
                  <span className={styles.year}>({year})</span>
                ) : null}
              </div>
            </div>

            <div className={styles.icons}>
              {seriesId ? (
                <Icon
                  className={styles.alreadyExistsIcon}
                  name={icons.CHECK_CIRCLE}
                  size={24}
                  title={translate('AlreadyInYourLibrary')}
                />
              ) : null}

              <Link
                className={styles.tvdbLink}
                to={anidbAnimeUrl(aid)}
                aria-label={translate('OpenOnAniDb')}
                onPress={handleAniDbLinkPress}
              >
                <Icon name={icons.EXTERNAL_LINK} size={16} aria-hidden={true} />
              </Link>
            </div>
          </div>

          <div className={styles.chips}>
            {kindLabel ? (
              <span className={styles.chip}>{kindLabel}</span>
            ) : null}

            {episodeCount ? (
              <span className={styles.chip}>
                {translate('AniDbEpisodeCount', { count: episodeCount })}
              </span>
            ) : null}

            <span className={styles.chip}>a{aid}</span>

            {collected ? (
              <span className={styles.chip}>
                <span className={`${styles.chipDot} ${styles.chipDotAiring}`} />
                {translate('InShokoCollection')}
              </span>
            ) : null}

            {cached ? null : (
              <span className={styles.chip}>
                <span
                  className={`${styles.chipDot} ${styles.chipDotUpcoming}`}
                />
                {translate('NotInSonokoYet')}
              </span>
            )}
          </div>

          {overview ? <div className={styles.overview}>{overview}</div> : null}
        </div>
      </div>

      <AddNewSeriesModal
        isOpen={isModalOpen && !seriesId}
        anime={anime}
        onModalClose={handleModalClose}
      />
    </div>
  );
}

export default AddNewSeriesSearchResult;
