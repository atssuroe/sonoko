// Sonoko: one AniDB episode of a franchise entry, with Shoko's file state.
import React, { useCallback } from 'react';
import Icon, { IconKind, IconName } from 'Components/Icon';
import Label from 'Components/Label';
import Link from 'Components/Link/Link';
import MonitorToggleButton from 'Components/MonitorToggleButton';
import RelativeDateCell from 'Components/Table/Cells/RelativeDateCell';
import TableRowCell from 'Components/Table/Cells/TableRowCell';
import Column from 'Components/Table/Column';
import TableRow from 'Components/Table/TableRow';
import Episode from 'Episode/Episode';
import EpisodeSearchCell from 'Episode/EpisodeSearchCell';
import { icons, kinds } from 'Helpers/Props';
import { Kind } from 'Helpers/Props/kinds';
import translate from 'Utilities/String/translate';
import { anidbEpisodeUrl } from './franchise';
import styles from './FranchiseEpisodeRow.module.css';

const TYPE_PREFIX: Record<string, string> = {
  special: 'S',
  credit: 'C',
  trailer: 'T',
  parody: 'P',
  other: 'O',
};

/** AniDB's episode number: 1, 2… for regular episodes; S1, C1, T1… for the rest. */
export function anidbNumber(
  episode: Pick<Episode, 'episodeNumber' | 'episodeType'>
) {
  const prefix = TYPE_PREFIX[episode.episodeType ?? 'regular'] ?? '';

  return `${prefix}${episode.episodeNumber}`;
}

/** M4: a grab of the episode, from the queue (bible, "Grab states"). */
export interface EpisodeGrab {
  grabState: string;
  progress: number;
  title: string;
  errorMessage?: string;
}

/** The bible's grab state icons on episode rows. */
function grabIcon(grab: EpisodeGrab): [IconName, IconKind, string, boolean] {
  const percent = Math.round(grab.progress * 100);

  switch (grab.grabState) {
    case 'grabbed':
      return [
        icons.PENDING,
        kinds.DEFAULT,
        translate('GrabStateGrabbed'),
        false,
      ];
    case 'downloading':
      return [
        icons.DOWNLOADING,
        kinds.PURPLE,
        translate('GrabStateDownloading', { percent }),
        false,
      ];
    case 'needs_target':
      return [
        icons.FOLDER,
        kinds.WARNING,
        translate('GrabStateNeedsTarget'),
        false,
      ];
    case 'placed':
      return [icons.PENDING, kinds.INFO, translate('GrabStatePlaced'), false];
    case 'hashing':
      return [icons.SPINNER, kinds.INFO, translate('GrabStateHashing'), true];
    case 'verified_other':
      return [
        icons.CHECK,
        kinds.WARNING,
        translate('GrabStateVerifiedOther'),
        false,
      ];
    case 'unrecognized':
      return [
        icons.UNKNOWN,
        kinds.DANGER,
        grab.errorMessage ?? translate('GrabStateUnrecognized'),
        false,
      ];
    default:
      return [
        icons.FATAL,
        kinds.DANGER,
        grab.errorMessage ?? grab.grabState,
        false,
      ];
  }
}

