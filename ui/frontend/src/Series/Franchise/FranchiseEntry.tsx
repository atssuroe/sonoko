// Sonoko: one AniDB entry of a franchise, where Sonarr shows a season.
import React, {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import CommandNames from 'Commands/CommandNames';
import { useCommands, useExecuteCommand } from 'Commands/useCommands';
import Icon from 'Components/Icon';
import Label from 'Components/Label';
import IconButton from 'Components/Link/IconButton';
import Link from 'Components/Link/Link';
import SpinnerIconButton from 'Components/Link/SpinnerIconButton';
import MonitorToggleButton from 'Components/MonitorToggleButton';
import Table from 'Components/Table/Table';
import TableBody from 'Components/Table/TableBody';
import Popover from 'Components/Tooltip/Popover';
import Episode from 'Episode/Episode';
import { getQueryKey, useToggleEpisodesMonitored } from 'Episode/useEpisode';
import useEpisodes from 'Episode/useEpisodes';
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import { icons, kinds, sizes, tooltipPositions } from 'Helpers/Props';
import { SortDirection } from 'Helpers/Props/sortDirections';
import SeasonInfo from 'Series/Details/SeasonInfo';
import SeasonProgressLabel from 'Series/Details/SeasonProgressLabel';
import seasonStyles from 'Series/Details/SeriesDetailsSeason.module.css';
import SeasonInteractiveSearchModal from 'Series/Search/SeasonInteractiveSearchModal';
import { Season, Statistics } from 'Series/Series';
import { useSingleSeries, useToggleSeasonMonitored } from 'Series/useSeries';
import { useUiSettingsValues } from 'Settings/UI/useUiSettings';
import { TableOptionsChangePayload } from 'typings/Table';
import { findCommand, isCommandExecuting } from 'Utilities/Command';
import isAfter from 'Utilities/Date/isAfter';
import clientSideFilterAndSort from 'Utilities/Filter/clientSideFilterAndSort';
import translate from 'Utilities/String/translate';
import getToggledRange from 'Utilities/Table/getToggledRange';
import {
  anidbAnimeUrl,
  formatAirRange,
  isRegular,
  kindName,
  relationName,
  shokoSeriesUrl,
} from './franchise';
import {
  setFranchiseEpisodeOptions,
  setFranchiseEpisodeSort,
  useFranchiseEpisodeOptions,
} from './franchiseEpisodeOptionsStore';
import FranchiseEpisodeRow, { EpisodeGrab } from './FranchiseEpisodeRow';
import styles from './FranchiseEntry.module.css';

interface FranchiseEntryProps {
  seriesId: number;
  season: Season;
  isExpanded?: boolean;
  onExpandPress: (seasonNumber: number, isExpanded: boolean) => void;
}

function FranchiseEntry({
  seriesId,
  season,
  isExpanded,
  onExpandPress,
}: FranchiseEntryProps) {
  const {
    seasonNumber,
    monitored,
    title,
    aid,
    kind,
    relationBadge,
    airRange,
    anidbEpisodeCount,
    shokoSeriesId,
    statistics = {} as Statistics,
  } = season;

  const series = useSingleSeries(seriesId)!;
  const uiSettings = useUiSettingsValues();
  const { data: episodes } = useEpisodes({ seriesId });
  const { columns, sortKey, sortDirection } = useFranchiseEpisodeOptions();
  // M4: this franchise's grabs, for the episode rows' state icons.
  const { data: queue } = useApiQuery<
    (EpisodeGrab & { episodeIds: number[] })[]
  >({
    path: '/queue/details',
    queryParams: { seriesId },
  });
  const grabs = useMemo(() => {
    const byEpisode = new Map<number, EpisodeGrab>();
    (queue ?? []).forEach((record) => {
      record.episodeIds.forEach((id) => {
        if (!byEpisode.has(id)) {
          byEpisode.set(id, record);
        }
      });
    });
    return byEpisode;
  }, [queue]);

  const { regular, extras } = useMemo(() => {
    const { data: sorted } = clientSideFilterAndSort(
      episodes.filter((episode) => episode.seasonNumber === seasonNumber),
      { sortKey, sortDirection }
    );

    return {
      regular: sorted.filter(isRegular),
      extras: sorted.filter((episode) => !isRegular(episode)),
    };
  }, [episodes, seasonNumber, sortKey, sortDirection]);

  const { toggleEpisodesMonitored, isToggling, togglingEpisodeIds } =
    useToggleEpisodesMonitored(getQueryKey('episodes')!);
  const { toggleSeasonMonitored, isTogglingSeasonMonitored } =
    useToggleSeasonMonitored(seriesId);

  const lastToggledEpisode = useRef<number | null>(null);
  const hasSetInitialExpand = useRef(false);

  const entryTitle = title || translate('AniDbAnimeNumber', { aid: aid ?? 0 });
  const kindLabel = kindName(kind);
  const relationLabel = relationName(relationBadge);
  const airRangeText = formatAirRange(
    airRange,
    uiSettings?.shortDateFormat ?? 'MMM D YYYY'
  );
  const shokoUrl = shokoSeriesUrl(series.shokoUrl, shokoSeriesId);
  const showLabel = isExpanded
    ? translate('HideEpisodesForSeason', { season: entryTitle })
    : translate('ShowEpisodesForSeason', { season: entryTitle });

  const handleMonitorEntryPress = useCallback(
    (value: boolean) => {
      toggleSeasonMonitored({ seasonNumber, monitored: value });
    },
    [seasonNumber, toggleSeasonMonitored]
  );

  const executeCommand = useExecuteCommand();
  const { data: commands } = useCommands();
  const isSearching = isCommandExecuting(
    findCommand(commands, {
      name: CommandNames.SeasonSearch,
      seriesId,
      seasonNumber,
    })
  );
  const [isInteractiveSearchOpen, setIsInteractiveSearchOpen] = useState(false);

  const handleSearchPress = useCallback(() => {
    executeCommand({
      name: CommandNames.SeasonSearch,
      seriesId,
      seasonNumber,
    });
  }, [seriesId, seasonNumber, executeCommand]);

  const handleInteractiveSearchPress = useCallback(() => {
    setIsInteractiveSearchOpen(true);
  }, []);

  const handleInteractiveSearchClose = useCallback(() => {
    setIsInteractiveSearchOpen(false);
  }, []);

  const handleExpandPress = useCallback(() => {
    onExpandPress(seasonNumber, !isExpanded);
  }, [seasonNumber, isExpanded, onExpandPress]);

  const handleMonitorEpisodePress = useCallback(
    (
      episodeId: number,
      value: boolean,
      { shiftKey }: { shiftKey: boolean }
    ) => {
      const items = [...regular, ...extras];
      const lastToggled = lastToggledEpisode.current;
      const episodeIds = new Set([episodeId]);

      if (shiftKey && lastToggled) {
        const { lower, upper } = getToggledRange(items, episodeId, lastToggled);

        for (let i = lower; i < upper; i++) {
          episodeIds.add(items[i].id);
        }
      }

      lastToggledEpisode.current = episodeId;

      toggleEpisodesMonitored({
        episodeIds: Array.from(episodeIds),
        monitored: value,
      });
    },
    [regular, extras, toggleEpisodesMonitored]
  );

  const handleSortPress = useCallback(
    (key: string, direction?: SortDirection) => {
      setFranchiseEpisodeSort({ sortKey: key, sortDirection: direction });
    },
    []
  );

  const handleTableOptionChange = useCallback(
    (payload: TableOptionsChangePayload) => {
      setFranchiseEpisodeOptions(payload);
    },
    []
  );

  useEffect(() => {
    const items = [...regular, ...extras];

    if (hasSetInitialExpand.current || items.length === 0) {
      return;
    }

    hasSetInitialExpand.current = true;

    // Like Sonarr: open entries that are airing, about to, or have no dates yet.
    const expand =
      items.some(
        (item) => isAfter(item.airDate) || isAfter(item.airDate, { days: -30 })
      ) || items.every((item) => !item.airDate);

    onExpandPress(seasonNumber, expand);
  }, [regular, extras, seasonNumber, onExpandPress]);

  const renderTable = (items: Episode[]) => (
    <Table
      columns={columns}
      sortKey={sortKey}
      sortDirection={sortDirection}
      onSortPress={handleSortPress}
      onTableOptionChange={handleTableOptionChange}
    >
      <TableBody>
        {items.map((episode) => (
          <FranchiseEpisodeRow
            key={episode.id}
            episode={episode}
            seriesTitle={series.title}
            grab={grabs.get(episode.id)}
            columns={columns}
            entryMonitored={monitored}
            isSaving={isToggling && togglingEpisodeIds.includes(episode.id)}
            onMonitorEpisodePress={handleMonitorEpisodePress}
          />
        ))}
      </TableBody>
    </Table>
  );

  return (
    <div className={seasonStyles.season}>
      <div className={seasonStyles.header}>
        <div className={styles.left}>
          <MonitorToggleButton
            monitored={monitored}
            isDisabled={!series.monitored && !monitored}
            isSaving={isTogglingSeasonMonitored}
            size={24}
            title={translate(
              monitored ? 'StopMonitoringSeason' : 'MonitorSeason',
              { season: entryTitle }
            )}
            onPress={handleMonitorEntryPress}
          />

          <div className={styles.info}>
            <div className={styles.titleRow}>
              <span className={styles.title} title={entryTitle}>
                {entryTitle}
              </span>

              {kindLabel ? (
                <Label className={styles.badge} kind={kinds.INFO}>
                  {kindLabel}
                </Label>
              ) : null}

              {relationLabel ? (
                <Label className={styles.badge} kind={kinds.DEFAULT}>
                  {relationLabel}
                </Label>
              ) : null}
            </div>

            <div className={styles.subtitle}>
              {airRangeText ? <span>{airRangeText}</span> : null}

              {anidbEpisodeCount ? (
                <span>
                  {translate('AniDbEpisodeCount', { count: anidbEpisodeCount })}
                </span>
              ) : null}
            </div>
          </div>

          <div className={seasonStyles.seasonStats}>
            <Popover
              className={seasonStyles.episodeCountTooltip}
              canFlip={true}
              anchor={
                <SeasonProgressLabel
                  className={seasonStyles.seasonStatsLabel}
                  seriesId={seriesId}
                  seasonNumber={seasonNumber}
                  monitored={monitored}
                  episodeCount={statistics.episodeCount ?? 0}
                  episodeFileCount={statistics.episodeFileCount ?? 0}
                />
              }
              title={translate('EntryInformation')}
              body={
                <SeasonInfo
                  totalEpisodeCount={statistics.totalEpisodeCount ?? 0}
                  monitoredEpisodeCount={statistics.monitoredEpisodeCount ?? 0}
                  episodeFileCount={statistics.episodeFileCount ?? 0}
                  sizeOnDisk={statistics.sizeOnDisk ?? 0}
                />
              }
              position={tooltipPositions.BOTTOM}
            />
          </div>
        </div>

        <Link
          className={styles.expandButton}
          aria-label={showLabel}
          onPress={handleExpandPress}
        >
          <span className={styles.expandButtonIcon}>
            <Icon
              name={isExpanded ? icons.COLLAPSE : icons.EXPAND}
              title={showLabel}
              size={24}
            />
          </span>
        </Link>

        <div className={seasonStyles.actions}>
          {/* M3: search the entry (its monitored missing episodes), or search it interactively. */}
          <SpinnerIconButton
            className={seasonStyles.actionButton}
            name={icons.SEARCH}
            title={translate('SearchForMonitoredEpisodesSeason')}
            aria-label={translate('SearchForMonitoredEpisodesSeason')}
            size={18}
            isSpinning={isSearching}
            isDisabled={isSearching || !monitored || !series.monitored}
            onPress={handleSearchPress}
          />

          <IconButton
            className={seasonStyles.actionButton}
            name={icons.INTERACTIVE}
            title={translate('InteractiveSearch')}
            aria-label={translate('InteractiveSearch')}
            size={18}
            isDisabled={!regular.length}
            onPress={handleInteractiveSearchPress}
          />

          {aid ? (
            <IconButton
              className={seasonStyles.actionButton}
              name={icons.EXTERNAL_LINK}
              title={translate('OpenOnAniDb')}
              aria-label={translate('OpenOnAniDb')}
              size={18}
              to={anidbAnimeUrl(aid)}
            />
          ) : (
            <span className={styles.actionPlaceholder} aria-hidden="true" />
          )}

          {shokoUrl ? (
            <IconButton
              className={seasonStyles.actionButton}
              name={icons.SERIES_CONTINUING}
              title={translate('OpenInShoko')}
              aria-label={translate('OpenInShoko')}
              size={18}
              to={shokoUrl}
            />
          ) : (
            // Every entry keeps the same buttons' width, so the expand arrows line up.
            <span className={styles.actionPlaceholder} aria-hidden="true" />
          )}
        </div>
      </div>

      {isExpanded ? (
        <div className={seasonStyles.episodes}>
          {regular.length ? (
            renderTable(regular)
          ) : (
            <div className={seasonStyles.noEpisodes}>
              {translate('NoEpisodesInThisSeason')}
            </div>
          )}

          {extras.length ? (
            <div className={styles.extras}>
              <div className={styles.extrasHeading}>
                <Label kind={kinds.DEFAULT} size={sizes.SMALL}>
                  {translate('Extras')}
                </Label>
                <span>{translate('ExtrasDescription')}</span>
              </div>
              {renderTable(extras)}
            </div>
          ) : null}

          <div className={seasonStyles.collapseButtonContainer}>
            <IconButton
              iconClassName={seasonStyles.collapseButtonIcon}
              name={icons.COLLAPSE}
              size={20}
              title={showLabel}
              aria-label={showLabel}
              onPress={handleExpandPress}
            />
          </div>
        </div>
      ) : null}

      <SeasonInteractiveSearchModal
        isOpen={isInteractiveSearchOpen}
        episodeCount={regular.length}
        seriesId={seriesId}
        seasonNumber={seasonNumber}
        seasonTitle={entryTitle}
        onModalClose={handleInteractiveSearchClose}
      />
    </div>
  );
}

export default FranchiseEntry;
