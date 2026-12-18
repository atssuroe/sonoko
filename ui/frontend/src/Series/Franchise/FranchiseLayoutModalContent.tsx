// Sonoko: the Layout editor. Every change is an override the franchise engine applies on each recompute.
import React, { useCallback, useMemo, useRef, useState } from 'react';
import Alert from 'Components/Alert';
import FormInput from 'Components/Form/FormInput';
import Icon from 'Components/Icon';
import Label from 'Components/Label';
import Button from 'Components/Link/Button';
import IconButton from 'Components/Link/IconButton';
import Link from 'Components/Link/Link';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import Menu from 'Components/Menu/Menu';
import MenuButton from 'Components/Menu/MenuButton';
import MenuContent from 'Components/Menu/MenuContent';
import MenuItem from 'Components/Menu/MenuItem';
import MenuItemSeparator from 'Components/Menu/MenuItemSeparator';
import ConfirmModal from 'Components/Modal/ConfirmModal';
import ModalBody from 'Components/Modal/ModalBody';
import ModalContent from 'Components/Modal/ModalContent';
import ModalFooter from 'Components/Modal/ModalFooter';
import ModalHeader from 'Components/Modal/ModalHeader';
import { align, icons, inputTypes, kinds } from 'Helpers/Props';
import { FranchiseLink, Season } from 'Series/Series';
import { useSingleSeries } from 'Series/useSeries';
import { InputChanged } from 'typings/inputs';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import getSeriesPath from 'Utilities/Series/getSeriesPath';
import translate from 'Utilities/String/translate';
import { kindName, relationName } from './franchise';
import {
  FranchiseOverride,
  LayoutStep,
  OverrideAction,
  useChangeLayout,
  useFranchiseOverrides,
} from './useFranchiseLayout';
import styles from './FranchiseLayoutModalContent.module.css';

type TitleOf = (aid: number | null | undefined) => string;

/** What an override does, in words. */
export function describeOverride(item: FranchiseOverride, titleOf: TitleOf) {
  const title = titleOf(item.aid);
  const action = item.action as Partial<
    Record<string, Record<string, unknown>>
  >;

  if (action.order) {
    return translate('OverrideOrder', {
      title,
      after: titleOf(action.order.after_aid as number),
    });
  }

  if (action.main_line) {
    return translate(
      action.main_line.on ? 'OverrideMainLineOn' : 'OverrideMainLineOff',
      { title }
    );
  }

  if (action.merge_display) {
    return translate('OverrideMergeDisplay', {
      title,
      into: titleOf(action.merge_display.into_aid as number),
    });
  }

  if (action.hide) {
    return translate('OverrideHide', { title });
  }

  if (action.pin) {
    return translate('OverridePin', { title });
  }

  if (action.detach) {
    return translate('OverrideDetach', { title });
  }

  if (action.cut_edge) {
    return translate('OverrideCutEdge', {
      title,
      related: titleOf(action.cut_edge.related_aid as number),
    });
  }

  if (action.title) {
    return translate('OverrideTitle', { text: action.title.text as string });
  }

  return item.kind;
}

function MergeTargetItem({
  aid,
  title,
  onPress,
}: {
  aid: number;
  title: string;
  onPress: (aid: number) => void;
}) {
  const handlePress = useCallback(() => onPress(aid), [aid, onPress]);

  return (
    <MenuItem onPress={handlePress}>
      {translate('ShowInside', { title })}
    </MenuItem>
  );
}

function OutsideRow({
  link,
  isChanging,
  onPin,
  onNavigate,
}: {
  link: FranchiseLink;
  isChanging: boolean;
  onPin: (aid: number) => void;
  onNavigate: () => void;
}) {
  const handlePress = useCallback(
    () => onPin(link.relatedAid),
    [link.relatedAid, onPin]
  );

  return (
    <div className={styles.entry}>
      <div className={styles.entryInfo}>
        <div className={styles.entryTitle}>
          {link.relatedTitle || `a${link.relatedAid}`}
        </div>
        <div className={styles.badges}>
          <Label>{relationName(link.type)}</Label>
          {link.relatedSeriesId ? (
            <Link
              to={getSeriesPath({
                id: link.relatedSeriesId,
                titleSlug: String(link.relatedSeriesId),
              })}
              onPress={onNavigate}
            >
              {translate('InAnotherFranchise')}
            </Link>
          ) : null}
          <span className={styles.aid}>a{link.relatedAid}</span>
        </div>
      </div>
      <div className={styles.actions}>
        <Button isDisabled={isChanging} onPress={handlePress}>
          {translate('PinIntoFranchise')}
        </Button>
      </div>
    </div>
  );
}

