// Sonoko: where an item's pictures are kept, and what a choice for it would also change.
import React from 'react';
import Icon from 'Components/Icon';
import Label from 'Components/Label';
import { icons, kinds } from 'Helpers/Props';
import translate from 'Utilities/String/translate';
import { LABELS } from './ArtworkPicture';
import {
  ArtworkEntry,
  ArtworkItem,
  ArtworkOwn,
  ArtworkSlot,
} from './useArtwork';
import styles from './ArtworkFacts.module.css';

const ENTRIES: Record<ArtworkEntry['kind'], string> = {
  shokoSeries: 'ArtworkEntryShokoSeries',
  shokoEpisode: 'ArtworkEntryShokoEpisode',
  tmdbShow: 'ArtworkEntryTmdbShow',
  tmdbSeason: 'ArtworkEntryTmdbSeason',
  tmdbEpisode: 'ArtworkEntryTmdbEpisode',
  tmdbMovie: 'ArtworkEntryTmdbMovie',
  tmdbCollection: 'ArtworkEntryTmdbCollection',
};

const OWN: Record<ArtworkOwn['state'], string> = {
  kept: 'ArtworkOwnKept',
  lost: 'ArtworkOwnLost',
  left: 'ArtworkOwnLeft',
};

const SLOTS = Object.entries(LABELS) as [ArtworkSlot, string][];

interface ArtworkFactsProps {
  item: ArtworkItem;
  /** Every item on the page by its ID, for the names of those sharing an entry. */
  names: Map<string, string>;
  titles: Map<number, string>;
}

function ArtworkFacts({ item, names, titles }: ArtworkFactsProps) {
  const { entry, sharedWith, preferred, own, inTheWay } = item;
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

      {SLOTS.map(([slot, label]) => {
        const state = own[slot]?.state;

        return state ? (
          <Label
            key={slot}
            kind={state === 'kept' ? kinds.INFO : kinds.WARNING}
          >
            {translate(OWN[state], { label: translate(label).toLowerCase() })}
          </Label>
        ) : null;
      })}

      {SLOTS.map(([slot]) =>
        inTheWay?.[slot] ? (
          <div key={slot} className={styles.entry}>
            {translate('ArtworkInTheWay', { file: inTheWay[slot] })}
          </div>
        ) : null
      )}

      {preferred === 'off' ? (
        <Label kind={kinds.WARNING}>{translate('ArtworkPreferredOff')}</Label>
      ) : null}
    </div>
  );
}

export default ArtworkFacts;
