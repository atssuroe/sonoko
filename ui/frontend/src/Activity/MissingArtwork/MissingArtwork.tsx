// Sonoko: Activity > Missing Artwork. What the last check found missing in every library Shokofin fills: episodes
// without a picture of their own, and shows, seasons, movies and collections without one of a kind. Episodes can be
// given theirs from here.
import React, { useCallback, useMemo, useState } from 'react';
import {
  useCommand,
  useCommandExecuting,
  useExecuteCommand,
} from 'Commands/useCommands';
import Alert from 'Components/Alert';
import Button from 'Components/Link/Button';
import Link from 'Components/Link/Link';
import SpinnerButton from 'Components/Link/SpinnerButton';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import PageContent from 'Components/Page/PageContent';
import PageContentBody from 'Components/Page/PageContentBody';
import PageHeading from 'Components/Page/PageHeading';
import TableRowCell from 'Components/Table/Cells/TableRowCell';
import Column from 'Components/Table/Column';
import Table from 'Components/Table/Table';
import TableBody from 'Components/Table/TableBody';
import TableRow from 'Components/Table/TableRow';
import { kinds } from 'Helpers/Props';
import { STATES } from 'Series/Franchise/Artwork/ArtworkEpisodes';
import { LABELS } from 'Series/Franchise/Artwork/ArtworkPicture';
import { ArtworkSlot } from 'Series/Franchise/Artwork/useArtwork';
import useSeries from 'Series/useSeries';
import formatDateTime from 'Utilities/Date/formatDateTime';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import getSeriesPath from 'Utilities/Series/getSeriesPath';
import translate from 'Utilities/String/translate';
import useMissingArtwork, {
  MissingArtworkReport,
  MissingEpisode,
} from './useMissingArtwork';
import styles from './MissingArtwork.module.css';

const CHECK = 'CheckMissingArtwork';
const FILL = 'FillArtwork';

const FILL_LABELS: Partial<Record<ArtworkSlot, string>> = {
  still: 'ArtworkFillEpisodes',
  primary: 'ArtworkFillPosters',
  backdrop: 'ArtworkFillBackdrops',
  logo: 'ArtworkFillLogos',
  thumb: 'ArtworkFillThumbs',
  banner: 'ArtworkFillBanners',
};
const SLOTS: ArtworkSlot[] = [
  'still',
  'primary',
  'backdrop',
  'logo',
  'thumb',
  'banner',
];
const SHOWN = 200;
// How many episodes without a number a row names.
const NAMED = 5;

const COLUMNS: Column[] = [
  { name: 'name', label: () => translate('Name'), isVisible: true },
  {
    name: 'what',
    label: () => translate('ArtworkMissingWhat'),
    isVisible: true,
  },
  { name: 'library', label: () => translate('Library'), isVisible: true },
  { name: 'actions', label: '', isVisible: true },
];

interface Row {
  key: string;
  name: string;
  what: string;
  library: string;
  url: string;
  seriesId: number | null;
}

/** 1, 2, 3 and 7 as "1-3, 7". */
export function ranges(numbers: number[]) {
  const sorted = [...new Set(numbers)].sort((a, b) => a - b);
  const found: [number, number][] = [];

  sorted.forEach((number) => {
    const last = found[found.length - 1];

    if (last && last[1] === number - 1) {
      last[1] = number;
    } else {
      found.push([number, number]);
    }
  });

  return found
    .map(([from, to]) => (from === to ? `${from}` : `${from}\u2013${to}`))
    .join(', ');
}

function seasonName(season: number) {
  return season
    ? translate('SeasonNumberToken', { seasonNumber: season })
    : translate('Specials');
}

// Each name once, and only the first few.
export function someNames(names: string[]) {
  const unique = [...new Set(names)];
  const more = unique.length - NAMED;

  return more > 0
    ? [
        ...unique.slice(0, NAMED),
        translate('ArtworkMissingMore', { count: more }),
      ]
    : unique;
}

