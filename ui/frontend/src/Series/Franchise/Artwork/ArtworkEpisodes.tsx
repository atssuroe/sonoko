// Sonoko: a season's episodes with the picture Jellyfin has for each, and what is wrong with those that aren't its own.
import React from 'react';
import Alert from 'Components/Alert';
import Link from 'Components/Link/Link';
import { kinds } from 'Helpers/Props';
import translate from 'Utilities/String/translate';
import ArtworkPicture from './ArtworkPicture';
import { ArtworkItem, ArtworkSlot, StillState, stillState } from './useArtwork';
import styles from './ArtworkEpisodes.module.css';

export const STATES: Record<StillState, string> = {
  none: 'ArtworkStillNone',
  showPoster: 'ArtworkStillShowPoster',
  poster: 'ArtworkStillPoster',
  repeated: 'ArtworkStillRepeated',
};

interface ArtworkEpisodesProps {
  episodes: ArtworkItem[];
  onPick: (item: ArtworkItem, slot: ArtworkSlot) => void;
}

function ArtworkEpisodes({ episodes, onPick }: ArtworkEpisodesProps) {
  const hasNone = episodes.some((episode) => stillState(episode) === 'none');

  return (
    <div className={styles.wrapper}>
      {hasNone ? (
        <Alert kind={kinds.INFO}>{translate('ArtworkStillNoneHelp')}</Alert>
      ) : null}
      <ul className={styles.episodes}>
        {episodes.map((episode) => {
          const state = stillState(episode);

          return (
            <li key={episode.id} className={styles.episode}>
              <ArtworkPicture
                item={episode}
                slot="still"
                showLabel={false}
                onPick={
                  episode.entry && episode.slots.includes('still')
                    ? onPick
                    : undefined
                }
              />
              <Link className={styles.name} to={episode.url}>
                {episode.number === null
                  ? episode.name
                  : `${episode.number}. ${episode.name ?? ''}`}
              </Link>
              {state && state !== 'none' ? (
                <span className={styles.state}>{translate(STATES[state])}</span>
              ) : null}
            </li>
          );
        })}
      </ul>
    </div>
  );
}

export default ArtworkEpisodes;
