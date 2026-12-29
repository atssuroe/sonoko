// Sonoko: one picture as Jellyfin shows it now, or an empty frame of the same shape.
import classNames from 'classnames';
import React, { useCallback } from 'react';
import translate from 'Utilities/String/translate';
import { ArtworkItem, ArtworkSlot } from './useArtwork';
import styles from './ArtworkPicture.module.css';

export const LABELS: Record<ArtworkSlot, string> = {
  primary: 'ArtworkPoster',
  backdrop: 'ArtworkBackdrop',
  logo: 'ArtworkLogo',
  banner: 'ArtworkBanner',
  thumb: 'ArtworkThumb',
  art: 'ArtworkClearArt',
  disc: 'ArtworkDisc',
  still: 'ArtworkStill',
};

interface ArtworkPictureProps {
  item: ArtworkItem;
  slot: ArtworkSlot;
  showLabel?: boolean;
  /** Opens the choices. Without it the picture only shows. */
  onPick?: (item: ArtworkItem, slot: ArtworkSlot) => void;
}

function ArtworkPicture({
  item,
  slot,
  showLabel = true,
  onPick,
}: ArtworkPictureProps) {
  const pictures = item.images[slot] ?? [];
  const label = translate(LABELS[slot]);
  const caption =
    pictures.length > 1
      ? translate('ArtworkPictureCount', { label, count: pictures.length })
      : label;

  const handlePress = useCallback(
    () => onPick?.(item, slot),
    [onPick, item, slot]
  );

  const picture = pictures.length ? (
    <img
      className={styles.picture}
      src={`${window.Sonoko.urlBase}${pictures[0].url}`}
      alt={translate('ArtworkPictureAlt', { label, name: item.name ?? '' })}
      loading="lazy"
    />
  ) : (
    <div className={styles.empty}>{translate('ArtworkNone')}</div>
  );

  return (
    <figure className={classNames(styles.figure, styles[slot])}>
      {onPick ? (
        <button
          type="button"
          className={styles.pick}
          title={translate('ArtworkChange', { label: label.toLowerCase() })}
          aria-label={translate('ArtworkChangeOfItem', {
            label: label.toLowerCase(),
            name: item.name ?? '',
          })}
          onClick={handlePress}
        >
          {picture}
        </button>
      ) : (
        picture
      )}
      {showLabel ? (
        <figcaption className={styles.caption}>{caption}</figcaption>
      ) : null}
    </figure>
  );
}

export default ArtworkPicture;
