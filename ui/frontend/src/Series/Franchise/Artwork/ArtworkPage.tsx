// Sonoko: the Artwork page (`docs/artwork.md`). Shows the pictures Jellyfin has for a franchise, the Shoko or TMDB entry
// each is kept on, and which items share one. Pressing a picture offers others for its place.
import classNames from 'classnames';
import React, { useCallback, useMemo, useState } from 'react';
import { useNavigate, useParams } from 'react-router';
import {
  useCommand,
  useCommandExecuting,
  useExecuteCommand,
} from 'Commands/useCommands';
import Alert from 'Components/Alert';
import Label from 'Components/Label';
import Button from 'Components/Link/Button';
import Link from 'Components/Link/Link';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import NotFound from 'Components/NotFound';
import PageContent from 'Components/Page/PageContent';
import PageContentBody from 'Components/Page/PageContentBody';
import PageHeading from 'Components/Page/PageHeading';
import PageToolbar from 'Components/Page/Toolbar/PageToolbar';
import ToolbarItem from 'Components/Page/Toolbar/ToolbarItem';
import { icons, kinds } from 'Helpers/Props';
import useSeries from 'Series/useSeries';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import getSeriesPath from 'Utilities/Series/getSeriesPath';
import translate from 'Utilities/String/translate';
import ArtworkChanges from './ArtworkChanges';
import ArtworkChooserModal from './ArtworkChooserModal';
import ArtworkEpisodes from './ArtworkEpisodes';
import ArtworkFacts from './ArtworkFacts';
import ArtworkPicture from './ArtworkPicture';
import ArtworkSetsModal, { SetOrder } from './ArtworkSetsModal';
import useArtwork, {
  Artwork,
  ArtworkItem,
  ArtworkSeason,
  ArtworkSlot,
  ArtworkWarning,
  stillState,
} from './useArtwork';
import { ArtworkResult } from './useArtworkChange';
import styles from './ArtworkPage.module.css';

const SLOTS: ArtworkSlot[] = ['primary', 'backdrop', 'logo', 'thumb', 'banner'];

// Few apps show these, so an empty one is nothing to point at. The picture window has them.
const RARE_SLOTS: ArtworkSlot[] = ['art', 'disc'];

const MISSING_ARTWORK = 'CheckMissingArtwork';
const APPLY_SET = 'ApplyArtworkSet';
const UNDO_SET = 'UndoArtworkSet';
const FILL = 'FillArtwork';
const FILLED: ArtworkSlot[] = [
  'primary',
  'backdrop',
  'logo',
  'thumb',
  'banner',
];

function warningText({ kind, detail }: ArtworkWarning) {
  switch (kind) {
    case 'oldJellyfin':
      return translate('ArtworkWarningOldJellyfin', {
        version: String(detail),
      });
    case 'noSettings':
      return translate('ArtworkWarningNoSettings', { error: String(detail) });
    case 'noLibrary':
      return translate('ArtworkWarningNoLibrary');
    case 'noShoko':
      return translate('ArtworkWarningNoShoko');
    case 'savesArtwork':
      return translate('ArtworkWarningSavesArtwork', {
        libraries: [detail].flat().join(', '),
      });
    default:
      return translate('ArtworkWarningPreferredOff', {
        settings: [detail]
          .flat()
          .map((name) => String(name).replace(/([a-z])([A-Z])/g, '$1 $2'))
          .join(', '),
      });
  }
}

interface NamesProps {
  names: Map<string, string>;
  titles: Map<number, string>;
  onPick: (item: ArtworkItem, slot: ArtworkSlot) => void;
}

