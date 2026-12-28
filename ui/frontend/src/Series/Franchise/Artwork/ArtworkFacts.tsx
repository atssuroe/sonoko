// Sonoko: where an item's pictures are kept, and what a choice for it would also change.
import React from 'react';
import Icon from 'Components/Icon';
import Label from 'Components/Label';
import { icons, kinds } from 'Helpers/Props';
import translate from 'Utilities/String/translate';
import { ArtworkEntry, ArtworkItem } from './useArtwork';
import styles from './ArtworkFacts.module.css';

const ENTRIES: Record<ArtworkEntry['kind'], string> = {
  shokoSeries: 'ArtworkEntryShokoSeries',
  shokoEpisode: 'ArtworkEntryShokoEpisode',
  tmdbShow: 'ArtworkEntryTmdbShow',
  tmdbSeason: 'ArtworkEntryTmdbSeason',
  tmdbMovie: 'ArtworkEntryTmdbMovie',
  tmdbCollection: 'ArtworkEntryTmdbCollection',
};

interface ArtworkFactsProps {
  item: ArtworkItem;
  /** Every item on the page by its ID, for the names of those sharing an entry. */
  names: Map<string, string>;
  titles: Map<number, string>;
}

function ArtworkFacts({ item, names, titles }: ArtworkFactsProps) {
  const { entry, sharedWith, preferred } = item;
  const title = item.aid === null ? undefined : titles.get(item.aid);

  return (
    <div className={styles.facts}>
      <div className={styles.entry}>
        {entry
          ? translate(ENTRIES[entry.kind], { id: entry.id })
          : translate('ArtworkEntryUnknown')}
        {title ? ` · ${title}` : ''}
      </div>

      {sharedWith.length ? (
        <div className={styles.shared} title={translate('ArtworkSharedHelp')}>
          <Icon name={icons.SHARED} size={13} />
          <span>
            {translate('ArtworkSharedWith', {
              items: sharedWith.map((id) => names.get(id) ?? id).join(', '),
            })}
          </span>
        </div>
      ) : null}

      {preferred === 'off' ? (
        <Label kind={kinds.WARNING}>{translate('ArtworkPreferredOff')}</Label>
      ) : null}
    </div>
  );
}

export default ArtworkFacts;