function EpisodeState({
  status,
  fileCount,
  monitored,
  grab,
}: {
  status?: string;
  fileCount?: number;
  monitored: boolean;
  grab?: EpisodeGrab;
}) {
  if (grab && status !== 'have') {
    const [name, grabKind, label, isSpinning] = grabIcon(grab);
    const percent = Math.round(grab.progress * 100);

    return (
      <span className={styles.state}>
        <Icon
          name={name}
          kind={grabKind}
          title={`${label}: ${grab.title}`}
          isSpinning={isSpinning}
        />
        {grab.grabState === 'downloading' ? ` ${percent}%` : null}
      </span>
    );
  }

  let icon = icons.MISSING;
  let kind: Kind = kinds.DANGER;
  let text = translate('Missing');

  if (status === 'have') {
    icon = icons.CHECK;
    kind = kinds.SUCCESS;
    text = translate('InShoko');
  } else if (status === 'grabbed') {
    icon = icons.DOWNLOADING;
    kind = kinds.PURPLE;
    text = translate('Downloading');
  } else if (status === 'unaired') {
    icon = icons.NOT_AIRED;
    kind = kinds.DEFAULT;
    text = translate('Unaired');
  } else if (status === 'ignored' || !monitored) {
    icon = icons.UNMONITORED;
    kind = kinds.WARNING;
    text = translate('Unmonitored');
  }

  return (
    <span className={styles.state}>
      <Icon name={icon} kind={kind} title={text} />
      {fileCount && fileCount > 1 ? (
        <Label
          className={styles.duplicate}
          kind={kinds.WARNING}
          title={translate('DuplicateFilesTooltip', { count: fileCount })}
        >
          {translate('DuplicateFiles', { count: fileCount })}
        </Label>
      ) : null}
    </span>
  );
}

interface FranchiseEpisodeRowProps {
  episode: Episode;
  seriesTitle: string;
  grab?: EpisodeGrab;
  columns: Column[];
  entryMonitored: boolean;
  isSaving?: boolean;
  onMonitorEpisodePress: (
    episodeId: number,
    value: boolean,
    { shiftKey }: { shiftKey: boolean }
  ) => void;
}

function FranchiseEpisodeRow({
  episode,
  seriesTitle,
  grab,
  columns,
  entryMonitored,
  isSaving,
  onMonitorEpisodePress,
}: FranchiseEpisodeRowProps) {
  const {
    id,
    seriesId,
    seasonNumber,
    episodeNumber,
    eid,
    monitored,
    absoluteEpisodeNumber,
    title,
    airDate,
    status,
    fileCount,
  } = episode;

  const handleMonitorPress = useCallback(
    (value: boolean, options: { shiftKey: boolean }) => {
      onMonitorEpisodePress(id, value, options);
    },
    [id, onMonitorEpisodePress]
  );

  return (
    <TableRow>
      {columns.map(({ name, isVisible }) => {
        if (!isVisible) {
          return null;
        }

        if (name === 'monitored') {
          return (
            <TableRowCell key={name} className={styles.monitored}>
              <MonitorToggleButton
                monitored={monitored}
                isDisabled={!entryMonitored && !monitored}
                isSaving={isSaving}
                onPress={handleMonitorPress}
              />
            </TableRowCell>
          );
        }

        if (name === 'episodeNumber') {
          return (
            <TableRowCell key={name} className={styles.episodeNumber}>
              {anidbNumber(episode)}
            </TableRowCell>
          );
        }

        if (name === 'absoluteEpisodeNumber') {
          return (
            <TableRowCell key={name} className={styles.episodeNumber}>
              {absoluteEpisodeNumber ?? ''}
            </TableRowCell>
          );
        }

        if (name === 'title') {
          return (
            <TableRowCell key={name} className={styles.title}>
              {eid ? (
                <Link
                  to={anidbEpisodeUrl(eid)}
                  title={translate('OpenOnAniDb')}
                >
                  {title || translate('TBA')}
                </Link>
              ) : (
                title || translate('TBA')
              )}
            </TableRowCell>
          );
        }

        if (name === 'airDate') {
          return <RelativeDateCell key={name} date={airDate || undefined} />;
        }

        if (name === 'status') {
          return (
            <TableRowCell key={name} className={styles.status}>
              <EpisodeState
                status={status}
                fileCount={fileCount}
                monitored={monitored}
                grab={grab}
              />
            </TableRowCell>
          );
        }

        if (name === 'actions') {
          return (
            <EpisodeSearchCell
              key={name}
              episodeId={id}
              episodeEntity="episodes"
              seriesId={seriesId}
              seriesTitle={seriesTitle}
              seasonNumber={seasonNumber}
              episodeNumber={episodeNumber}
              episodeTitle={title}
            />
          );
        }

        return null;
      })}
    </TableRow>
  );
}

export default FranchiseEpisodeRow;
