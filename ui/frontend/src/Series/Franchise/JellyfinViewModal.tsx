// Sonoko: what Jellyfin makes of a franchise (the franchise page's Jellyfin button, shown only once Jellyfin has a URL
// and an API key in Settings > Connect). For each Jellyfin show holding the franchise's anime, the season list and the
// episode list exactly as Jellyfin sends them to every client, so a client showing less can be told from Jellyfin
// having less.
import React from 'react';
import Alert from 'Components/Alert';
import Button from 'Components/Link/Button';
import Link from 'Components/Link/Link';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import Modal from 'Components/Modal/Modal';
import ModalBody from 'Components/Modal/ModalBody';
import ModalContent from 'Components/Modal/ModalContent';
import ModalFooter from 'Components/Modal/ModalFooter';
import ModalHeader from 'Components/Modal/ModalHeader';
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import { kinds, sizes } from 'Helpers/Props';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import translate from 'Utilities/String/translate';
import styles from './JellyfinViewModal.module.css';

interface SeasonRow {
  name: string | null;
  number: number | null;
  childCount: number | null;
  episodes: number;
  missing: number;
  seasonEpisodes: number;
  seasonMissing: number;
  images: {
    episodes: number;
    stills: number;
    none: number;
    showPoster: number;
    posterShaped: number;
    poster: number;
  };
}

interface NumberRow {
  number: number | null;
  episodes: number;
  missing: number;
}

interface JellyfinShow {
  id: string;
  name: string | null;
  url: string;
  shokoSeriesId: string | null;
  shokoGroupId: string | null;
  seasons: SeasonRow[];
  notInShowList: number;
  posterImages: number;
  noImages: number;
  episodes: number;
  missing: number;
  episodesBySeasonNumber: NumberRow[];
}

interface JellyfinView {
  entries: { aid: number; title: string; shokoSeriesId: number | null }[];
  shokoGroupId: string | null;
  shows: JellyfinShow[];
}

function count(episodes: number, missing: number) {
  return missing
    ? translate('JellyfinViewEpisodesMissing', { episodes, missing })
    : String(episodes);
}

/** A season whose own list has episodes the show's whole list leaves out. */
function isSplit(season: SeasonRow) {
  return (
    season.seasonEpisodes - season.seasonMissing >
    season.episodes - season.missing
  );
}

/** What a season's episodes show as their picture, in a few words. */
function pictures(images: SeasonRow['images']) {
  if (!images.episodes) {
    return '-';
  }

  const parts = [];

  if (images.stills) {
    parts.push(translate('JellyfinViewStills', { count: images.stills }));
  }

  if (images.showPoster) {
    parts.push(
      translate('JellyfinViewShowPosters', { count: images.showPoster })
    );
  }

  if (images.posterShaped) {
    parts.push(
      translate('JellyfinViewPosters', { count: images.posterShaped })
    );
  }

  if (images.none) {
    parts.push(translate('JellyfinViewNoPictures', { count: images.none }));
  }

  return parts.join(', ');
}

