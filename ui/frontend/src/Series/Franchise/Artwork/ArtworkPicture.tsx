// Sonoko: one picture as Jellyfin shows it now, or an empty frame of the same shape.
import classNames from 'classnames';
import React from 'react';
import translate from 'Utilities/String/translate';
import { ArtworkItem, ArtworkSlot } from './useArtwork';
import styles from './ArtworkPicture.module.css';

const LABELS: Record<ArtworkSlot, string> = {
  primary: 'ArtworkPoster',
  backdrop: 'ArtworkBackdrop',
  logo: 'ArtworkLogo',
  banner: 'ArtworkBanner',
  thumb: 'ArtworkThumb',
  art: 'ArtworkClearArt',
  disc: 'ArtworkDisc',
};

interface ArtworkPictureProps {
  item: ArtworkItem;
  slot: ArtworkSlot;
  showLabel?: boolean;
}

function ArtworkPicture({ item, slot, showLabel = true }: ArtworkPictureProps) {
  const pictures = item.images[slot] ?? [];
  const label = translate(LABELS[slot]);
  const caption =
    pictures.length > 1
      ? translate('ArtworkPictureCount', { label, count: pictures.length })
      : label;

  return (
    <figure className={classNames(styles.figure, styles[slot])}>
      {pictures.length ? (
        <img
          className={styles.picture}
          src={`${window.Sonoko.urlBase}${pictures[0].url}`}
          alt={translate('ArtworkPictureAlt', {
            label,
            name: item.name ?? '',
          })}
          loading="lazy"
        />
      ) : (
        <div className={styles.empty}>{translate('ArtworkNone')}</div>
      )}
      {showLabel ? (
        <figcaption className={styles.caption}>{caption}</figcaption>
      ) : null}
    </figure>
  );
}

export default ArtworkPicture;
