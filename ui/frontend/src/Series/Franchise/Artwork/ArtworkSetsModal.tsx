// Sonoko: MediUX's sets for a franchise. A set is opened to see each of its pictures beside the one it would replace, with
// a tick on those to use, and applied in one go.
import classNames from 'classnames';
import React, { useCallback, useMemo, useState } from 'react';
import Alert from 'Components/Alert';
import Label from 'Components/Label';
import Button from 'Components/Link/Button';
import Link from 'Components/Link/Link';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import Modal from 'Components/Modal/Modal';
import ModalBody from 'Components/Modal/ModalBody';
import ModalContent from 'Components/Modal/ModalContent';
import ModalFooter from 'Components/Modal/ModalFooter';
import ModalHeader from 'Components/Modal/ModalHeader';
import { kinds, sizes } from 'Helpers/Props';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import translate from 'Utilities/String/translate';
import { ArtworkItem, ArtworkSlot } from './useArtwork';
import {
  ArtworkSet,
  SetName,
  SetPick,
  useArtworkSet,
  useArtworkSets,
} from './useArtworkSets';
import styles from './ArtworkSetsModal.module.css';

export interface SetOrder {
  setKind: string;
  setId: number;
  picks: { itemId: string; slot: ArtworkSlot }[];
  follow: boolean;
}

const GROUPS: [ArtworkSlot, string][] = [
  ['primary', 'ArtworkSetPosters'],
  ['still', 'ArtworkSetTitleCards'],
  ['backdrop', 'ArtworkSetBackdrops'],
  ['logo', 'ArtworkSetLogos'],
  ['thumb', 'ArtworkSetThumbs'],
];

const keyOf = ({ itemId, slot }: { itemId: string; slot: ArtworkSlot }) =>
  `${itemId}/${slot}`;

type Filter = 'all' | 'posters' | 'titleCards';

const FILTERS: [Filter, string][] = [
  ['all', 'ArtworkSetsAll'],
  ['posters', 'ArtworkSetPosters'],
  ['titleCards', 'ArtworkSetTitleCards'],
];

function FilterButton({
  name,
  label,
  count,
  isSelected,
  onSelect,
}: {
  name: Filter;
  label: string;
  count: number;
  isSelected: boolean;
  onSelect: (name: Filter) => void;
}) {
  const handlePress = useCallback(() => onSelect(name), [onSelect, name]);

  return (
    <Button
      kind={isSelected ? kinds.PRIMARY : kinds.DEFAULT}
      aria-pressed={isSelected}
      onPress={handlePress}
    >
      {`${translate(label)} (${count})`}
    </Button>
  );
}

function SetCard({
  set,
  episodes,
  onOpen,
}: {
  set: ArtworkSet;
  episodes: number;
  onOpen: (set: ArtworkSet) => void;
}) {
  const handleClick = useCallback(() => onOpen(set), [onOpen, set]);
  const { cover, posters, titleCards, backdrops, logos, thumbs } = set;
  const holds = [
    posters ? translate('ArtworkSetHasPosters', { count: posters }) : null,
    titleCards
      ? translate('ArtworkSetHasTitleCards', { count: titleCards, episodes })
      : null,
    backdrops
      ? translate('ArtworkSetHasBackdrops', { count: backdrops })
      : null,
    logos ? translate('ArtworkSetHasLogos', { count: logos }) : null,
    thumbs ? translate('ArtworkSetHasThumbs', { count: thumbs }) : null,
  ].filter(Boolean);

  return (
    <button type="button" className={styles.set} onClick={handleClick}>
      <span className={styles.cover}>
        {cover ? (
          <img
            src={`${window.Sonoko.urlBase}${cover.url}`}
            alt=""
            loading="lazy"
          />
        ) : null}
      </span>
      <strong>{set.title ?? translate('ArtworkSetUntitled')}</strong>
      <span className={styles.facts}>
        {translate('ArtworkSetBy', { creator: set.creator ?? '?' })}
        {set.language ? ` \u00b7 ${set.language.toUpperCase()}` : ''}
        {set.downloads === null
          ? ''
          : ` \u00b7 ${translate('ArtworkSetDownloads', {
              count: set.downloads.toLocaleString(),
            })}`}
      </span>
      <span className={styles.facts}>{holds.join(', ')}</span>
    </button>
  );
}

