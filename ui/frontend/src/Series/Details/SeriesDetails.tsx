import classNames from 'classnames';
import moment from 'moment-timezone';
import React, {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { useNavigate } from 'react-router';
import CommandNames from 'Commands/CommandNames';
import { useCommands, useExecuteCommand } from 'Commands/useCommands';
import Alert from 'Components/Alert';
import HeartRating from 'Components/HeartRating';
import Icon from 'Components/Icon';
import Label from 'Components/Label';
import IconButton from 'Components/Link/IconButton';
import Link from 'Components/Link/Link';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import PageContent from 'Components/Page/PageContent';
import PageContentBody from 'Components/Page/PageContentBody';
import { OverflowDivider } from 'Components/Page/Toolbar/Overflow';
import PageToolbar from 'Components/Page/Toolbar/PageToolbar';
import PageToolbarSeparator from 'Components/Page/Toolbar/PageToolbarSeparator';
import PageToolbarSpacer from 'Components/Page/Toolbar/PageToolbarSpacer';
import ToolbarItem from 'Components/Page/Toolbar/ToolbarItem';
import Popover from 'Components/Tooltip/Popover';
import Tooltip from 'Components/Tooltip/Tooltip';
import useEpisodes from 'Episode/useEpisodes';
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import usePrevious from 'Helpers/Hooks/usePrevious';
import { icons, kinds, sizes, tooltipPositions } from 'Helpers/Props';
import DeleteSeriesModal from 'Series/Delete/DeleteSeriesModal';
import EditSeriesModal from 'Series/Edit/EditSeriesModal';
import {
  anidbAnimeUrl,
  relationName,
  shownEntries,
} from 'Series/Franchise/franchise';
import FranchiseEntry from 'Series/Franchise/FranchiseEntry';
import FranchiseLayoutModal from 'Series/Franchise/FranchiseLayoutModal';
import FranchiseLinks from 'Series/Franchise/FranchiseLinks';
import JellyfinViewModal from 'Series/Franchise/JellyfinViewModal';
import Series, { Image, SeriesStatus, Statistics } from 'Series/Series';
import SeriesGenres from 'Series/SeriesGenres';
import SeriesPoster from 'Series/SeriesPoster';
import { getSeriesStatusDetails } from 'Series/SeriesStatus';
import {
  useSaveSeries,
  useSeriesIndex,
  useSingleSeries,
  useToggleSeriesMonitored,
} from 'Series/useSeries';
import { useUiSettingsValues } from 'Settings/UI/useUiSettings';
import { findCommand, isCommandExecuting } from 'Utilities/Command';
import formatBytes from 'Utilities/Number/formatBytes';
import {
  registerPagePopulator,
  unregisterPagePopulator,
} from 'Utilities/pagePopulator';
import filterAlternateTitles from 'Utilities/Series/filterAlternateTitles';
import getSeriesPath from 'Utilities/Series/getSeriesPath';
import translate from 'Utilities/String/translate';
import toggleSelected from 'Utilities/Table/toggleSelected';
import SeriesAlternateTitles from './SeriesAlternateTitles';
import SeriesDetailsProvider from './SeriesDetailsProvider';
import SeriesProgressLabel from './SeriesProgressLabel';
import SeriesTags from './SeriesTags';
import styles from './SeriesDetails.module.css';

function getFanartUrl(images: Image[]) {
  return images.find((image) => image.coverType === 'fanart')?.url;
}

function getDateYear(date: string) {
  return moment.utc(date).format('YYYY');
}

function getRunningYears(
  status: SeriesStatus,
  year: number,
  lastAired: string | undefined
) {
  if (year === 0) {
    return null;
  }

  return status === 'ended' && lastAired
    ? `${year}-${getDateYear(lastAired)}`
    : `${year}-`;
}

interface ExpandedState {
  allExpanded: boolean;
  allCollapsed: boolean;
  seasons: Record<number, boolean>;
}

interface SeriesDetailsProps {
  seriesId: number;
}

function SeriesDetails({ seriesId }: SeriesDetailsProps) {
  const executeCommand = useExecuteCommand();
  const navigate = useNavigate();

  const series = useSingleSeries(seriesId);
  const { data: detail } = useApiQuery<Series>({ path: `/series/${seriesId}` });
  const { toggleSeriesMonitored, isTogglingSeriesMonitored } =
    useToggleSeriesMonitored(seriesId);
  const { data: allSeries } = useSeriesIndex();

  const monitored = series?.monitored ?? false;

  const {
    isFetching: isEpisodesFetching,
    isFetched: isEpisodesFetched,
    error: episodesError,
    refetch: refetchEpisodes,
  } = useEpisodes({ seriesId });

  const { data: commands } = useCommands();

  const isRefreshing = useMemo(() => {
    const command = findCommand(commands, {
      name: CommandNames.RefreshSeries,
    });

    if (!isCommandExecuting(command) || !command) {
      return false;
    }

    // A refresh of every franchise, or of this one.
    return (
      !('seriesId' in command.body) ||
      command.body.seriesId === undefined ||
      command.body.seriesId === seriesId
    );
  }, [seriesId, commands]);

  // Sonoko: "Search Monitored" (bible, "Search actions"): every monitored missing episode in the franchise.
  const isSearching = useMemo(() => {
    const command = findCommand(commands, {
      name: CommandNames.SeriesSearch,
      seriesId,
    });

    return isCommandExecuting(command);
  }, [seriesId, commands]);

  const { nextSeries, previousSeries } = useMemo(() => {
    const seriesIndex = allSeries.findIndex((series) => series.id === seriesId);

    if (seriesIndex === -1) {
      return {
        nextSeries: undefined,
        previousSeries: undefined,
      };
    }

    const nextSeries = allSeries[seriesIndex + 1] ?? allSeries[0];
    const previousSeries =
      allSeries[seriesIndex - 1] ?? allSeries[allSeries.length - 1];

    return {
      nextSeries: {
        id: nextSeries.id,
        title: nextSeries.title,
        titleSlug: nextSeries.titleSlug,
      },
      previousSeries: {
        id: previousSeries.id,
        title: previousSeries.title,
        titleSlug: previousSeries.titleSlug,
      },
    };
  }, [seriesId, allSeries]);

  const [isEditSeriesModalOpen, setIsEditSeriesModalOpen] = useState(false);
  // Sonoko: the Layout editor.
  const [isLayoutModalOpen, setIsLayoutModalOpen] = useState(false);
  const [isDeleteSeriesModalOpen, setIsDeleteSeriesModalOpen] = useState(false);
  // Sonoko: the Jellyfin view, offered only once Jellyfin has a URL and an API key (Settings > Connect).
  const [isJellyfinViewOpen, setIsJellyfinViewOpen] = useState(false);
  const { data: jellyfinSettings } = useApiQuery<{
    url: string;
    apiKey: string;
  }>({ path: '/settings/jellyfin' });
  const hasJellyfin =
    !!jellyfinSettings?.url?.trim() && !!jellyfinSettings?.apiKey;
  const [isOverviewExpanded, setIsOverviewExpanded] = useState(false);

  const handleToggleOverview = useCallback(() => {
    setIsOverviewExpanded((value) => !value);
  }, []);
  const [expandedState, setExpandedState] = useState<ExpandedState>({
    allExpanded: false,
    allCollapsed: false,
    seasons: {},
  });
  const wasRefreshing = usePrevious(isRefreshing);
  const uiSettings = useUiSettingsValues();
  const { saveSeries, isSaving: isSavingDirection } = useSaveSeries();

  const alternateTitles = useMemo(() => {
    if (!series) {
      return [];
    }

    return filterAlternateTitles(
      series.alternateTitles,
      series.title,
      series.useSceneNumbering
    );
  }, [series]);

  const handleEditSeriesPress = useCallback(() => {
    setIsEditSeriesModalOpen(true);
  }, []);

  const handleLayoutPress = useCallback(() => {
    setIsEditSeriesModalOpen(false);
    setIsLayoutModalOpen(true);
  }, []);

  const handleJellyfinViewPress = useCallback(() => {
    setIsJellyfinViewOpen(true);
  }, []);

  // Sonoko: files outside the library that could fill this franchise's missing episodes.
  const handleSetAsidePress = useCallback(() => {
    navigate(`/activity/dumpfolder?seriesId=${seriesId}`);
  }, [navigate, seriesId]);

  // Sonoko: the Artwork page.
  const handleArtworkPress = useCallback(() => {
    if (series) {
      navigate(`${getSeriesPath(series)}/artwork`);
    }
  }, [navigate, series]);

  const handleJellyfinViewClose = useCallback(() => {
    setIsJellyfinViewOpen(false);
  }, []);

  const handleLayoutModalClose = useCallback(() => {
    setIsLayoutModalOpen(false);
  }, []);

  const handleEditSeriesModalClose = useCallback(() => {
    setIsEditSeriesModalOpen(false);
  }, []);

  const handleDeleteSeriesPress = useCallback(() => {
    setIsEditSeriesModalOpen(false);
    setIsDeleteSeriesModalOpen(true);
  }, []);

  const handleDeleteSeriesModalClose = useCallback(() => {
    setIsDeleteSeriesModalOpen(false);
  }, []);

  const handleExpandAllPress = useCallback(() => {
    const expandAll = !expandedState.allExpanded;

    const newSeasons = Object.keys(expandedState.seasons).reduce<
      Record<number | string, boolean>
    >((acc, item) => {
      acc[item] = expandAll;
      return acc;
    }, {});

    setExpandedState({
      allExpanded: expandAll,
      allCollapsed: !expandAll,
      seasons: newSeasons,
    });
  }, [expandedState]);

  const handleExpandPress = useCallback(
    (seasonNumber: number, isExpanded: boolean) => {
      setExpandedState((state) => {
        const { allExpanded, allCollapsed } = state;

        const convertedState = {
          allSelected: allExpanded,
          allUnselected: allCollapsed,
          selectedState: state.seasons,
          lastToggled: null,
        };

        const newState = toggleSelected(
          convertedState,
          [],
          seasonNumber,
          isExpanded,
          false
        );

        return {
          allExpanded: newState.allSelected,
          allCollapsed: newState.allUnselected,
          seasons: newState.selectedState,
        };
      });
    },
    []
  );

  const handleMonitorToggle = useCallback(() => {
    toggleSeriesMonitored({
      monitored: !monitored,
    });
  }, [toggleSeriesMonitored, monitored]);

  const handleRefreshPress = useCallback(() => {
    executeCommand({
      name: CommandNames.RefreshSeries,
      seriesId,
    });
  }, [seriesId, executeCommand]);

  const handleSearchPress = useCallback(() => {
    executeCommand({
      name: CommandNames.SeriesSearch,
      seriesId,
    });
  }, [seriesId, executeCommand]);

  const direction =
    series?.sortDirection ?? uiSettings?.franchiseSort ?? 'desc';

  const handleDirectionPress = useCallback(() => {
    if (!series) {
      return;
    }

    saveSeries({
      id: series.id,
      sortDirection: direction === 'desc' ? 'asc' : 'desc',
    });
  }, [series, direction, saveSeries]);

  const handleOpenInShokoPress = useCallback(() => {
    if (series?.shokoUrl) {
      window.open(series.shokoUrl, '_blank', 'noopener,noreferrer');
    }
  }, [series]);

  const populate = useCallback(() => {
    refetchEpisodes();
  }, [refetchEpisodes]);

  useEffect(() => {
    populate();
  }, [populate]);

  useEffect(() => {
    registerPagePopulator(populate, ['seriesUpdated']);

    return () => {
      unregisterPagePopulator(populate);
    };
  }, [populate]);

  useEffect(() => {
    if (!isRefreshing && wasRefreshing) {
      populate();
    }
  }, [isRefreshing, wasRefreshing, populate]);

  const overviewRef = useRef<HTMLParagraphElement>(null);
  const [isOverviewClamped, setIsOverviewClamped] = useState(false);

  useLayoutEffect(() => {
    const element = overviewRef.current;

    if (!element) {
      return;
    }

    const compute = () =>
      setIsOverviewClamped(
        !isOverviewExpanded && element.scrollHeight > element.clientHeight
      );

    compute();

    const observer = new ResizeObserver(compute);
    observer.observe(element);

    return () => observer.disconnect();
  }, [series?.overview, isOverviewExpanded]);

  let expandIcon = icons.EXPAND_INDETERMINATE;

  if (expandedState.allExpanded) {
    expandIcon = icons.COLLAPSE;
  } else if (expandedState.allCollapsed) {
    expandIcon = icons.EXPAND;
  }

  if (!series) {
    return null;
  }

  const {
    title,
    runtime,
    ratings,
    statistics = {} as Statistics,
    status,
    originalLanguage,
    overview,
    images,
    seasons,
    genres,
    tags,
    year,
    lastAired,
    shokoUrl,
    needsReview,
  } = series;
  // Sonoko: the list leaves out the franchise's relation links and what it waits for; its own resource has them.
  const links = detail?.links ?? [];
  const waitingFor = detail?.waitingFor ?? [];

  const entries = shownEntries(seasons, direction);

  const { episodeCount = 0, episodeFileCount = 0, sizeOnDisk = 0 } = statistics;

  const statusDetails = getSeriesStatusDetails(status);
  const runningYears = getRunningYears(status, year, lastAired);

  let episodeFilesCountMessage = translate('SeriesDetailsNoEpisodeFiles');

  if (episodeFileCount === 1) {
    episodeFilesCountMessage = translate('SeriesDetailsOneEpisodeFile');
  } else if (episodeFileCount > 1) {
    episodeFilesCountMessage = translate('SeriesDetailsCountEpisodeFiles', {
      episodeFileCount,
    });
  }

  const fanartUrl = getFanartUrl(images);
  const isFetching = isEpisodesFetching;
  const isPopulated = isEpisodesFetched;

  return (
    <SeriesDetailsProvider seriesId={seriesId}>
      <PageContent title={title}>
        <PageToolbar>
          <ToolbarItem
            id="refresh"
            priority={1}
            groupId="left-a"
            label={translate('RefreshFromShoko')}
            iconName={icons.REFRESH}
            spinningName={icons.REFRESH}
            title={translate('RefreshFromShokoTooltip')}
            isSpinning={isRefreshing}
            onPress={handleRefreshPress}
          />

          <ToolbarItem
            id="search-monitored"
            priority={1}
            groupId="left-a"
            label={translate('SearchMonitored')}
            iconName={icons.SEARCH}
            isSpinning={isSearching}
            onPress={handleSearchPress}
          />

          <ToolbarItem
            id="open-in-shoko"
            priority={1}
            groupId="left-a"
            label={translate('OpenInShoko')}
            iconName={icons.EXTERNAL_LINK}
            title={shokoUrl ? undefined : translate('OpenInShokoUnavailable')}
            isDisabled={!shokoUrl}
            onPress={handleOpenInShokoPress}
          />

          {hasJellyfin ? (
            <ToolbarItem
              id="jellyfin-view"
              priority={1}
              groupId="left-a"
              label={translate('JellyfinView')}
              iconName={icons.INFO}
              title={translate('JellyfinViewTooltip')}
              onPress={handleJellyfinViewPress}
            />
          ) : null}

          {/* Sonoko: the Artwork page. */}
          {hasJellyfin ? (
            <ToolbarItem
              id="artwork"
              priority={1}
              groupId="left-a"
              label={translate('Artwork')}
              iconName={icons.ARTWORK}
              title={translate('ArtworkTooltip')}
              onPress={handleArtworkPress}
            />
          ) : null}

          <ToolbarItem
            id="set-aside"
            priority={1}
            groupId="left-a"
            label={translate('SetAsideFiles')}
            iconName={icons.FOLDER_OPEN}
            title={translate('SetAsideFilesTooltip')}
            onPress={handleSetAsidePress}
          />

          <OverflowDivider groupId="left-a">
            <PageToolbarSeparator />
          </OverflowDivider>

          <ToolbarItem
            id="edit"
            priority={1}
            groupId="left-c"
            label={translate('Edit')}
            iconName={icons.EDIT}
            onPress={handleEditSeriesPress}
          />

          <ToolbarItem
            id="layout"
            priority={1}
            groupId="left-c"
            label={translate('EditLayout')}
            iconName={icons.REORDER}
            onPress={handleLayoutPress}
          />

          <ToolbarItem
            id="delete"
            priority={1}
            groupId="left-c"
            label={translate('Delete')}
            iconName={icons.DELETE}
            onPress={handleDeleteSeriesPress}
          />

          <PageToolbarSpacer />

          <ToolbarItem
            id="sort-direction"
            priority={2}
            groupId="right"
            label={
              direction === 'desc'
                ? translate('NewestFirst')
                : translate('OldestFirst')
            }
            iconName={
              direction === 'desc'
                ? icons.SORT_DESCENDING
                : icons.SORT_ASCENDING
            }
            title={translate('EntryOrderTooltip')}
            isDisabled={isSavingDirection}
            onPress={handleDirectionPress}
          />

          <ToolbarItem
            id="expand-all"
            priority={2}
            groupId="right"
            label={
              expandedState.allExpanded
                ? translate('CollapseAll')
                : translate('ExpandAll')
            }
            iconName={expandIcon}
            onPress={handleExpandAllPress}
          />
        </PageToolbar>

        <PageContentBody innerClassName={styles.innerContentBody}>
          <div className={styles.header}>
            <div
              className={styles.backdrop}
              style={
                fanartUrl ? { backgroundImage: `url(${fanartUrl})` } : undefined
              }
            >
              <div className={styles.backdropOverlay} />
            </div>

            <div className={styles.headerContent}>
              <SeriesPoster
                className={styles.poster}
                images={images}
                size={500}
                lazy={false}
                title={title}
              />

              <div className={styles.info}>
                <div className={styles.titleRow}>
                  <div className={styles.titleContainer}>
                    <div className={styles.title}>{title}</div>

                    {alternateTitles.length ? (
                      <div className={styles.alternateTitlesIconContainer}>
                        <Popover
                          anchor={
                            <Icon name={icons.ALTERNATE_TITLES} size={18} />
                          }
                          title={translate('AlternateTitles')}
                          body={
                            <SeriesAlternateTitles
                              alternateTitles={alternateTitles}
                            />
                          }
                          position={tooltipPositions.BOTTOM}
                        />
                      </div>
                    ) : null}
                  </div>

                  <div className={styles.seriesNavigationButtons}>
                    {previousSeries ? (
                      <IconButton
                        className={styles.seriesNavigationButton}
                        name={icons.ARROW_LEFT}
                        size={24}
                        title={translate('SeriesDetailsGoTo', {
                          title: previousSeries.title,
                        })}
                        aria-label={translate('SeriesDetailsGoTo', {
                          title: previousSeries.title,
                        })}
                        to={getSeriesPath(previousSeries)}
                      />
                    ) : null}

                    {nextSeries ? (
                      <IconButton
                        className={styles.seriesNavigationButton}
                        name={icons.ARROW_RIGHT}
                        size={24}
                        title={translate('SeriesDetailsGoTo', {
                          title: nextSeries.title,
                        })}
                        aria-label={translate('SeriesDetailsGoTo', {
                          title: nextSeries.title,
                        })}
                        to={getSeriesPath(nextSeries)}
                      />
                    ) : null}
                  </div>
                </div>

                <div className={styles.details}>
                  {runtime ? (
                    <span className={styles.runtime}>
                      {translate('SeriesDetailsRuntime', { runtime })}
                    </span>
                  ) : null}

                  {ratings.value ? (
                    <HeartRating rating={ratings.value} votes={ratings.votes} />
                  ) : null}

                  {genres.length ? (
                    <SeriesGenres className={styles.genres} genres={genres} />
                  ) : null}

                  {runningYears ? <span>{runningYears}</span> : null}
                </div>

                <div className={styles.detailsChips}>
                  <div className={styles.chipsRow}>
                    <Link
                      className={styles.monitoredToggle}
                      isDisabled={isTogglingSeriesMonitored}
                      aria-pressed={monitored}
                      onPress={handleMonitorToggle}
                    >
                      <Label
                        className={styles.detailsLabel}
                        size={sizes.LARGE}
                        icon={icons.MONITORED}
                        iconFilled={monitored}
                        interactive={true}
                      >
                        <span className={styles.monitoredText}>
                          {monitored
                            ? translate('Monitored')
                            : translate('Unmonitored')}
                        </span>
                      </Label>
                    </Link>

                    <Tooltip
                      anchor={
                        <Label
                          className={styles.detailsLabel}
                          size={sizes.LARGE}
                          icon={icons.EXTERNAL_LINK}
                          interactive={true}
                        >
                          <span className={styles.links}>
                            {translate('Links')}
                          </span>
                        </Label>
                      }
                      contentRole="dialog"
                      tooltip={
                        <FranchiseLinks
                          seasons={seasons}
                          links={links}
                          shokoUrl={shokoUrl}
                        />
                      }
                      kind={kinds.DEFAULT}
                      position={tooltipPositions.BOTTOM}
                    />

                    {tags.length ? (
                      <Tooltip
                        anchor={
                          <Label
                            className={styles.detailsLabel}
                            size={sizes.LARGE}
                            icon={icons.TAGS}
                            interactive={true}
                          >
                            <span className={styles.tags}>
                              {translate('Tags')}
                            </span>
                          </Label>
                        }
                        tooltip={<SeriesTags seriesId={seriesId} />}
                        kind={kinds.DEFAULT}
                        position={tooltipPositions.BOTTOM}
                      />
                    ) : null}
                  </div>

                  <div className={styles.chipsRow}>
                    <SeriesProgressLabel
                      className={styles.seriesProgressLabel}
                      seriesId={seriesId}
                      monitored={monitored}
                      episodeCount={episodeCount}
                      episodeFileCount={episodeFileCount}
                    />

                    <Tooltip
                      accessibleLabel={translate('SizeOnDisk')}
                      anchor={
                        <Label
                          className={styles.detailsLabel}
                          size={sizes.LARGE}
                          icon={icons.DRIVE}
                        >
                          <span className={styles.sizeOnDisk}>
                            {formatBytes(sizeOnDisk)}
                          </span>
                        </Label>
                      }
                      tooltip={<span>{episodeFilesCountMessage}</span>}
                      kind={kinds.DEFAULT}
                      position={tooltipPositions.BOTTOM}
                    />

                    <Label
                      className={styles.detailsLabel}
                      title={statusDetails.message}
                      size={sizes.LARGE}
                      kind={status === 'deleted' ? kinds.INVERSE : undefined}
                      icon={statusDetails.icon}
                    >
                      <span className={styles.statusName}>
                        {statusDetails.title}
                      </span>
                    </Label>

                    {originalLanguage?.name ? (
                      <Label
                        className={styles.detailsLabel}
                        title={translate('OriginalLanguage')}
                        size={sizes.LARGE}
                        icon={icons.LANGUAGE}
                      >
                        <span className={styles.originalLanguageName}>
                          {originalLanguage.name}
                        </span>
                      </Label>
                    ) : null}
                  </div>
                </div>

                <div className={styles.heroFooter}>
                  <span className={styles.attribution}>
                    {translate('MetadataFromAniDbViaShoko')}
                  </span>
                </div>
              </div>
            </div>
          </div>

          <div className={styles.contentContainer}>
            {overview ? (
              <section className={styles.overviewSection}>
                <div className={styles.overviewFrame} aria-hidden="true">
                  <span className={styles.overviewLabel}>
                    {translate('Overview')}
                  </span>
                </div>

                <p
                  ref={overviewRef}
                  className={classNames(
                    styles.overview,
                    !isOverviewExpanded && styles.overviewClamped
                  )}
                >
                  {overview}
                </p>

                {isOverviewClamped || isOverviewExpanded ? (
                  <Link
                    className={styles.overviewToggle}
                    onPress={handleToggleOverview}
                  >
                    {isOverviewExpanded ? translate('Less') : translate('More')}
                  </Link>
                ) : null}
              </section>
            ) : null}

            {needsReview ? (
              <Alert kind={kinds.WARNING}>
                {translate('FranchiseNeedsReview')}
              </Alert>
            ) : null}

            {waitingFor.length ? (
              <Alert kind={kinds.INFO}>
                {translate('FranchiseWaitingForAnidb')}{' '}
                {waitingFor.map((waiting, index) => (
                  <span key={waiting.aid}>
                    {index ? ', ' : null}
                    <Link to={anidbAnimeUrl(waiting.aid)}>
                      {translate('FranchiseWaitingAnime', {
                        relation: relationName(waiting.relation) ?? '',
                        aid: waiting.aid,
                      })}
                    </Link>
                  </span>
                ))}
              </Alert>
            ) : null}

            {!isPopulated && !episodesError ? <LoadingIndicator /> : null}

            {!isFetching && episodesError ? (
              <Alert kind={kinds.DANGER}>
                {translate('EpisodesLoadError')}
              </Alert>
            ) : null}

            {isPopulated && !!entries.length ? (
              <div>
                {entries.map((season) => {
                  return (
                    <FranchiseEntry
                      key={season.seasonNumber}
                      seriesId={seriesId}
                      season={season}
                      isExpanded={expandedState.seasons[season.seasonNumber]}
                      onExpandPress={handleExpandPress}
                    />
                  );
                })}
              </div>
            ) : null}

            {isPopulated && !entries.length ? (
              <Alert kind={kinds.WARNING}>
                {translate('NoEpisodeInformation')}
              </Alert>
            ) : null}
          </div>

          <EditSeriesModal
            isOpen={isEditSeriesModalOpen}
            seriesId={seriesId}
            onModalClose={handleEditSeriesModalClose}
            onDeleteSeriesPress={handleDeleteSeriesPress}
            onEditLayoutPress={handleLayoutPress}
          />

          <FranchiseLayoutModal
            isOpen={isLayoutModalOpen}
            seriesId={seriesId}
            onModalClose={handleLayoutModalClose}
          />

          {hasJellyfin ? (
            <JellyfinViewModal
              isOpen={isJellyfinViewOpen}
              seriesId={seriesId}
              onModalClose={handleJellyfinViewClose}
            />
          ) : null}

          <DeleteSeriesModal
            isOpen={isDeleteSeriesModalOpen}
            seriesId={seriesId}
            onModalClose={handleDeleteSeriesModalClose}
          />
        </PageContentBody>
      </PageContent>
    </SeriesDetailsProvider>
  );
}

export default SeriesDetails;