// One row for a season's episodes that lack a picture for the same reason. Jellyfin gives some episodes no show: those go by
// their series here.
function episodeRows(
  episodes: MissingEpisode[],
  titles: Map<number, string>
): Row[] {
  const groups = new Map<string, MissingEpisode[]>();

  episodes.forEach((episode) => {
    const key = [
      episode.library,
      episode.showId ?? `series-${episode.seriesId ?? episode.show}`,
      episode.season,
      episode.state,
      episode.tried,
    ].join('/');

    groups.set(key, [...(groups.get(key) ?? []), episode]);
  });

  return [...groups].map(([key, group]) => {
    const [{ show, season, state, tried, library, url, seriesId }] = group;
    const numbers = group.flatMap(({ number }) => number ?? []);
    const unnumbered = group.flatMap(({ number, name }) =>
      number === null && name ? [name] : []
    );
    const title =
      show ?? (seriesId === null ? undefined : titles.get(seriesId));
    const listed = [ranges(numbers), ...someNames(unnumbered)].filter(Boolean);

    return {
      key,
      name: [
        title ?? translate('ArtworkMissingNoShow', { count: group.length }),
        season === null ? null : seasonName(season),
      ]
        .filter(Boolean)
        .join(' \u00b7 '),
      what: [
        translate('ArtworkMissingEpisodes', { episodes: listed.join(', ') }),
        translate(STATES[state]),
        tried ? translate('ArtworkMissingTried') : null,
      ]
        .filter(Boolean)
        .join('. '),
      library,
      url,
      seriesId,
    };
  });
}

function rowsOf(
  report: MissingArtworkReport,
  slot: ArtworkSlot,
  titles: Map<number, string>
): Row[] {
  if (slot === 'still') {
    return episodeRows(report.episodes, titles);
  }

  return report.items
    .filter(({ missing }) => missing.includes(slot))
    .map(({ id, name, show, library, url, seriesId, tried }) => ({
      key: id,
      name: show ? `${show} \u00b7 ${name}` : name ?? '',
      what: [
        translate('ArtworkMissingKind', {
          label: translate(LABELS[slot]).toLowerCase(),
        }),
        tried.includes(slot) ? translate('ArtworkMissingNotFound') : null,
      ]
        .filter(Boolean)
        .join('. '),
      library: library ?? translate('Collection'),
      url,
      seriesId,
    }));
}

interface SlotButtonProps {
  slot: ArtworkSlot;
  count: number;
  isSelected: boolean;
  onSelect: (slot: ArtworkSlot) => void;
}

function SlotButton({ slot, count, isSelected, onSelect }: SlotButtonProps) {
  const handlePress = useCallback(() => onSelect(slot), [onSelect, slot]);

  return (
    <Button
      kind={isSelected ? kinds.PRIMARY : kinds.DEFAULT}
      aria-pressed={isSelected}
      onPress={handlePress}
    >
      {`${translate(LABELS[slot])} (${count})`}
    </Button>
  );
}

interface ReportProps {
  report: MissingArtworkReport;
  slot: ArtworkSlot;
  onSlotChange: (slot: ArtworkSlot) => void;
}

function Report({ report, slot, onSlotChange }: ReportProps) {
  const [shown, setShown] = useState(SHOWN);
  const { data: allSeries } = useSeries();
  const paths = useMemo(
    () =>
      new Map(
        allSeries.map((series) => [
          series.id,
          `${getSeriesPath(series)}/artwork`,
        ])
      ),
    [allSeries]
  );
  const titles = useMemo(
    () => new Map(allSeries.map(({ id, title }) => [id, title])),
    [allSeries]
  );
  const rows = useMemo(
    () => rowsOf(report, slot, titles),
    [report, slot, titles]
  );
  const handleSelect = useCallback(
    (newSlot: ArtworkSlot) => {
      onSlotChange(newSlot);
      setShown(SHOWN);
    },
    [onSlotChange]
  );
  const handleMorePress = useCallback(
    () => setShown((count) => count + SHOWN),
    []
  );

  return (
    <>
      <div className={styles.buttons} role="group">
        {SLOTS.map((name) => (
          <SlotButton
            key={name}
            slot={name}
            count={
              name === 'still'
                ? report.episodes.length
                : report.items.filter(({ missing }) => missing.includes(name))
                    .length
            }
            isSelected={name === slot}
            onSelect={handleSelect}
          />
        ))}
      </div>

      {rows.length ? (
        <Table columns={COLUMNS}>
          <TableBody>
            {rows.slice(0, shown).map((row) => {
              const path =
                row.seriesId === null ? undefined : paths.get(row.seriesId);

              return (
                <TableRow key={row.key}>
                  <TableRowCell>
                    {path ? <Link to={path}>{row.name}</Link> : row.name}
                  </TableRowCell>
                  <TableRowCell>{row.what}</TableRowCell>
                  <TableRowCell>{row.library}</TableRowCell>
                  <TableRowCell>
                    <Link to={row.url}>{translate('OpenInJellyfin')}</Link>
                  </TableRowCell>
                </TableRow>
              );
            })}
          </TableBody>
        </Table>
      ) : (
        <Alert kind={kinds.SUCCESS}>{translate('ArtworkMissingNothing')}</Alert>
      )}

      {rows.length > shown ? (
        <Button onPress={handleMorePress}>
          {translate('ArtworkShowMore', { count: rows.length - shown })}
        </Button>
      ) : null}
    </>
  );
}

