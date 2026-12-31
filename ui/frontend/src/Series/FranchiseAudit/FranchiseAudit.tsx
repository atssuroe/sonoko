// Sonoko: Series > Franchise Audit. Every franchise compared with AniDB's relations: the series and movies that are
// somewhere else than those would put them, why, and buttons to move them there or keep them. Shoko's groups can be
// compared with the franchises below.
import React, { useCallback, useMemo, useState } from 'react';
import Alert from 'Components/Alert';
import Button from 'Components/Link/Button';
import Link from 'Components/Link/Link';
import SpinnerButton from 'Components/Link/SpinnerButton';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import ConfirmModal from 'Components/Modal/ConfirmModal';
import PageContent from 'Components/Page/PageContent';
import PageContentBody from 'Components/Page/PageContentBody';
import PageHeading from 'Components/Page/PageHeading';
import TableRowCell from 'Components/Table/Cells/TableRowCell';
import Column from 'Components/Table/Column';
import Table from 'Components/Table/Table';
import TableBody from 'Components/Table/TableBody';
import TableRow from 'Components/Table/TableRow';
import { kinds } from 'Helpers/Props';
import {
  anidbAnimeUrl,
  kindName,
  relationName,
} from 'Series/Franchise/franchise';
import useSeries from 'Series/useSeries';
import { GroupsPreview } from 'Settings/Shoko/ShokoGroups';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import getSeriesPath from 'Utilities/Series/getSeriesPath';
import translate from 'Utilities/String/translate';
import useFranchiseAudit, {
  AuditHome,
  MisplacedAnime,
  useKeepAnime,
  useRestoreAnime,
} from './useFranchiseAudit';
import styles from './FranchiseAudit.module.css';

const COLUMNS: Column[] = [
  { name: 'anime', label: () => translate('AuditAnime'), isVisible: true },
  { name: 'from', label: () => translate('AuditNowIn'), isVisible: true },
  { name: 'to', label: () => translate('AuditBelongsIn'), isVisible: true },
  { name: 'why', label: () => translate('AuditWhy'), isVisible: true },
  { name: 'actions', label: '', isVisible: true },
];

const REASONS: Record<MisplacedAnime['reason'], string> = {
  placed: 'AuditReasonPlaced',
  split: 'AuditReasonSplit',
  cut: 'AuditReasonCut',
  other: 'AuditReasonOther',
};

interface FranchiseLinkProps {
  home: AuditHome;
  paths: Map<number, string>;
}

function FranchiseLink({ home, paths }: FranchiseLinkProps) {
  const path = paths.get(home.franchiseId);

  return path ? <Link to={path}>{home.title}</Link> : <>{home.title}</>;
}

interface AuditRowProps {
  item: MisplacedAnime;
  paths: Map<number, string>;
  canMove: boolean;
  isMoving: boolean;
  isBusy: boolean;
  onMove: (aids: number[]) => void;
  onKeep: (aid: number, isKept: boolean) => void;
}

function AuditRow({
  item,
  paths,
  canMove,
  isMoving,
  isBusy,
  onMove,
  onKeep,
}: AuditRowProps) {
  const { aid, title, kind, collected, from, to, path, reason, kept } = item;
  const handleMovePress = useCallback(() => onMove([aid]), [aid, onMove]);
  const handleKeepPress = useCallback(
    () => onKeep(aid, !kept),
    [aid, kept, onKeep]
  );
  const others = item.with.map((other) => other.title).join(', ');

  return (
    <TableRow>
      <TableRowCell className={styles.wrap}>
        <Link to={anidbAnimeUrl(aid)}>{title}</Link>
        <div className={styles.note}>{kindName(kind)}</div>
      </TableRowCell>
      <TableRowCell className={styles.wrap}>
        <FranchiseLink home={from} paths={paths} />
      </TableRowCell>
      <TableRowCell className={styles.wrap}>
        {to ? (
          <FranchiseLink home={to} paths={paths} />
        ) : (
          translate(collected ? 'AuditOwnFranchise' : 'AuditNoFranchise')
        )}
        {!to && others ? (
          <div className={styles.note}>
            {translate('AuditTogetherWith', { others })}
          </div>
        ) : null}
      </TableRowCell>
      <TableRowCell className={styles.wrap}>
        {to
          ? path
              .map((step) => `${relationName(step.relation)}: ${step.title}`)
              .join(' \u2192 ')
          : translate('AuditNoRelation')}
        <div className={styles.note}>{translate(REASONS[reason])}</div>
      </TableRowCell>
      <TableRowCell className={styles.wrap}>
        <div className={styles.actions}>
          {canMove && !kept ? (
            <SpinnerButton
              kind={kinds.PRIMARY}
              isSpinning={isMoving}
              isDisabled={isBusy}
              onPress={handleMovePress}
            >
              {translate('AuditMove')}
            </SpinnerButton>
          ) : null}
          <Button isDisabled={isBusy} onPress={handleKeepPress}>
            {translate(kept ? 'AuditListAgain' : 'AuditKeep')}
          </Button>
        </div>
      </TableRowCell>
    </TableRow>
  );
}