function SeasonRow({
  season,
  names,
  titles,
  onPick,
}: { season: ArtworkSeason } & NamesProps) {
  const others = season.anime.filter((aid) => aid !== season.aid);
  // Anime are merged only into another's numbered season. A TMDB season is no single anime, and Specials collects from
  // several: theirs are just listed.
  const isMerged = season.aid !== null && !!season.number;
  const [isOpen, setIsOpen] = useState(false);
  const handleToggle = useCallback(() => setIsOpen((open) => !open), []);
  const lacking = season.stills.filter(
    (episode) => stillState(episode) !== null
  ).length;

  return (
    <li className={classNames(styles.season, isOpen && styles.open)}>
      <ArtworkPicture
        item={season}
        slot="primary"
        showLabel={false}
        // Another franchise's pictures are changed on its own page, which knows everything that shares them.
        onPick={
          season.entry &&
          !season.otherFranchise &&
          season.slots.includes('primary')
            ? onPick
            : undefined
        }
      />
      <div className={styles.seasonInfo}>
        <div className={styles.seasonTitle}>
          <Link to={season.url}>{season.name}</Link>
          <span className={styles.muted}>
            {translate('ArtworkEpisodes', { count: season.episodes })}
          </span>
          {season.otherFranchise ? (
            <Label kind={kinds.DEFAULT}>
              {translate('InAnotherFranchise')}
            </Label>
          ) : null}
        </div>
        <ArtworkFacts item={season} names={names} titles={titles} />
        {others.length ? (
          <div className={styles.muted}>
            {translate(isMerged ? 'ArtworkMerged' : 'ArtworkHolds', {
              anime: others.map((aid) => titles.get(aid) ?? aid).join(', '),
            })}
          </div>
        ) : null}
        {season.stills.length ? (
          <div className={styles.episodes}>
            <Button aria-expanded={isOpen} onPress={handleToggle}>
              {translate(
                isOpen ? 'ArtworkHideEpisodes' : 'ArtworkShowEpisodes'
              )}
            </Button>
            {lacking ? (
              <Label kind={kinds.WARNING}>
                {translate('ArtworkEpisodesLacking', { count: lacking })}
              </Label>
            ) : null}
          </div>
        ) : null}
      </div>
      {isOpen ? (
        <ArtworkEpisodes episodes={season.stills} onPick={onPick} />
      ) : null}
    </li>
  );
}

function ItemSection({
  item,
  names,
  titles,
  onPick,
  children,
}: { item: ArtworkItem; children?: React.ReactNode } & NamesProps) {
  const slots = [
    ...SLOTS,
    ...RARE_SLOTS.filter((slot) => item.images[slot]?.length),
  ];

  return (
    <section className={styles.item}>
      <h2 className={styles.itemTitle}>
        <Link to={item.url}>{item.name}</Link>
        {item.library ? (
          <span className={styles.muted}>{item.library}</span>
        ) : null}
      </h2>
      <ArtworkFacts item={item} names={names} titles={titles} />
      <div className={styles.pictures}>
        {slots.map((slot) => (
          <ArtworkPicture
            key={slot}
            item={item}
            slot={slot}
            onPick={
              item.entry && item.slots.includes(slot) ? onPick : undefined
            }
          />
        ))}
      </div>
      {children}
    </section>
  );
}