function MissingArtwork() {
  const { data, error, isFetching, refetch } = useMissingArtwork();
  const executeCommand = useExecuteCommand();
  const isChecking = useCommandExecuting(CHECK);
  const isFilling = useCommandExecuting(FILL);
  const isRunning = isChecking || isFilling;
  const [slot, setSlot] = useState<ArtworkSlot>('still');
  const [pressed, setPressed] = useState<'check' | 'fill' | null>(null);
  // The command last started here, for what came of it.
  const [ran, setRan] = useState(CHECK);
  const last = useCommand(ran);

  const handleCheckPress = useCallback(() => {
    setPressed('check');
    setRan(CHECK);
    executeCommand({ name: CHECK, fill: false }, () => {
      refetch();
    });
  }, [executeCommand, refetch]);
  const handleFillPress = useCallback(() => {
    const isEpisodes = slot === 'still';

    setPressed('fill');
    setRan(isEpisodes ? CHECK : FILL);
    executeCommand(
      isEpisodes ? { name: CHECK, fill: true } : { name: FILL, slots: [slot] },
      () => {
        refetch();
      }
    );
  }, [executeCommand, refetch, slot]);

  return (
    <PageContent title={translate('MissingArtwork')}>
      <PageContentBody>
        <PageHeading
          scope={translate('Activity')}
          title={translate('MissingArtwork')}
          meta={
            data?.at
              ? [
                  translate('ArtworkMissingChecked', {
                    at: formatDateTime(data.at, 'MMM D YYYY', 'h:mm A'),
                  }),
                  translate('ArtworkEpisodes', { count: data.episodeCount }),
                ]
              : undefined
          }
          subtitle={translate('MissingArtworkInfo')}
        />

        <div className={styles.buttons}>
          <SpinnerButton
            isSpinning={isRunning && pressed !== 'fill'}
            isDisabled={isRunning}
            onPress={handleCheckPress}
          >
            {translate('ArtworkMissingCheck')}
          </SpinnerButton>
          <SpinnerButton
            kind={kinds.PRIMARY}
            isSpinning={isRunning && pressed === 'fill'}
            isDisabled={isRunning}
            onPress={handleFillPress}
          >
            {translate(FILL_LABELS[slot] ?? 'ArtworkFillEpisodes')}
          </SpinnerButton>
        </div>

        {isFetching && !data ? <LoadingIndicator /> : null}

        {error ? (
          <Alert kind={kinds.DANGER}>{getErrorMessage(error)}</Alert>
        ) : null}

        {pressed && !isRunning && last?.message ? (
          <Alert kind={last.status === 'completed' ? kinds.INFO : kinds.DANGER}>
            {last.message}
          </Alert>
        ) : null}

        {data && !data.at ? (
          <Alert kind={kinds.INFO}>{translate('ArtworkMissingNever')}</Alert>
        ) : null}

        {data?.at ? (
          <Report report={data} slot={slot} onSlotChange={setSlot} />
        ) : null}
      </PageContentBody>
    </PageContent>
  );
}

export default MissingArtwork;