function SetList({
  seriesId,
  onOpen,
}: {
  seriesId: number;
  onOpen: (set: ArtworkSet) => void;
}) {
  const { data, error, isLoading } = useArtworkSets(seriesId);
  const [filter, setFilter] = useState<Filter>('all');

  if (isLoading) {
    return (
      <>
        <LoadingIndicator />
        <p className={styles.reading}>{translate('ArtworkSetsReading')}</p>
      </>
    );
  }

  if (error) {
    return (
      <Alert kind={kinds.DANGER}>
        {getErrorMessage(error)}{' '}
        <Link to="/settings/general">{translate('ArtworkSiteSettings')}</Link>
      </Alert>
    );
  }

  if (!data?.matched) {
    return <Alert kind={kinds.INFO}>{translate('ArtworkSiteNoMatch')}</Alert>;
  }

  if (!data.sets.length) {
    return <Alert kind={kinds.INFO}>{translate('ArtworkSetsNone')}</Alert>;
  }

  const shown = data.sets.filter((set) => filter === 'all' || set[filter] > 0);

  return (
    <>
      <div className={styles.buttons} role="group">
        {FILTERS.map(([name, label]) => (
          <FilterButton
            key={name}
            name={name}
            label={label}
            count={
              data.sets.filter((set) => name === 'all' || set[name] > 0).length
            }
            isSelected={name === filter}
            onSelect={setFilter}
          />
        ))}
      </div>
      {shown.length ? (
        <div className={styles.sets}>
          {shown.map((set) => (
            <SetCard
              key={`${set.kind}/${set.id}`}
              set={set}
              episodes={data.episodes}
              onOpen={onOpen}
            />
          ))}
        </div>
      ) : (
        <Alert kind={kinds.INFO}>{translate('ArtworkSetsNoneOfKind')}</Alert>
      )}
    </>
  );
}

interface PickRowProps {
  pick: SetPick;
  items: Map<string, ArtworkItem>;
  names: Map<string, string>;
  isTicked: boolean;
  onToggle: (key: string) => void;
}

function PickRow({ pick, items, names, isTicked, onToggle }: PickRowProps) {
  const key = keyOf(pick);
  const handleChange = useCallback(() => onToggle(key), [onToggle, key]);
  const now = items.get(pick.itemId)?.images[pick.slot]?.[0];

  return (
    <label className={classNames(styles.pick, isTicked && styles.ticked)}>
      <span
        className={classNames(
          styles.pictures,
          pick.slot === 'primary' && styles.primary,
          pick.slot === 'logo' && styles.logo
        )}
      >
        {now ? (
          <img
            className={styles.now}
            src={`${window.Sonoko.urlBase}${now.url}`}
            alt={translate('ArtworkNow')}
            loading="lazy"
          />
        ) : (
          <span className={styles.none}>{translate('ArtworkNone')}</span>
        )}
        <img
          src={`${window.Sonoko.urlBase}${pick.url}`}
          alt={translate('ArtworkNew')}
          loading="lazy"
        />
      </span>
      <span className={styles.name}>
        <input type="checkbox" checked={isTicked} onChange={handleChange} />
        <span>
          {(pick.on.length ? pick.on : [pick.itemId])
            .map((id) => names.get(id) ?? id)
            .join(', ')}
        </span>
      </span>
      {pick.picked ? (
        <Label kind={kinds.INFO}>{translate('ArtworkSetPicked')}</Label>
      ) : null}
      {pick.unsure ? (
        <Label kind={kinds.WARNING}>{translate('ArtworkSetUnsure')}</Label>
      ) : null}
    </label>
  );
}