function Show({ show }: { show: JellyfinShow }) {
  const listed = show.seasons.reduce((sum, season) => sum + season.episodes, 0);
  const unnumbered = show.episodesBySeasonNumber.find(
    (row) => row.number === null
  );

  return (
    <div className={styles.show}>
      <div className={styles.showTitle}>
        <Link to={show.url}>{show.name}</Link>
        <span className={styles.ids}>
          {translate('JellyfinViewShowIds', {
            series: show.shokoSeriesId ?? '-',
            group: show.shokoGroupId ?? '-',
          })}
        </span>
      </div>

      {show.notInShowList ? (
        <Alert kind={kinds.DANGER}>
          {translate('JellyfinViewSplit', { episodes: show.notInShowList })}
        </Alert>
      ) : null}

      {show.posterImages ? (
        <Alert kind={kinds.WARNING}>
          {translate('JellyfinViewPosterImages', {
            episodes: show.posterImages,
          })}
        </Alert>
      ) : null}

      {show.noImages ? (
        <Alert kind={kinds.INFO}>
          {translate('JellyfinViewNoImages', { episodes: show.noImages })}
        </Alert>
      ) : null}

      <table className={styles.table}>
        <thead>
          <tr>
            <th>{translate('JellyfinViewSeason')}</th>
            <th>{translate('JellyfinViewNumber')}</th>
            <th>{translate('JellyfinViewCount')}</th>
            <th>{translate('JellyfinViewListed')}</th>
            <th>{translate('JellyfinViewSeasonList')}</th>
            <th>{translate('JellyfinViewPictures')}</th>
          </tr>
        </thead>
        <tbody>
          {show.seasons.map((season, index) => (
            <tr
              key={`${season.number}-${index}`}
              className={
                isSplit(season) || season.images.poster
                  ? styles.mismatch
                  : undefined
              }
            >
              <td>{season.name}</td>
              <td>{season.number ?? translate('JellyfinViewNoNumber')}</td>
              <td>{season.childCount ?? '-'}</td>
              <td>{count(season.episodes, season.missing)}</td>
              <td>{count(season.seasonEpisodes, season.seasonMissing)}</td>
              <td>{pictures(season.images)}</td>
            </tr>
          ))}
        </tbody>
      </table>

      <div className={styles.summary}>
        {translate('JellyfinViewSummary', {
          seasons: show.seasons.length,
          episodes: count(show.episodes, show.missing),
          numbers: show.episodesBySeasonNumber
            .map((row) =>
              row.number === null
                ? translate('JellyfinViewNoNumber')
                : String(row.number)
            )
            .join(', '),
        })}
      </div>

      {unnumbered ? (
        <Alert kind={kinds.WARNING}>
          {translate('JellyfinViewUnnumbered', {
            episodes: unnumbered.episodes,
          })}
        </Alert>
      ) : null}

      {listed === show.episodes ? null : (
        <Alert kind={kinds.WARNING}>
          {translate('JellyfinViewOutsideSeasons', {
            episodes: show.episodes - listed,
          })}
        </Alert>
      )}
    </div>
  );
}

function JellyfinViewContent({
  seriesId,
  onModalClose,
}: {
  seriesId: number;
  onModalClose: () => void;
}) {
  const { data, error, isFetching } = useApiQuery<JellyfinView>({
    path: `/series/${seriesId}/jellyfin`,
    queryOptions: { gcTime: 0, staleTime: 0 },
  });

  return (
    <ModalContent onModalClose={onModalClose}>
      <ModalHeader>{translate('JellyfinView')}</ModalHeader>

      <ModalBody>
        <Alert kind={kinds.INFO}>{translate('JellyfinViewInfo')}</Alert>

        {isFetching && !data ? <LoadingIndicator /> : null}

        {error ? (
          <Alert kind={kinds.DANGER}>{getErrorMessage(error)}</Alert>
        ) : null}

        {data && !data.shows.length ? (
          <Alert kind={kinds.WARNING}>{translate('JellyfinViewNoShows')}</Alert>
        ) : null}

        {data?.shows.map((show) => (
          <Show key={show.id} show={show} />
        ))}

        {data && data.shows.length ? (
          <div className={styles.entries}>
            {translate('JellyfinViewEntries', {
              entries: data.entries.map((entry) => entry.title).join(', '),
            })}
          </div>
        ) : null}
      </ModalBody>

      <ModalFooter>
        <Button onPress={onModalClose}>{translate('Close')}</Button>
      </ModalFooter>
    </ModalContent>
  );
}

interface JellyfinViewModalProps {
  isOpen: boolean;
  seriesId: number;
  onModalClose: () => void;
}

function JellyfinViewModal({
  isOpen,
  seriesId,
  onModalClose,
}: JellyfinViewModalProps) {
  return (
    <Modal isOpen={isOpen} size={sizes.LARGE} onModalClose={onModalClose}>
      {isOpen ? (
        <JellyfinViewContent seriesId={seriesId} onModalClose={onModalClose} />
      ) : null}
    </Modal>
  );
}

export default JellyfinViewModal;