function FranchiseAudit() {
  const { data, error, isFetching, refetch } = useFranchiseAudit();
  const { data: allSeries } = useSeries();
  const { restore, isRestoring, restoring, done, restoreError } =
    useRestoreAnime();
  const { keep, isKeeping, keepError } = useKeepAnime();
  const [isKeptShown, setIsKeptShown] = useState(false);
  const [isConfirmOpen, setIsConfirmOpen] = useState(false);
  const [groupsKey, setGroupsKey] = useState(0);
  const paths = useMemo(
    () =>
      new Map(allSeries.map((series) => [series.id, getSeriesPath(series)])),
    [allSeries]
  );
  const misplaced = useMemo(
    () => data?.misplaced.filter((item) => !item.kept) ?? [],
    [data]
  );
  const kept = useMemo(
    () => data?.misplaced.filter((item) => item.kept) ?? [],
    [data]
  );
  const shown = isKeptShown && kept.length ? kept : misplaced;
  const isShowingKept = shown === kept;
  const canMove = data?.groupSync !== 'groups';
  const isBusy = isRestoring || isKeeping || isFetching;
  const failed = error ?? restoreError ?? keepError;

  const handleCheckPress = useCallback(() => {
    refetch();
  }, [refetch]);
  const handleKeptPress = useCallback(
    () => setIsKeptShown((isShown) => !isShown),
    []
  );
  const handleMoveAllPress = useCallback(() => setIsConfirmOpen(true), []);
  const handleConfirmCancel = useCallback(() => setIsConfirmOpen(false), []);
  const handleConfirm = useCallback(() => {
    setIsConfirmOpen(false);
    restore(misplaced.map(({ aid }) => aid));
  }, [misplaced, restore]);
  const handleGroupsPress = useCallback(
    () => setGroupsKey((key) => key + 1),
    []
  );

  return (
    <PageContent title={translate('FranchiseAudit')}>
      <PageContentBody>
        <PageHeading
          scope={translate('Series')}
          title={translate('FranchiseAudit')}
          meta={
            data
              ? [
                  translate('AuditCounts', {
                    anime: data.anime,
                    franchises: data.franchises,
                  }),
                  translate('AuditOutOfPlace', { count: misplaced.length }),
                ]
              : undefined
          }
          subtitle={translate('FranchiseAuditInfo')}
        />

        <div className={styles.buttons}>
          <SpinnerButton
            isSpinning={isFetching && !isRestoring}
            isDisabled={isBusy}
            onPress={handleCheckPress}
          >
            {translate('AuditCheckAgain')}
          </SpinnerButton>
          {canMove && misplaced.length > 1 ? (
            <SpinnerButton
              kind={kinds.PRIMARY}
              isSpinning={restoring.length > 1}
              isDisabled={isBusy}
              onPress={handleMoveAllPress}
            >
              {restoring.length > 1
                ? translate('AuditMoving', { done, count: restoring.length })
                : translate('AuditMoveAll', { count: misplaced.length })}
            </SpinnerButton>
          ) : null}
          {kept.length ? (
            <Button aria-pressed={isShowingKept} onPress={handleKeptPress}>
              {isShowingKept
                ? translate('AuditShowOutOfPlace')
                : translate('AuditShowKept', { count: kept.length })}
            </Button>
          ) : null}
        </div>

        {failed ? (
          <Alert kind={kinds.DANGER}>{getErrorMessage(failed)}</Alert>
        ) : null}

        {data && !canMove ? (
          <Alert kind={kinds.WARNING}>{translate('AuditGroupsLead')}</Alert>
        ) : null}

        {data?.groupSync === 'hybrid' && misplaced.length ? (
          <Alert kind={kinds.INFO}>{translate('AuditGroupsHybrid')}</Alert>
        ) : null}

        {data?.missing ? (
          <Alert kind={kinds.INFO}>
            {translate('AuditMissing', { count: data.missing })}
          </Alert>
        ) : null}

        {isFetching && !data ? <LoadingIndicator /> : null}

        {data && !shown.length ? (
          <Alert kind={kinds.SUCCESS}>{translate('AuditAllInPlace')}</Alert>
        ) : null}

        {shown.length ? (
          <Table columns={COLUMNS}>
            <TableBody>
              {shown.map((item) => (
                <AuditRow
                  key={item.aid}
                  item={item}
                  paths={paths}
                  canMove={canMove}
                  isMoving={restoring.length === 1 && restoring[0] === item.aid}
                  isBusy={isBusy}
                  onMove={restore}
                  onKeep={keep}
                />
              ))}
            </TableBody>
          </Table>
        ) : null}

        <div className={styles.section}>
          <h2>{translate('AuditShokoGroups')}</h2>
          <p>{translate('AuditShokoGroupsInfo')}</p>
          <div className={styles.buttons}>
            <Button onPress={handleGroupsPress}>
              {translate('AuditShokoGroupsCompare')}
            </Button>
          </div>
          {groupsKey ? (
            <GroupsPreview key={groupsKey} mode="franchises" />
          ) : null}
        </div>

        <ConfirmModal
          isOpen={isConfirmOpen}
          kind={kinds.PRIMARY}
          title={translate('AuditMoveAll', { count: misplaced.length })}
          message={translate('AuditMoveAllMessage', {
            count: misplaced.length,
          })}
          confirmLabel={translate('AuditMove')}
          onConfirm={handleConfirm}
          onCancel={handleConfirmCancel}
        />
      </PageContentBody>
    </PageContent>
  );
}

export default FranchiseAudit;
