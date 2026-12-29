// Sonoko: the pictures an item can have. Choosing one makes it the preferred image in Shoko, so everything that takes
// its pictures from the same entry changes with it; the window says what before anything is changed. An item can have a
// picture of its own instead, which Sonoko keeps.
import classNames from 'classnames';
import React, { useCallback, useEffect, useRef, useState } from 'react';
import Alert from 'Components/Alert';
import Button from 'Components/Link/Button';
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
import { ArtworkItem, ArtworkSlot } from './useArtwork';
import {
  ArtworkCandidate,
  ArtworkResult,
  useArtworkCandidates,
  useChooseArtwork,
  useShareArtwork,
} from './useArtworkChange';
import styles from './ArtworkChooserModal.module.css';

export type ChoiceSlot = 'primary' | 'backdrop' | 'logo';

export const CHOICE_SLOTS: ChoiceSlot[] = ['primary', 'backdrop', 'logo'];

export function isChoiceSlot(slot: ArtworkSlot): slot is ChoiceSlot {
  return CHOICE_SLOTS.some((choice) => choice === slot);
}

const SLOT_LABELS: Record<ChoiceSlot, string> = {
  primary: 'ArtworkPoster',
  backdrop: 'ArtworkBackdrop',
  logo: 'ArtworkLogo',
};

// The shape each is shown in. A logo can be any.
const RATIOS: Partial<Record<ChoiceSlot, number>> = {
  primary: 2 / 3,
  backdrop: 16 / 9,
};

// TMDB alone can have hundreds, each loaded in full.
const SHOWN = 40;

interface Upload {
  file: File;
  url: string;
  width?: number;
  height?: number;
}

function isWrongShape(
  slot: ChoiceSlot,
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
  slot: ChoiceSlot;
  isSelected: boolean;
  isDisabled: boolean;
  onSelect: (slot: ChoiceSlot) => void;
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
      {translate(SLOT_LABELS[slot])}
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

interface ChoiceProps {
  candidate: ArtworkCandidate;
  isSelected: boolean;
  onSelect: (candidate: ArtworkCandidate) => void;
}

function Choice({ candidate, isSelected, onSelect }: ChoiceProps) {
  const { source, language, width, height, available, preferred, url } =
    candidate;
  const handleClick = useCallback(
    () => onSelect(candidate),
    [onSelect, candidate]
  );
  const facts = [
    source,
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
  seriesId: number;
  item: ArtworkItem;
  slot: ChoiceSlot;
  selected: string | null;
  onSelect: (candidate: ArtworkCandidate) => void;
}

function Choices({ seriesId, item, slot, selected, onSelect }: ChoicesProps) {
  const [shown, setShown] = useState(SHOWN);
  const handleMorePress = useCallback(
    () => setShown((count) => count + SHOWN),
    []
  );
  const { data, error, isLoading } = useArtworkCandidates(
    seriesId,
    item.id,
    slot
  );

  if (isLoading) {
    return <LoadingIndicator />;
  }

  if (error) {
    return <Alert kind={kinds.DANGER}>{getErrorMessage(error)}</Alert>;
  }

  if (!data?.length) {
    return <Alert kind={kinds.INFO}>{translate('ArtworkNoChoices')}</Alert>;
  }

  return (
    <>
      <div className={classNames(styles.choices, styles[slot])}>
        {data.slice(0, shown).map((candidate) => (
          <Choice
            key={candidate.uid}
            candidate={candidate}
            isSelected={selected === candidate.uid}
            onSelect={onSelect}
          />
        ))}
      </div>
      {data.length > shown ? (
        <Button onPress={handleMorePress}>
          {translate('ArtworkShowMore', { count: data.length - shown })}
        </Button>
      ) : null}
    </>
  );
}

interface ArtworkChooserModalProps {
  seriesId: number;
  item: ArtworkItem;
  initialSlot: ChoiceSlot;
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
  const [candidate, setCandidate] = useState<ArtworkCandidate | null>(null);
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
  const isOwn = hasOwn || wantsOwn;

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
    (newSlot: ChoiceSlot) => {
      setSlot(newSlot);
      setCandidate(null);
      setUpload(null);
      reset();
    },
    [reset]
  );

  const handleSelect = useCallback(
    (newCandidate: ArtworkCandidate) => {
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
    } else if (candidate) {
      mutate({ ...place, uid: candidate.uid }, options);
    }
  }, [item.id, slot, isOwn, upload, candidate, mutate, onDone]);

  const handleSharePress = useCallback(() => {
    share({ itemId: item.id, slot }, { onSuccess: onDone });
  }, [item.id, slot, share, onDone]);

  const label = translate(SLOT_LABELS[slot]);
  // A season usually keeps no backdrop, so one chosen for its show leaves it alone.
  const canHave = (other?: ArtworkItem) => !!other?.slots.includes(slot);
  const sharing = item.sharedWith.filter((id) => {
    const other = items.get(id);

    return canHave(other) && !other?.own[slot];
  });
  // The same show or film in another library.
  const twins = [...items.values()].filter(
    (other) =>
      other.id !== item.id &&
      canHave(other) &&
      other.place.kind === item.place.kind &&
      other.place.main === item.place.main
  );
  const alsoChanged = isOwn ? twins.map(({ id }) => id) : sharing;
  const inTheWay = item.inTheWay?.[slot];
  const canHaveOwn =
    !!item.place.main && (sharing.length > 0 || item.preferred !== 'on');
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
              {translate('ArtworkHasOwn')}
              <SpinnerButton
                className={styles.share}
                isSpinning={isSharing}
                isDisabled={isPending}
                onPress={handleSharePress}
              >
                {translate('ArtworkUseShared')}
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
            <Alert kind={kinds.INFO}>{translate('ArtworkOwnHelp')}</Alert>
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

          <Choices
            key={slot}
            seriesId={seriesId}
            item={item}
            slot={slot}
            selected={candidate?.uid ?? null}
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