interface PickGroupProps
  extends Omit<PickRowProps, 'pick' | 'isTicked' | 'onToggle'> {
  slot: ArtworkSlot;
  label: string;
  picks: SetPick[];
  ticked: Set<string>;
  onToggle: (key: string) => void;
  onToggleAll: (picks: SetPick[], isTicked: boolean) => void;
}

function PickGroup({
  label,
  slot,
  picks,
  ticked,
  items,
  names,
  onToggle,
  onToggleAll,
}: PickGroupProps) {
  const count = picks.filter((pick) => ticked.has(keyOf(pick))).length;
  const handleChange = useCallback(
    () => onToggleAll(picks, count < picks.length),
    [onToggleAll, picks, count]
  );
  const setIndeterminate = useCallback(
    (input: HTMLInputElement | null) => {
      if (input) {
        input.indeterminate = count > 0 && count < picks.length;
      }
    },
    [count, picks.length]
  );

  return (
    <section>
      <h3 className={styles.group}>
        <label>
          <input
            ref={setIndeterminate}
            type="checkbox"
            checked={count === picks.length}
            onChange={handleChange}
          />
          {translate(label)}
          <span className={styles.facts}>
            {translate('ArtworkSetTicked', { count, total: picks.length })}
          </span>
        </label>
      </h3>
      <div
        className={classNames(
          styles.picks,
          slot === 'primary' ? undefined : styles.wide
        )}
      >
        {picks.map((pick) => (
          <PickRow
            key={keyOf(pick)}
            pick={pick}
            items={items}
            names={names}
            isTicked={ticked.has(keyOf(pick))}
            onToggle={onToggle}
          />
        ))}
      </div>
    </section>
  );
}

interface SetViewProps {
  seriesId: number;
  set: SetName;
  items: Map<string, ArtworkItem>;
  names: Map<string, string>;
  onBack: () => void;
  onOpen: (set: SetName) => void;
  onApply: (order: SetOrder) => void;
  onModalClose: () => void;
}