function OverrideRow({
  item,
  isChanging,
  titleOf,
  onRemove,
}: {
  item: FranchiseOverride;
  isChanging: boolean;
  titleOf: TitleOf;
  onRemove: (id: number) => void;
}) {
  const handleRemove = useCallback(
    () => onRemove(item.id),
    [item.id, onRemove]
  );

  return (
    <div className={styles.override}>
      <span className={styles.overrideText}>
        {describeOverride(item, titleOf)}
      </span>
      {item.orphaned ? (
        <Label
          kind={kinds.WARNING}
          title={translate('OrphanedOverrideHelpText')}
        >
          {translate('Orphaned')}
        </Label>
      ) : null}
      <IconButton
        name={icons.REMOVE}
        title={translate('RemoveOverride')}
        aria-label={translate('RemoveOverride')}
        isDisabled={isChanging}
        onPress={handleRemove}
      />
    </div>
  );
}

interface EntryRowProps {
  entry: Season;
  index: number;
  count: number;
  others: Season[];
  isChanging: boolean;
  titleOf: TitleOf;
  onMove: (entry: Season, direction: -1 | 1) => void;
  onToggleMainLine: (entry: Season) => void;
  onToggleHidden: (entry: Season) => void;
  onMerge: (entry: Season, intoAid: number | null) => void;
  onDetach: (entry: Season) => void;
}

function EntryRow({
  entry,
  index,
  count,
  others,
  isChanging,
  titleOf,
  onMove,
  onToggleMainLine,
  onToggleHidden,
  onMerge,
  onDetach,
}: EntryRowProps) {
  const { aid, kind, relationBadge, mainLineSeason, hidden, mergedIntoAid } =
    entry;
  const kindLabel = kindName(kind);
  const relationLabel = relationName(relationBadge);
  const title = titleOf(aid);
  const targets = others.filter(
    (other) => other.aid !== aid && !other.hidden && other.mergedIntoAid == null
  );

  const handleMoveEarlier = useCallback(
    () => onMove(entry, -1),
    [entry, onMove]
  );
  const handleMoveLater = useCallback(() => onMove(entry, 1), [entry, onMove]);
  const handleMainLine = useCallback(
    () => onToggleMainLine(entry),
    [entry, onToggleMainLine]
  );
  const handleHidden = useCallback(
    () => onToggleHidden(entry),
    [entry, onToggleHidden]
  );
  const handleUnmerge = useCallback(
    () => onMerge(entry, null),
    [entry, onMerge]
  );
  const handleMergeInto = useCallback(
    (intoAid: number) => onMerge(entry, intoAid),
    [entry, onMerge]
  );
  const handleDetach = useCallback(() => onDetach(entry), [entry, onDetach]);

  return (
    <div className={hidden ? styles.entryHidden : styles.entry}>
      <span className={styles.position}>{index + 1}</span>

      <div className={styles.entryInfo}>
        <div className={styles.entryTitle}>{title}</div>
        <div className={styles.badges}>
          {kindLabel ? <Label kind={kinds.INFO}>{kindLabel}</Label> : null}
          {mainLineSeason ? (
            <Label kind={kinds.PRIMARY}>
              {/* Sonoko: on the main line; its position there is never shown. */}
              {translate('MainLine')}
            </Label>
          ) : null}
          {relationLabel ? <Label>{relationLabel}</Label> : null}
          {hidden ? (
            <Label kind={kinds.WARNING}>{translate('Hidden')}</Label>
          ) : null}
          {mergedIntoAid ? (
            <Label kind={kinds.DEFAULT}>
              {translate('ShownInside', { title: titleOf(mergedIntoAid) })}
            </Label>
          ) : null}
          <span className={styles.aid}>a{aid}</span>
        </div>
      </div>

      <div className={styles.actions}>
        <IconButton
          name={icons.SORT_ASCENDING}
          title={translate('MoveEarlier')}
          aria-label={translate('MoveEarlier')}
          isDisabled={isChanging || index === 0}
          onPress={handleMoveEarlier}
        />
        <IconButton
          name={icons.SORT_DESCENDING}
          title={translate('MoveLater')}
          aria-label={translate('MoveLater')}
          isDisabled={isChanging || index === count - 1}
          onPress={handleMoveLater}
        />

        <Menu alignMenu={align.RIGHT}>
          <MenuButton
            className={styles.menuButton}
            aria-label={translate('EntryActions', { title })}
            isDisabled={isChanging}
          >
            <Icon name={icons.ACTIONS} />
          </MenuButton>

          <MenuContent>
            <MenuItem onPress={handleMainLine}>
              {mainLineSeason
                ? translate('TakeOffMainLine')
                : translate('PutOnMainLine')}
            </MenuItem>

            <MenuItem onPress={handleHidden}>
              {hidden ? translate('ShowEntry') : translate('HideEntry')}
            </MenuItem>

            {mergedIntoAid ? (
              <MenuItem onPress={handleUnmerge}>
                {translate('ShowAsOwnEntry')}
              </MenuItem>
            ) : null}

            {!mergedIntoAid && targets.length ? (
              <>
                <MenuItemSeparator />
                {targets.map((target) => (
                  <MergeTargetItem
                    key={target.aid}
                    aid={target.aid!}
                    title={titleOf(target.aid)}
                    onPress={handleMergeInto}
                  />
                ))}
              </>
            ) : null}

            <MenuItemSeparator />

            <MenuItem onPress={handleDetach}>
              {translate('DetachEntry')}
            </MenuItem>
          </MenuContent>
        </Menu>
      </div>
    </div>
  );
}