function ArtworkContent({
  seriesId,
  artwork,
  isSetsOpen,
  isUndoingSet,
  onApplySet,
  onUndoSet,
  onSetsClose,
}: {
  seriesId: number;
  artwork: Artwork;
  isSetsOpen: boolean;
  isUndoingSet: boolean;
  onApplySet: (order: SetOrder) => void;
  onUndoSet: (batch: number) => void;
  onSetsClose: () => void;
}) {
  const [picking, setPicking] = useState<{
    item: ArtworkItem;
    slot: ArtworkSlot;
  } | null>(null);
  const [failed, setFailed] = useState<ArtworkResult['failed']>([]);
  const { shows, movies, collections, anime, warnings } = artwork;

  const names = useMemo(() => {
    const found = new Map<string, string>();
    // The same anime in two libraries has the same name twice.
    const inLibrary = (item: ArtworkItem) =>
      artwork.libraries.length > 1 && item.library
        ? `${item.name} (${item.library})`
        : item.name ?? item.id;

    shows.forEach((show) => {
      found.set(
        show.id,
        translate('ArtworkTheShow', { name: inLibrary(show) })
      );
      show.seasons.forEach((season) =>
        found.set(
          season.id,
          season.number
            ? translate('ArtworkTheSeason', {
                number: season.number,
                name: inLibrary(season),
              })
            : inLibrary(season)
        )
      );
      show.seasons
        .flatMap((season) => season.stills)
        .forEach((episode) =>
          found.set(
            episode.id,
            translate('ArtworkTheEpisode', {
              number: episode.number ?? '?',
              name: inLibrary(episode),
            })
          )
        );
    });
    movies.forEach((movie) => found.set(movie.id, inLibrary(movie)));
    collections.forEach((collection) =>
      found.set(
        collection.id,
        translate('ArtworkTheCollection', { name: collection.name ?? '' })
      )
    );

    return found;
  }, [shows, movies, collections, artwork.libraries]);

  const items = useMemo(
    () =>
      new Map(
        [
          ...shows.flatMap((show) => [
            show,
            ...show.seasons.flatMap((season) => [season, ...season.stills]),
          ]),
          ...movies,
          ...collections,
        ].map((item) => [item.id, item])
      ),
    [shows, movies, collections]
  );

  const titles = useMemo(
    () => new Map(anime.map(({ aid, title }) => [aid, title])),
    [anime]
  );

  const handlePick = useCallback((item: ArtworkItem, slot: ArtworkSlot) => {
    setPicking({ item, slot });
  }, []);
  const handlePickerClose = useCallback(() => setPicking(null), []);
  const handleDone = useCallback((result: ArtworkResult) => {
    setPicking(null);
    setFailed(result.failed);
  }, []);

  const missing = anime.filter(({ inJellyfin }) => !inJellyfin);

  return (
    <>
      {warnings.map((warning) => (
        <Alert key={warning.kind} kind={kinds.WARNING}>
          {warningText(warning)}
        </Alert>
      ))}

      {failed.length ? (
        <Alert kind={kinds.WARNING}>
          {translate('ArtworkSomeFailed', {
            items: failed
              .map(
                ({ id, name, error }) => `${names.get(id) ?? name} (${error})`
              )
              .join(', '),
          })}
        </Alert>
      ) : null}

      {shows.length || movies.length ? null : (
        <Alert kind={kinds.INFO}>{translate('ArtworkNothing')}</Alert>
      )}

      {shows.map((show) => (
        <ItemSection
          key={show.id}
          item={show}
          names={names}
          titles={titles}
          onPick={handlePick}
        >
          <ul className={styles.seasons}>
            {show.seasons.map((season) => (
              <SeasonRow
                key={season.id}
                season={season}
                names={names}
                titles={titles}
                onPick={handlePick}
              />
            ))}
          </ul>
        </ItemSection>
      ))}

      {[...movies, ...collections].map((item) => (
        <ItemSection
          key={item.id}
          item={item}
          names={names}
          titles={titles}
          onPick={handlePick}
        />
      ))}

      {missing.length ? (
        <section className={styles.item}>
          <h2 className={styles.itemTitle}>
            {translate('ArtworkNotInJellyfin')}
          </h2>
          <ul className={styles.missing}>
            {missing.map(({ aid, title, shokoSeriesId }) => (
              <li key={aid}>
                {title}
                {shokoSeriesId === null
                  ? ` · ${translate('ArtworkNotInShoko')}`
                  : ''}
              </li>
            ))}
          </ul>
        </section>
      ) : null}

      <ArtworkChanges
        seriesId={seriesId}
        changes={artwork.changes}
        isUndoingSet={isUndoingSet}
        names={names}
        onDone={handleDone}
        onUndoSet={onUndoSet}
      />

      {isSetsOpen ? (
        <ArtworkSetsModal
          seriesId={seriesId}
          items={items}
          names={names}
          onApply={onApplySet}
          onModalClose={onSetsClose}
        />
      ) : null}

      {picking ? (
        <ArtworkChooserModal
          seriesId={seriesId}
          item={picking.item}
          items={items}
          initialSlot={picking.slot}
          names={names}
          onDone={handleDone}
          onModalClose={handlePickerClose}
        />
      ) : null}
    </>
  );
}

