// Sonoko: Activity > Timings. How long recent downloads took from the episode's release until Shoko knew them, step by
// step, and the settings that add a wait.
import React from 'react';
import Alert from 'Components/Alert';
import Link from 'Components/Link/Link';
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
import translate from 'Utilities/String/translate';
import {
  StepKey,
  TimedDownload,
  TimingStep,
  useTimings,
  useWaits,
  Wait,
} from './useTimings';
import styles from './Timings.module.css';

const STEPS: StepKey[] = ['publish', 'grab', 'download', 'handoff', 'identify'];

const COLUMNS: Column[] = [
  { name: 'series', label: () => translate('Series'), isVisible: true },
  {
    name: 'publish',
    label: () => translate('TimingsPublish'),
    isVisible: true,
  },
  { name: 'grab', label: () => translate('TimingsGrab'), isVisible: true },
  {
    name: 'download',
    label: () => translate('TimingsDownload'),
    isVisible: true,
  },
  {
    name: 'handoff',
    label: () => translate('TimingsHandoff'),
    isVisible: true,
  },
  {
    name: 'identify',
    label: () => translate('TimingsIdentify'),
    isVisible: true,
  },
  { name: 'total', label: () => translate('Total'), isVisible: true },
];

/** 45 s, 12 min, 3 h 5 min, 2 d 4 h. */
function duration(seconds: number | undefined) {
  if (seconds === undefined || seconds === null) {
    return '–';
  }

  if (seconds < 60) {
    return `${seconds} s`;
  }

  const minutes = Math.round(seconds / 60);

  if (minutes < 60) {
    return `${minutes} min`;
  }

  const hours = Math.floor(minutes / 60);

  if (hours < 24) {
    return minutes % 60 ? `${hours} h ${minutes % 60} min` : `${hours} h`;
  }

  return hours % 24
    ? `${Math.floor(hours / 24)} d ${hours % 24} h`
    : `${hours / 24} d`;
}

function stepTime(steps: TimingStep[], key: StepKey) {
  return duration(steps.find((step) => step.key === key)?.seconds);
}

function waitText({ key, value }: Wait) {
  switch (key) {
    case 'rssOff':
      return translate('TimingsWaitRssOff');
    case 'rssInterval':
      return translate('TimingsWaitRssInterval', { minutes: value ?? 0 });
    case 'delayProfile':
      return translate('TimingsWaitDelayProfile', { minutes: value ?? 0 });
    case 'seedThenMove':
      return translate('TimingsWaitSeedThenMove');
    case 'dubTimes':
      return translate('TimingsWaitDubTimes');
    case 'shokofinLink':
      return translate('TimingsWaitShokofinLink');
    case 'jellyfinDelay':
      return translate('TimingsWaitJellyfinDelay', { seconds: value ?? 0 });
    default:
      return key;
  }
}

function Waits() {
  const { data } = useWaits();

  if (!data?.length) {
    return null;
  }

  return (
    <div className={styles.warning}>
      <Alert kind={kinds.WARNING}>
        {translate('TimingsWaits')}
        <ul className={styles.waits}>
          {data.map((wait) => (
            <li key={wait.key}>
              {wait.link ? (
                <Link to={wait.link}>{waitText(wait)}</Link>
              ) : (
                waitText(wait)
              )}
            </li>
          ))}
        </ul>
      </Alert>
    </div>
  );
}

function DownloadRow({ download }: { download: TimedDownload }) {
  const { episodeNumbers, entryTitle, seriesId, seriesTitle } = download;
  const last = episodeNumbers[episodeNumbers.length - 1];
  const episodes =
    episodeNumbers.length > 1
      ? `${episodeNumbers[0]}–${last}`
      : `${last ?? ''}`;

  return (
    <TableRow>
      <TableRowCell>
        {seriesId ? (
          <Link to={`/series/${seriesId}`}>
            {entryTitle ?? seriesTitle} {episodes}
          </Link>
        ) : null}
        {download.releaseKind === 'dub' ? ` (${translate('TimingsDub')})` : ''}
        <div className={styles.release}>{download.releaseTitle}</div>
      </TableRowCell>
      {STEPS.map((key) => (
        <TableRowCell key={key}>{stepTime(download.steps, key)}</TableRowCell>
      ))}
      <TableRowCell>{duration(download.total)}</TableRowCell>
    </TableRow>
  );
}

function Timings() {
  const { data, isFetching, isFetched, error } = useTimings();

  return (
    <PageContent title={translate('Timings')}>
      <PageContentBody>
        <PageHeading
          scope={translate('Activity')}
          title={translate('Timings')}
        />

        <Waits />

        {isFetching && !isFetched ? <LoadingIndicator /> : null}

        {error ? (
          <Alert kind={kinds.DANGER}>{translate('TimingsLoadError')}</Alert>
        ) : null}

        {isFetched && !error && !data?.downloads.length ? (
          <Alert kind={kinds.INFO}>{translate('NoTimings')}</Alert>
        ) : null}

        {data?.downloads.length ? (
          <>
            <Alert kind={kinds.INFO}>{translate('TimingsHelpText')}</Alert>
            <Table columns={COLUMNS}>
              <TableBody>
                <TableRow>
                  <TableRowCell>
                    <strong>{translate('TimingsMedian')}</strong>
                  </TableRowCell>
                  {STEPS.map((key) => (
                    <TableRowCell key={key}>
                      <strong>{stepTime(data.medians, key)}</strong>
                    </TableRowCell>
                  ))}
                  <TableRowCell>
                    <strong>{duration(data.total)}</strong>
                  </TableRowCell>
                </TableRow>
                {data.downloads.map((download) => (
                  <DownloadRow key={download.id} download={download} />
                ))}
              </TableBody>
            </Table>
          </>
        ) : null}
      </PageContentBody>
    </PageContent>
  );
}

export default Timings;