export interface FranchiseLayoutModalContentProps {
  seriesId: number;
  onModalClose: () => void;
}

function FranchiseLayoutModalContent({
  seriesId,
  onModalClose,
}: FranchiseLayoutModalContentProps) {
  const series = useSingleSeries(seriesId);
  const { data: overrides, isFetched } = useFranchiseOverrides(seriesId);
  const { changeLayout, isChanging, changeError } = useChangeLayout(seriesId);
  const [detaching, setDetaching] = useState<Season | null>(null);
  const [pinAid, setPinAid] = useState('');

  const seasons = useMemo(() => series?.seasons ?? [], [series]);
  const links = useMemo(() => series?.links ?? [], [series]);

  // The engine's order, oldest first, hidden and merged entries included.
  const ordered = useMemo(
    () =>
      seasons
        .filter((season) => season.aid)
        .sort((a, b) => a.seasonNumber - b.seasonNumber),
    [seasons]
  );

  // Titles of entries seen while the editor is open, so an override still reads well after its entry is detached.
  const seenTitles = useRef(new Map<number, string>());

  seasons.forEach((season) => {
    if (season.aid && season.title) {
      seenTitles.current.set(season.aid, season.title);
    }
  });

  const titleOf = useCallback<TitleOf>(
    (aid) => {
      if (aid == null) {
        return translate('TheFranchise');
      }

      const season = seasons.find((s) => s.aid === aid);
      const link = links.find((l) => l.relatedAid === aid);

      return (
        season?.title ||
        link?.relatedTitle ||
        seenTitles.current.get(aid) ||
        `a${aid}`
      );
    },
    [seasons, links]
  );

  const existing = useCallback(
    (kind: string, aid: number | undefined) =>
      overrides.filter((item) => item.kind === kind && item.aid === aid),
    [overrides]
  );

  const add = (
    aid: number | undefined,
    action: OverrideAction
  ): LayoutStep => ({
    add: { aid, action },
  });

  const handleMove = useCallback(
    (entry: Season, direction: -1 | 1) => {
      const index = ordered.findIndex((season) => season.aid === entry.aid);
      const aid = entry.aid!;

      if (direction === 1) {
        const next = ordered[index + 1];

        changeLayout([add(aid, { order: { after_aid: next.aid! } })]);
      } else if (index >= 2) {
        changeLayout([
          add(aid, { order: { after_aid: ordered[index - 2].aid! } }),
        ]);
      } else {
        // There is no "first" place to name, so the first entry moves after this one.
        const first = ordered[0];

        changeLayout([add(first.aid!, { order: { after_aid: aid } })]);
      }
    },
    [ordered, changeLayout]
  );

  const handleToggleMainLine = useCallback(
    (entry: Season) => {
      const current = existing('main_line', entry.aid);

      changeLayout(
        current.length
          ? current.map((item) => ({ remove: item.id }))
          : [add(entry.aid, { main_line: { on: !entry.mainLineSeason } })]
      );
    },
    [existing, changeLayout]
  );

  const handleToggleHidden = useCallback(
    (entry: Season) => {
      changeLayout(
        entry.hidden
          ? existing('hide', entry.aid).map((item) => ({ remove: item.id }))
          : [add(entry.aid, { hide: {} })]
      );
    },
    [existing, changeLayout]
  );

  const handleMerge = useCallback(
    (entry: Season, intoAid: number | null) => {
      const steps: LayoutStep[] = existing('merge_display', entry.aid).map(
        (item) => ({ remove: item.id })
      );

      if (intoAid != null) {
        steps.push(add(entry.aid, { merge_display: { into_aid: intoAid } }));
      }

      changeLayout(steps);
    },
    [existing, changeLayout]
  );

  const handleDetachConfirm = useCallback(() => {
    if (detaching) {
      changeLayout([add(detaching.aid, { detach: { cuts: [] } })]);
    }

    setDetaching(null);
  }, [detaching, changeLayout]);

  const handleDetachCancel = useCallback(() => setDetaching(null), []);

  const handleRemoveOverride = useCallback(
    (id: number) => changeLayout([{ remove: id }]),
    [changeLayout]
  );

  const handlePin = useCallback(
    (aid: number) => {
      changeLayout([add(aid, { pin: {} })]);
    },
    [changeLayout]
  );

  const handlePinAidChange = useCallback(({ value }: InputChanged<string>) => {
    setPinAid(value);
  }, []);

  const handlePinAidPress = useCallback(() => {
    const aid = Number(pinAid.trim().replace(/^a(id:)?/i, ''));

    if (Number.isInteger(aid) && aid > 0) {
      handlePin(aid);
      setPinAid('');
    }
  }, [pinAid, handlePin]);

  const handleResetOrder = useCallback(() => {
    changeLayout(
      overrides
        .filter((item) => item.kind === 'order')
        .map((item) => ({ remove: item.id }))
    );
  }, [overrides, changeLayout]);

  const outside = useMemo(() => {
    const seen = new Set<number>();

    return links.filter((link) => {
      if (
        link.relatedSeriesId === seriesId ||
        seen.has(link.relatedAid) ||
        seasons.some((season) => season.aid === link.relatedAid)
      ) {
        return false;
      }

      seen.add(link.relatedAid);
      return true;
    });
  }, [links, seasons, seriesId]);

  if (!series) {
    return null;
  }

  const hasOrderOverrides = overrides.some((item) => item.kind === 'order');

  return (
    <ModalContent onModalClose={onModalClose}>
      <ModalHeader>
        {translate('LayoutModalHeader', { title: series.title })}
      </ModalHeader>

      <ModalBody>
        <p className={styles.intro}>{translate('LayoutHelpText')}</p>

        {changeError ? (
          <Alert kind={kinds.DANGER}>
            {getErrorMessage(changeError, translate('LayoutChangeFailed'))}
          </Alert>
        ) : null}

        <div className={styles.sectionHeading}>
          <span>{translate('Entries')}</span>
          {isChanging ? (
            <LoadingIndicator className={styles.spinner} size={16} />
          ) : null}
          {hasOrderOverrides ? (
            <Link
              className={styles.headingLink}
              isDisabled={isChanging}
              onPress={handleResetOrder}
            >
              {translate('ResetOrder')}
            </Link>
          ) : null}
        </div>

        <div className={styles.entries}>
          {ordered.map((entry, index) => (
            <EntryRow
              key={entry.aid}
              entry={entry}
              index={index}
              count={ordered.length}
              others={ordered}
              isChanging={isChanging}
              titleOf={titleOf}
              onMove={handleMove}
              onToggleMainLine={handleToggleMainLine}
              onToggleHidden={handleToggleHidden}
              onMerge={handleMerge}
              onDetach={setDetaching}
            />
          ))}
        </div>

        <div className={styles.sectionHeading}>
          {translate('RelatedOutsideFranchise')}
        </div>

        {outside.length ? (
          <div className={styles.entries}>
            {outside.map((link) => (
              <OutsideRow
                key={link.relatedAid}
                link={link}
                isChanging={isChanging}
                onPin={handlePin}
                onNavigate={onModalClose}
              />
            ))}
          </div>
        ) : (
          <div className={styles.empty}>{translate('NoRelatedOutside')}</div>
        )}

        <div className={styles.pinRow}>
          <FormInput
            type={inputTypes.TEXT}
            name="pinAid"
            value={pinAid}
            placeholder={translate('PinAidPlaceholder')}
            onChange={handlePinAidChange}
          />
          <Button
            isDisabled={isChanging || !pinAid.trim()}
            onPress={handlePinAidPress}
          >
            {translate('PinIntoFranchise')}
          </Button>
        </div>

        <div className={styles.sectionHeading}>{translate('Overrides')}</div>

        {isFetched && !overrides.length ? (
          <div className={styles.empty}>{translate('NoOverrides')}</div>
        ) : null}

        <div className={styles.overrides}>
          {overrides.map((item) => (
            <OverrideRow
              key={item.id}
              item={item}
              isChanging={isChanging}
              titleOf={titleOf}
              onRemove={handleRemoveOverride}
            />
          ))}
        </div>
      </ModalBody>

      <ModalFooter>
        <Button onPress={onModalClose}>{translate('Close')}</Button>
      </ModalFooter>

      <ConfirmModal
        isOpen={!!detaching}
        kind={kinds.DANGER}
        title={translate('DetachEntry')}
        message={translate('DetachEntryConfirmation', {
          title: titleOf(detaching?.aid),
        })}
        confirmLabel={translate('Detach')}
        onConfirm={handleDetachConfirm}
        onCancel={handleDetachCancel}
      />
    </ModalContent>
  );
}

export default FranchiseLayoutModalContent;
