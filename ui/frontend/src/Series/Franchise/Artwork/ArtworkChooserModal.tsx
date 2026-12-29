// Sonoko: the pictures an item can have. Choosing one makes it the preferred image in Shoko, so everything that takes
// its pictures from the same entry changes with it; the window says what before anything is changed. An item can have a
// picture of its own instead, which Sonoko keeps.
import classNames from 'classnames';
import React, { useCallback, useEffect, useRef, useState } from 'react';
import Alert from 'Components/Alert';
import Button from 'Components/Link/Button';
import Link from 'Components/Link/Link';
import SpinnerButton from 'Components/Link/SpinnerButton';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import Modal from 'Components/Modal/Modal';
import ModalBody from 'Components/Modal/ModalBody';
import ModalContent from 'Components/Modal/ModalContent';
import ModalFooter from 'Components/Modal/ModalFooter';
import ModalHeader from 'Components/Modal/ModalHeader';
import { kinds, sizes } from 'Helpers/Props';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import translate from 'Utilities/String/translate';
import { LABELS } from './ArtworkPicture';
import ArtworkSeasonMatch from './ArtworkSeasonMatch';
import { ArtworkItem, ArtworkSlot, SUPPLIED } from './useArtwork';
import {
  ArtworkCandidate,
  ArtworkResult,
  ArtworkSite,
  useArtworkCandidates,
  useArtworkSources,
  useChooseArtwork,
  useShareArtwork,
} from './useArtworkChange';
import styles from './ArtworkChooserModal.module.css';

const CHOICE_SLOTS: ArtworkSlot[] = [
  'primary',
  'backdrop',
  'logo',
  'thumb',
  'banner',
  'art',
  'disc',
  'still',
];

// The shape each is shown in. A logo can be any.
const RATIOS: Partial<Record<ArtworkSlot, number>> = {
  primary: 2 / 3,
  backdrop: 16 / 9,
  thumb: 16 / 9,
  banner: 1000 / 185,
  art: 16 / 9,
  disc: 1,
  still: 16 / 9,
};

// TMDB alone can have hundreds, each loaded in full.
const SHOWN = 40;

// The tab of what Shoko has. The others go by their site's key.
const SHOKO = 'shoko';

interface Pick extends ArtworkCandidate {
  creator?: string | null;
  season?: number | null;
  /** Set for a picture of another site. */
  remote?: { source: string; id: string };
}

interface Upload {
  file: File;
  url: string;
  width?: number;
  height?: number;
}

function isWrongShape(
  slot: ArtworkSlot,
  width?: number | null,
  height?: number | null
) {
  const ratio = RATIOS[slot];

  return !!(
    ratio &&
    width &&
    height &&
    Math.abs(width / height / ratio - 1) > 0.1
  );
}

interface SlotButtonProps {
  slot: ArtworkSlot;
  isSelected: boolean;
  isDisabled: boolean;
  onSelect: (slot: ArtworkSlot) => void;
}

function SlotButton({
  slot,
  isSelected,
  isDisabled,
  onSelect,
}: SlotButtonProps) {
  const handlePress = useCallback(() => onSelect(slot), [onSelect, slot]);

  return (
    <Button
      kind={isSelected ? kinds.PRIMARY : kinds.DEFAULT}
      aria-pressed={isSelected}
      isDisabled={isDisabled}
      onPress={handlePress}
    >
      {translate(LABELS[slot])}
    </Button>
  );
}

interface ScopeButtonProps {
  isOwn: boolean;
  isSelected: boolean;
  isDisabled: boolean;
  onSelect: (isOwn: boolean) => void;
}

function ScopeButton({
  isOwn,
  isSelected,
  isDisabled,
  onSelect,
}: ScopeButtonProps) {
  const handlePress = useCallback(() => onSelect(isOwn), [onSelect, isOwn]);

  return (
    <Button
      kind={isSelected ? kinds.PRIMARY : kinds.DEFAULT}
      aria-pressed={isSelected}
      isDisabled={isDisabled}
      onPress={handlePress}
    >
      {translate(isOwn ? 'ArtworkOnlyThis' : 'ArtworkSameForAll')}
    </Button>
  );
}