function ArtworkForSeries({
  seriesId,
  title,
  path,
}: {
  seriesId: number;
  title: string;
  path: string;
}) {
  const navigate = useNavigate();
  const { data, error, isFetching, refetch } = useArtwork(seriesId);

  const handleBackPress = useCallback(() => navigate(path), [navigate, path]);
  const handleRefreshPress = useCallback(() => {
    refetch();
  }, [refetch]);

  const executeCommand = useExecuteCommand();
  const isFilling = useCommandExecuting(MISSING_ARTWORK, { seriesId });
  const isApplying = useCommandExecuting(APPLY_SET, { seriesId });
  const isUndoingSet = useCommandExecuting(UNDO_SET);
  const isFillingOther = useCommandExecuting(FILL);
  const isBusy = isFilling || isFillingOther || isApplying || isUndoingSet;
  // The command last started here, for what came of it.
  const [ran, setRan] = useState<string | null>(null);
  const last = useCommand(ran ?? MISSING_ARTWORK);
  const [isSetsOpen, setIsSetsOpen] = useState(false);
  const lacking = (data?.shows ?? [])
    .flatMap((show) => show.seasons.flatMap((season) => season.stills))
    .filter((episode) => stillState(episode) !== null).length;
  const handleFillPress = useCallback(() => {
    setRan(MISSING_ARTWORK);
    executeCommand({ name: MISSING_ARTWORK, fill: true, seriesId }, () => {
      refetch();
    });
  }, [executeCommand, refetch, seriesId]);
  const handleFillOtherPress = useCallback(() => {
    setRan(FILL);
    executeCommand({ name: FILL, slots: FILLED, seriesId }, () => {
      refetch();
    });
  }, [executeCommand, refetch, seriesId]);
  const handleSetsPress = useCallback(() => setIsSetsOpen(true), []);
  const handleSetsClose = useCallback(() => setIsSetsOpen(false), []);
  const handleApplySet = useCallback(
    (order: SetOrder) => {
      setIsSetsOpen(false);
      setRan(APPLY_SET);
      executeCommand({ name: APPLY_SET, seriesId, ...order }, () => {
        refetch();
      });
    },
    [executeCommand, refetch, seriesId]
  );
  const handleUndoSet = useCallback(
    (batchId: number) => {
      setRan(UNDO_SET);
      executeCommand({ name: UNDO_SET, batchId }, () => {
        refetch();
      });
    },
    [executeCommand, refetch]
  );

  const meta = data
    ? [
        translate('ArtworkJellyfinVersion', { version: data.jellyfinVersion }),
        ...(data.structure
          ? [translate('ArtworkStructure', { structure: data.structure })]
          : []),
      ]
    : undefined;

  return (
    <PageContent title={translate('ArtworkTitle', { title })}>
      <PageToolbar>
        <ToolbarItem
          id="back"
          priority={1}
          groupId="left"
          label={translate('ArtworkBack')}
          iconName={icons.ARROW_LEFT}
          onPress={handleBackPress}
        />
        <ToolbarItem
          id="check"
          priority={1}
          groupId="left"
          label={translate('ArtworkCheck')}
          iconName={icons.REFRESH}
          spinningName={icons.REFRESH}
          isSpinning={isFetching}
          title={translate('ArtworkCheckTooltip')}
          onPress={handleRefreshPress}
        />
        <ToolbarItem
          id="sets"
          priority={1}
          groupId="left"
          label={translate('ArtworkSets')}
          iconName={icons.POSTER}
          spinningName={icons.REFRESH}
          isSpinning={isApplying}
          isDisabled={!data || isBusy}
          title={translate('ArtworkSetsTooltip')}
          onPress={handleSetsPress}
        />
        <ToolbarItem
          id="fill"
          priority={2}
          groupId="left"
          label={translate('ArtworkFillEpisodes')}
          iconName={icons.ARTWORK}
          spinningName={icons.REFRESH}
          isSpinning={isFilling}
          isDisabled={!lacking || isBusy}
          title={translate('ArtworkFillEpisodesTooltip')}
          onPress={handleFillPress}
        />
        <ToolbarItem
          id="fillOther"
          priority={2}
          groupId="left"
          label={translate('ArtworkFillOther')}
          iconName={icons.ARTWORK}
          spinningName={icons.REFRESH}
          isSpinning={isFillingOther}
          isDisabled={!data || isBusy}
          title={translate('ArtworkFillOtherTooltip')}
          onPress={handleFillOtherPress}
        />
      </PageToolbar>
      <PageContentBody>
        <PageHeading
          scope={title}
          title={translate('Artwork')}
          meta={meta}
          subtitle={translate('ArtworkInfo')}
        />

        {isFetching && !data ? <LoadingIndicator /> : null}

        {error ? (
          <Alert kind={kinds.DANGER}>{getErrorMessage(error)}</Alert>
        ) : null}

        {ran && isBusy ? (
          <Alert kind={kinds.INFO}>{translate('ArtworkWorking')}</Alert>
        ) : null}

        {ran && !isBusy && last?.message ? (
          <Alert
            kind={last.status === 'completed' ? kinds.SUCCESS : kinds.DANGER}
          >
            {last.message}
          </Alert>
        ) : null}

        {data ? (
          <ArtworkContent
            seriesId={seriesId}
            artwork={data}
            isSetsOpen={isSetsOpen}
            isUndoingSet={isUndoingSet}
            onApplySet={handleApplySet}
            onUndoSet={handleUndoSet}
            onSetsClose={handleSetsClose}
          />
        ) : null}
      </PageContentBody>
    </PageContent>
  );
}

function ArtworkPage() {
  const { data: allSeries, isFetched } = useSeries();
  const { seriesId } = useParams<{ seriesId: string }>();
  const series = allSeries.find(({ id }) => id === Number(seriesId));

  if (!series) {
    return isFetched ? (
      <NotFound message={translate('SeriesCannotBeFound')} />
    ) : (
      <LoadingIndicator />
    );
  }

  return (
    <ArtworkForSeries
      seriesId={series.id}
      title={series.title}
      path={getSeriesPath(series)}
    />
  );
}

export default ArtworkPage;
