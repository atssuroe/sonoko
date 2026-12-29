// Sonoko: the Artwork page (`docs/artwork.md`). Shows the pictures Jellyfin has for a franchise, the Shoko or TMDB entry
// each is kept on, and which items share one. Pressing a picture offers others for its place.
import React, { useCallback, useMemo, useState } from 'react';
import { useNavigate, useParams } from 'react-router';
import Alert from 'Components/Alert';
import Label from 'Components/Label';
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
import ArtworkChooserModal, {
  ChoiceSlot,
  isChoiceSlot,
} from './ArtworkChooserModal';
import ArtworkFacts from './ArtworkFacts';
import ArtworkPicture from './ArtworkPicture';
import useArtwork, {
  Artwork,
  ArtworkItem,
  ArtworkSeason,
  ArtworkSlot,
  ArtworkWarning,
} from './useArtwork';
import { ArtworkResult } from './useArtworkChange';
import styles from './ArtworkPage.module.css';

const SLOTS: ArtworkSlot[] = ['primary', 'backdrop', 'logo'];

// Shokofin never offers these, so an empty one is nothing to point at.
const RARE_SLOTS: ArtworkSlot[] = ['banner', 'art', 'thumb', 'disc'];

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

  return (
    <li className={styles.season}>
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
      </div>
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
}: {
  seriesId: number;
  artwork: Artwork;
}) {
  const [picking, setPicking] = useState<{
    item: ArtworkItem;
    slot: ChoiceSlot;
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
          ...shows.flatMap((show) => [show, ...show.seasons]),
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
    if (isChoiceSlot(slot)) {
      setPicking({ item, slot });
    }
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
        names={names}
        onDone={handleDone}
      />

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

        {data ? <ArtworkContent seriesId={seriesId} artwork={data} /> : null}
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