interface SourceButtonProps {
  source: string;
  name: string;
  count?: number;
  isSelected: boolean;
  isDisabled: boolean;
  onSelect: (source: string) => void;
}

function SourceButton({
  source,
  name,
  count,
  isSelected,
  isDisabled,
  onSelect,
}: SourceButtonProps) {
  const handlePress = useCallback(() => onSelect(source), [onSelect, source]);

  return (
    <Button
      kind={isSelected ? kinds.PRIMARY : kinds.DEFAULT}
      aria-pressed={isSelected}
      isDisabled={isDisabled}
      onPress={handlePress}
    >
      {count === undefined ? name : `${name} (${count})`}
    </Button>
  );
}

interface ChoiceProps {
  candidate: Pick;
  isSelected: boolean;
  onSelect: (candidate: Pick) => void;
}

function Choice({ candidate, isSelected, onSelect }: ChoiceProps) {
  const { source, language, width, height, available, preferred, url } =
    candidate;
  const handleClick = useCallback(
    () => onSelect(candidate),
    [onSelect, candidate]
  );
  const facts = [
    candidate.remote ? candidate.creator : source,
    typeof candidate.season === 'number'
      ? translate('SeasonNumberToken', { seasonNumber: candidate.season })
      : null,
    language?.toUpperCase(),
    width && height ? `${width} × ${height}` : null,
  ].filter(Boolean);

  return (
    <button
      type="button"
      className={classNames(styles.choice, isSelected && styles.selected)}
      aria-pressed={isSelected}
      onClick={handleClick}
    >
      {available ? (
        <img src={`${window.Sonoko.urlBase}${url}`} alt="" loading="lazy" />
      ) : (
        <span className={styles.notHeld}>
          {translate('ArtworkNotDownloaded')}
        </span>
      )}
      <span className={styles.facts}>
        {facts.join(' · ')}
        {preferred ? <strong>{translate('ArtworkPreferredNow')}</strong> : null}
      </span>
    </button>
  );
}

interface ChoicesProps {
  slot: ArtworkSlot;
  choices: readonly Pick[];
  selected: string | null;
  onSelect: (candidate: Pick) => void;
}

function Choices({ slot, choices, selected, onSelect }: ChoicesProps) {
  const [shown, setShown] = useState(SHOWN);
  const handleMorePress = useCallback(
    () => setShown((count) => count + SHOWN),
    []
  );

  if (!choices.length) {
    return <Alert kind={kinds.INFO}>{translate('ArtworkNoChoices')}</Alert>;
  }

  return (
    <>
      <div className={classNames(styles.choices, styles[slot])}>
        {choices.slice(0, shown).map((candidate) => (
          <Choice
            key={candidate.uid}
            candidate={candidate}
            isSelected={selected === candidate.uid}
            onSelect={onSelect}
          />
        ))}
      </div>
      {choices.length > shown ? (
        <Button onPress={handleMorePress}>
          {translate('ArtworkShowMore', { count: choices.length - shown })}
        </Button>
      ) : null}
    </>
  );
}

function picksOf(site: ArtworkSite): Pick[] {
  return site.images.map((image) => ({
    ...image,
    uid: `${site.source}/${image.id}`,
    source: site.name,
    available: true,
    preferred: false,
    remote: { source: site.source, id: image.id },
  }));
}

interface SourcesProps {
  seriesId: number;
  item: ArtworkItem;
  slot: ArtworkSlot;
  selected: string | null;
  isDisabled: boolean;
  onSelect: (candidate: Pick) => void;
}