function SetView({
  seriesId,
  set,
  items,
  names,
  onBack,
  onOpen,
  onApply,
  onModalClose,
}: SetViewProps) {
  const { data, error, isLoading } = useArtworkSet(seriesId, set);
  // What was changed from how the ticks start.
  const [follow, setFollow] = useState(false);
  const [changed, setChanged] = useState<Map<string, boolean>>(new Map());

  const ticked = useMemo(
    () =>
      new Set(
        (data?.picks ?? [])
          .filter(
            (pick) => changed.get(keyOf(pick)) ?? !(pick.picked || pick.unsure)
          )
          .map(keyOf)
      ),
    [data, changed]
  );

  const handleToggle = useCallback(
    (key: string) =>
      setChanged((before) => new Map(before).set(key, !ticked.has(key))),
    [ticked]
  );
  const handleToggleAll = useCallback((picks: SetPick[], isTicked: boolean) => {
    setChanged((before) => {
      const after = new Map(before);

      picks.forEach((pick) => after.set(keyOf(pick), isTicked));

      return after;
    });
  }, []);
  const handleApplyPress = useCallback(() => {
    onApply({
      setKind: set.kind,
      setId: set.id,
      picks: (data?.picks ?? [])
        .filter((pick) => ticked.has(keyOf(pick)))
        .map(({ itemId, slot }) => ({ itemId, slot })),
      follow,
    });
  }, [onApply, set, data, ticked, follow]);
  const handleFollowChange = useCallback(
    () => setFollow((isFollowed) => !isFollowed),
    []
  );
  const boxset = data?.boxset;
  const handleBoxsetPress = useCallback(() => {
    if (boxset) {
      onOpen({ kind: 'boxset', id: boxset, title: null });
    }
  }, [onOpen, boxset]);

  const groups = GROUPS.map(([slot, label]) => ({
    slot,
    label,
    picks: (data?.picks ?? []).filter((pick) => pick.slot === slot),
  })).filter(({ picks }) => picks.length);

  return (
    <>
      <ModalBody>
        {isLoading ? <LoadingIndicator /> : null}
        {error ? (
          <Alert kind={kinds.DANGER}>{getErrorMessage(error)}</Alert>
        ) : null}
        {data ? (
          <>
            <p className={styles.about}>
              {translate('ArtworkSetBy', { creator: data.creator })}
              {data.description ? ` \u00b7 ${data.description}` : ''}
            </p>
            {boxset ? (
              <Alert kind={kinds.INFO}>
                {translate('ArtworkSetInBoxset')}
                <Button className={styles.boxset} onPress={handleBoxsetPress}>
                  {translate('ArtworkSetOpenBoxset')}
                </Button>
              </Alert>
            ) : null}
            {data.sets > 1 ? (
              <p className={styles.about}>
                {translate('ArtworkSetIsBoxset', { count: data.sets })}
              </p>
            ) : null}
            {data.picks.some(({ picked }) => picked) ? (
              <Alert kind={kinds.INFO}>
                {translate('ArtworkSetPickedHelp')}
              </Alert>
            ) : null}
            {data.picks.length ? null : (
              <Alert kind={kinds.INFO}>{translate('ArtworkSetNoPlace')}</Alert>
            )}
          </>
        ) : null}
        {groups.map(({ slot, label, picks }) => (
          <PickGroup
            key={slot}
            slot={slot}
            label={label}
            picks={picks}
            ticked={ticked}
            items={items}
            names={names}
            onToggle={handleToggle}
            onToggleAll={handleToggleAll}
          />
        ))}
        {data?.picks.length ? (
          <label className={styles.follow}>
            <input
              type="checkbox"
              checked={follow}
              onChange={handleFollowChange}
            />
            <span>
              <strong>{translate('ArtworkSetFollow')}</strong>
              <span className={styles.facts}>
                {translate('ArtworkSetFollowHelp')}
              </span>
            </span>
          </label>
        ) : null}
      </ModalBody>
      <ModalFooter>
        <Button className={styles.back} onPress={onBack}>
          {translate('ArtworkSetBack')}
        </Button>
        <Button onPress={onModalClose}>{translate('Cancel')}</Button>
        <Button
          kind={kinds.PRIMARY}
          isDisabled={!ticked.size}
          onPress={handleApplyPress}
        >
          {translate('ArtworkSetApply', { count: ticked.size })}
        </Button>
      </ModalFooter>
    </>
  );
}

interface ArtworkSetsModalProps {
  seriesId: number;
  items: Map<string, ArtworkItem>;
  names: Map<string, string>;
  onApply: (order: SetOrder) => void;
  onModalClose: () => void;
}

function ArtworkSetsModal({
  seriesId,
  items,
  names,
  onApply,
  onModalClose,
}: ArtworkSetsModalProps) {
  const [set, setSet] = useState<SetName | null>(null);
  const handleBack = useCallback(() => setSet(null), []);

  return (
    <Modal isOpen={true} size={sizes.EXTRA_LARGE} onModalClose={onModalClose}>
      <ModalContent onModalClose={onModalClose}>
        <ModalHeader>
          {set
            ? set.title ??
              translate(
                set.kind === 'boxset' ? 'ArtworkBoxset' : 'ArtworkSetUntitled'
              )
            : translate('ArtworkSets')}
        </ModalHeader>
        {set ? (
          <SetView
            key={`${set.kind}/${set.id}`}
            seriesId={seriesId}
            set={set}
            items={items}
            names={names}
            onBack={handleBack}
            onOpen={setSet}
            onApply={onApply}
            onModalClose={onModalClose}
          />
        ) : (
          <>
            <ModalBody>
              <SetList seriesId={seriesId} onOpen={setSet} />
            </ModalBody>
            <ModalFooter>
              <Button onPress={onModalClose}>{translate('Close')}</Button>
            </ModalFooter>
          </>
        )}
      </ModalContent>
    </Modal>
  );
}

export default ArtworkSetsModal;