function Sources({
  seriesId,
  item,
  slot,
  selected,
  isDisabled,
  onSelect,
}: SourcesProps) {
  const [source, setSource] = useState(SHOKO);
  const held = useArtworkCandidates(seriesId, item.id, slot);
  const remote = useArtworkSources(seriesId, item.id, slot);
  const sites = remote.data?.sources ?? [];
  const site = sites.find((known) => known.source === source);
  const season = remote.data?.season;

  const renderChoices = () => {
    if (source === SHOKO) {
      if (held.isLoading) {
        return <LoadingIndicator />;
      }

      if (held.error) {
        return <Alert kind={kinds.DANGER}>{getErrorMessage(held.error)}</Alert>;
      }

      return (
        <Choices
          key={source}
          slot={slot}
          choices={held.data ?? []}
          selected={selected}
          onSelect={onSelect}
        />
      );
    }

    if (!site) {
      return null;
    }

    if (site.state === 'off') {
      return (
        <Alert kind={kinds.INFO}>
          {translate('ArtworkSiteOff', { name: site.name })}{' '}
          <Link to="/settings/general">{translate('ArtworkSiteSettings')}</Link>
        </Alert>
      );
    }

    if (site.state === 'failed') {
      return <Alert kind={kinds.DANGER}>{site.message}</Alert>;
    }

    if (!remote.data?.matched) {
      return <Alert kind={kinds.INFO}>{translate('ArtworkSiteNoMatch')}</Alert>;
    }

    return (
      <>
        {season ? (
          <ArtworkSeasonMatch
            seriesId={seriesId}
            season={season}
            isDisabled={isDisabled}
          />
        ) : null}
        <Choices
          key={source}
          slot={slot}
          choices={picksOf(site)}
          selected={selected}
          onSelect={onSelect}
        />
      </>
    );
  };

  return (
    <>
      <div className={styles.slots} role="group">
        <SourceButton
          source={SHOKO}
          name="Shoko"
          count={held.data?.length}
          isSelected={source === SHOKO}
          isDisabled={isDisabled}
          onSelect={setSource}
        />
        {sites.map((known) => (
          <SourceButton
            key={known.source}
            source={known.source}
            name={known.name}
            count={known.state === 'ok' ? known.images.length : undefined}
            isSelected={source === known.source}
            isDisabled={isDisabled}
            onSelect={setSource}
          />
        ))}
      </div>
      {remote.error ? (
        <Alert kind={kinds.WARNING}>{getErrorMessage(remote.error)}</Alert>
      ) : null}
      {renderChoices()}
    </>
  );
}

interface ArtworkChooserModalProps {
  seriesId: number;
  item: ArtworkItem;
  initialSlot: ArtworkSlot;
  names: Map<string, string>;
  /** Every item of the page, by its ID. */
  items: Map<string, ArtworkItem>;
  onDone: (result: ArtworkResult) => void;
  onModalClose: () => void;
}

function ArtworkChooserModal({
  seriesId,
  item,
  initialSlot,
  names,
  items,
  onDone,
  onModalClose,
}: ArtworkChooserModalProps) {
  const [slot, setSlot] = useState(initialSlot);
  const [candidate, setCandidate] = useState<Pick | null>(null);
  const [upload, setUpload] = useState<Upload | null>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const {
    mutate,
    isPending: isChoosing,
    error: chooseError,
    reset,
  } = useChooseArtwork(seriesId);
  const {
    mutate: share,
    isPending: isSharing,
    error: shareError,
  } = useShareArtwork(seriesId);
  const isPending = isChoosing || isSharing;
  const error = chooseError ?? shareError;
  const hasOwn = !!item.own[slot];
  const [wantsOwn, setWantsOwn] = useState(false);
  // One that has its own is only given another, or goes back to the shared one.
  const isSupplied = SUPPLIED.includes(slot);
  const isOwn = !isSupplied || hasOwn || wantsOwn;

  const uploadUrl = upload?.url;

  useEffect(
    () => () => {
      if (uploadUrl) {
        URL.revokeObjectURL(uploadUrl);
      }
    },
    [uploadUrl]
  );

  const handleSlotPress = useCallback(
    (newSlot: ArtworkSlot) => {
      setSlot(newSlot);
      setCandidate(null);
      setUpload(null);
      reset();
    },
    [reset]
  );

  const handleSelect = useCallback(
    (newCandidate: Pick) => {
      setCandidate(newCandidate);
      setUpload(null);
      reset();
    },
    [reset]
  );

  const handleFileChange = useCallback(
    (event: React.ChangeEvent<HTMLInputElement>) => {
      const file = event.target.files?.[0];

      // The same file can be chosen again after another.
      event.target.value = '';

      if (file) {
        setUpload({ file, url: URL.createObjectURL(file) });
        setCandidate(null);
        reset();
      }
    },
    [reset]
  );

  const handleUploadPress = useCallback(() => fileInput.current?.click(), []);

  const handleNewLoad = useCallback(
    ({ currentTarget }: React.SyntheticEvent<HTMLImageElement>) => {
      const { naturalWidth: width, naturalHeight: height } = currentTarget;

      setUpload((file) => file && { ...file, width, height });
    },
    []
  );

  const handleApplyPress = useCallback(() => {
    const place = { itemId: item.id, slot, own: isOwn };
    const options = { onSuccess: onDone };

    if (upload) {
      mutate({ ...place, file: upload.file }, options);
    } else if (candidate?.remote) {
      mutate({ ...place, remote: candidate.remote }, options);
    } else if (candidate) {
      mutate({ ...place, uid: candidate.uid }, options);
    }
  }, [item.id, slot, isOwn, upload, candidate, mutate, onDone]);

  const handleSharePress = useCallback(() => {
    share({ itemId: item.id, slot }, { onSuccess: onDone });
  }, [item.id, slot, share, onDone]);

  const label = translate(LABELS[slot]);
  // A season usually keeps no backdrop, so one chosen for its show leaves it alone.
  const canHave = (other?: ArtworkItem) => !!other?.slots.includes(slot);
  const sharing = item.sharedWith.filter((id) => {
    const other = items.get(id);

    return canHave(other) && !other?.own[slot];
  });
  // The same show or film in another library.
  const twins = [...items.values()].filter(
    (other) =>
      item.place.main !== null &&
      other.id !== item.id &&
      canHave(other) &&
      other.place.kind === item.place.kind &&
      other.place.main === item.place.main
  );
  const alsoChanged = isOwn ? twins.map(({ id }) => id) : sharing;
  const inTheWay = item.inTheWay?.[slot];
  const canHaveOwn =
    isSupplied &&
    !!item.place.main &&
    (sharing.length > 0 || item.preferred !== 'on');
  const current = item.images[slot]?.[0];
  const chosenUrl =
    upload?.url ??
    (candidate?.available
      ? `${window.Sonoko.urlBase}${candidate.url}`
      : undefined);
  const size = upload ?? candidate;

  return (
    <Modal
      isOpen={true}
      size={sizes.EXTRA_LARGE}
      closeOnBackgroundClick={!isPending}
      onModalClose={onModalClose}
    >
      <ModalContent onModalClose={onModalClose}>
        <ModalHeader>
          {translate('ArtworkChooseFor', { name: item.name ?? '' })}
        </ModalHeader>

        <ModalBody>
          <div className={styles.slots} role="group">
            {CHOICE_SLOTS.filter((name) => item.slots.includes(name)).map(
              (name) => (
                <SlotButton
                  key={name}
                  slot={name}
                  isSelected={name === slot}
                  isDisabled={isPending}
                  onSelect={handleSlotPress}
                />
              )
            )}
          </div>

          {hasOwn ? (
            <Alert kind={kinds.INFO}>
              {translate(isSupplied ? 'ArtworkHasOwn' : 'ArtworkHasKept')}
              <SpinnerButton
                className={styles.share}
                isSpinning={isSharing}
                isDisabled={isPending}
                onPress={handleSharePress}
              >
                {translate(isSupplied ? 'ArtworkUseShared' : 'ArtworkTakeOff')}
              </SpinnerButton>
            </Alert>
          ) : null}

          {canHaveOwn && !hasOwn ? (
            <div className={styles.slots} role="group">
              {[false, true].map((own) => (
                <ScopeButton
                  key={String(own)}
                  isOwn={own}
                  isSelected={own === isOwn}
                  isDisabled={isPending}
                  onSelect={setWantsOwn}
                />
              ))}
            </div>
          ) : null}

          {isOwn && !hasOwn ? (
            <Alert kind={kinds.INFO}>
              {translate(isSupplied ? 'ArtworkOwnHelp' : 'ArtworkKeptHelp')}
            </Alert>
          ) : null}

          {inTheWay ? (
            <Alert kind={kinds.WARNING}>
              {translate('ArtworkInTheWay', { file: inTheWay })}
            </Alert>
          ) : null}

          {alsoChanged.length ? (
            <Alert kind={kinds.INFO}>
              {translate(isOwn ? 'ArtworkAlsoOwn' : 'ArtworkAlsoChanges', {
                items: alsoChanged.map((id) => names.get(id) ?? id).join(', '),
              })}
            </Alert>
          ) : null}

          {item.preferred === 'off' && !isOwn ? (
            <Alert kind={kinds.WARNING}>{translate('ArtworkWontLast')}</Alert>
          ) : null}

          <div className={classNames(styles.compare, styles[slot])}>
            <figure>
              {current ? (
                <img src={`${window.Sonoko.urlBase}${current.url}`} alt="" />
              ) : (
                <span className={styles.notHeld}>
                  {translate('ArtworkNone')}
                </span>
              )}
              <figcaption>{translate('ArtworkNow')}</figcaption>
            </figure>
            <figure>
              {chosenUrl ? (
                <img src={chosenUrl} alt="" onLoad={handleNewLoad} />
              ) : (
                <span className={styles.notHeld}>
                  {translate(
                    candidate ? 'ArtworkNotDownloaded' : 'ArtworkPickBelow'
                  )}
                </span>
              )}
              <figcaption>{translate('ArtworkNew')}</figcaption>
            </figure>
          </div>

          {isWrongShape(slot, size?.width, size?.height) ? (
            <Alert kind={kinds.WARNING}>
              {translate('ArtworkWrongShape', {
                label: label.toLowerCase(),
              })}
            </Alert>
          ) : null}

          <Sources
            key={slot}
            seriesId={seriesId}
            item={item}
            slot={slot}
            selected={candidate?.uid ?? null}
            isDisabled={isPending}
            onSelect={handleSelect}
          />
        </ModalBody>

        <ModalFooter>
          {error ? (
            <div className={styles.error} role="alert">
              {getErrorMessage(error, translate('ArtworkFailed'))}
            </div>
          ) : null}
          <input
            ref={fileInput}
            className={styles.file}
            type="file"
            accept="image/jpeg,image/png,image/webp"
            aria-label={translate('ArtworkUpload')}
            onChange={handleFileChange}
          />
          <Button isDisabled={isPending} onPress={handleUploadPress}>
            {translate('ArtworkUpload')}
          </Button>
          <Button isDisabled={isPending} onPress={onModalClose}>
            {translate('Cancel')}
          </Button>
          <SpinnerButton
            kind={kinds.PRIMARY}
            isSpinning={isChoosing}
            isDisabled={isPending || (!candidate && !upload)}
            onPress={handleApplyPress}
          >
            {translate('ArtworkUse')}
          </SpinnerButton>
        </ModalFooter>
      </ModalContent>
    </Modal>
  );
}

export default ArtworkChooserModal;
