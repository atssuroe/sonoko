// Sonoko: Settings > Indexers > Torrent RSS Feeds. RSS sync reads each enabled feed beside Prowlarr's RSS indexers
// and grabs its releases for monitored episodes of airing entries. A feed's address is kept encrypted (a private
// tracker's carries a passkey) and reads back as ********, with a hint to recognise it by.
import { useMutation, useQueryClient } from '@tanstack/react-query';
import React, { useCallback, useState } from 'react';
import Alert from 'Components/Alert';
import FieldSet from 'Components/FieldSet';
import FormInput from 'Components/Form/FormInput';
import FormInputHelpText from 'Components/Form/FormInputHelpText';
import FormLabel from 'Components/Form/FormLabel';
import FormRow from 'Components/Form/FormRow';
import Label from 'Components/Label';
import Button from 'Components/Link/Button';
import SpinnerButton from 'Components/Link/SpinnerButton';
import Modal from 'Components/Modal/Modal';
import ModalBody from 'Components/Modal/ModalBody';
import ModalContent from 'Components/Modal/ModalContent';
import ModalFooter from 'Components/Modal/ModalFooter';
import ModalHeader from 'Components/Modal/ModalHeader';
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import { inputTypes, kinds } from 'Helpers/Props';
import { apiErrorText, usePostJson } from 'Settings/Shoko/connection';
import { CheckInputChanged, InputChanged } from 'typings/inputs';
import fetchJson, { ApiError } from 'Utilities/Fetch/fetchJson';
import getQueryPath from 'Utilities/Fetch/getQueryPath';
import translate from 'Utilities/String/translate';
import styles from './ProwlarrSettings.module.css';

export interface TorrentFeed {
  id: number;
  name: string;
  url: string;
  urlHint: string;
  enable: boolean;
  priority: number;
  seedRatio: number | null;
  seedTime: number | null;
  lastCheckedAt: string | null;
  lastCount: number | null;
  lastError: string | null;
}

interface FeedBody {
  id?: number;
  name: string;
  url: string;
  enable: boolean;
  priority: number;
  seedRatio: number | null;
  seedTime: number | null;
}

interface TestResult {
  count: number;
  titles: string[];
}

const FEEDS = '/torrentfeed';

function useSaveFeed() {
  const queryClient = useQueryClient();

  return useMutation<TorrentFeed, ApiError, FeedBody>({
    mutationFn: (body) =>
      fetchJson<TorrentFeed, FeedBody>({
        path: getQueryPath(body.id ? `${FEEDS}/${body.id}` : FEEDS),
        method: body.id ? 'PUT' : 'POST',
        body,
        headers: {
          'X-Api-Key': window.Sonoko.apiKey,
          'X-Sonoko-Client': 'Sonoko',
        },
      }),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: [FEEDS] });
    },
  });
}

function useDeleteFeed() {
  const queryClient = useQueryClient();

  return useMutation<unknown, ApiError, number>({
    mutationFn: (id) =>
      fetchJson<unknown, undefined>({
        path: getQueryPath(`${FEEDS}/${id}`),
        method: 'DELETE',
        headers: {
          'X-Api-Key': window.Sonoko.apiKey,
          'X-Sonoko-Client': 'Sonoko',
        },
      }),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: [FEEDS] });
    },
  });
}

interface Draft {
  name: string;
  url: string;
  enable: boolean;
  priority: number;
  seedRatio: string;
  seedTime: number;
}

function draftOf(feed?: TorrentFeed): Draft {
  return {
    name: feed?.name ?? '',
    url: feed?.url ?? '',
    enable: feed?.enable ?? true,
    priority: feed?.priority ?? 25,
    seedRatio: feed?.seedRatio == null ? '' : String(feed.seedRatio),
    seedTime: feed?.seedTime ?? 0,
  };
}

function bodyOf(draft: Draft, id?: number): FeedBody {
  const ratio = parseFloat(draft.seedRatio);

  return {
    id,
    name: draft.name,
    url: draft.url,
    enable: draft.enable,
    priority: draft.priority,
    seedRatio: draft.seedRatio.trim() && !isNaN(ratio) ? ratio : null,
    seedTime: draft.seedTime > 0 ? draft.seedTime : null,
  };
}

interface FeedModalProps {
  feed?: TorrentFeed;
  onModalClose: () => void;
}

function FeedModalContent({ feed, onModalClose }: FeedModalProps) {
  const [draft, setDraft] = useState<Draft>(() => draftOf(feed));
  const save = useSaveFeed();
  const remove = useDeleteFeed();
  const test = usePostJson<FeedBody, TestResult>(`${FEEDS}/test`);

  const handleChange = useCallback(
    ({ name, value }: InputChanged<string | number | null>) => {
      setDraft((current) => ({ ...current, [name]: value ?? '' }));
    },
    []
  );

  const handleCheck = useCallback(({ name, value }: CheckInputChanged) => {
    setDraft((current) => ({ ...current, [name]: value }));
  }, []);

  const handleTest = useCallback(() => {
    test.post(bodyOf(draft, feed?.id));
  }, [test, draft, feed]);

  const handleSave = useCallback(() => {
    save.mutate(bodyOf(draft, feed?.id), { onSuccess: onModalClose });
  }, [save, draft, feed, onModalClose]);

  const handleDelete = useCallback(() => {
    if (feed) {
      remove.mutate(feed.id, { onSuccess: onModalClose });
    }
  }, [remove, feed, onModalClose]);

  return (
    <ModalContent onModalClose={onModalClose}>
      <ModalHeader>
        {feed
          ? translate('EditTorrentFeed', { name: feed.name })
          : translate('AddTorrentFeed')}
      </ModalHeader>

      <ModalBody>
        {save.error ? (
          <Alert kind={kinds.DANGER}>{apiErrorText(save.error)}</Alert>
        ) : null}

        <FormRow>
          <FormLabel>{translate('Name')}</FormLabel>
          <FormInput
            type={inputTypes.TEXT}
            name="name"
            value={draft.name}
            placeholder="Nyaa"
            onChange={handleChange}
          />
        </FormRow>

        <FormRow>
          <FormLabel>{translate('TorrentFeedUrl')}</FormLabel>
          <FormInputHelpText text={translate('TorrentFeedUrlHelpText')} />
          <FormInput
            type={inputTypes.PASSWORD}
            name="url"
            value={draft.url}
            placeholder="https://nyaa.si/?page=rss&q=SubsPlease+1080p"
            onChange={handleChange}
          />
        </FormRow>

        <FormRow>
          <FormLabel>{translate('Enable')}</FormLabel>
          <FormInput
            type={inputTypes.CHECK}
            name="enable"
            value={draft.enable}
            onChange={handleCheck}
          />
        </FormRow>

        <FormRow>
          <FormLabel>{translate('Priority')}</FormLabel>
          <FormInputHelpText text={translate('TorrentFeedPriorityHelpText')} />
          <FormInput
            type={inputTypes.NUMBER}
            name="priority"
            value={draft.priority}
            min={1}
            max={50}
            onChange={handleChange}
          />
        </FormRow>

        <FormRow>
          <FormLabel>{translate('SeedRatio')}</FormLabel>
          <FormInputHelpText text={translate('TorrentFeedSeedRatioHelpText')} />
          <FormInput
            type={inputTypes.TEXT}
            name="seedRatio"
            value={draft.seedRatio}
            placeholder="1.0"
            onChange={handleChange}
          />
        </FormRow>

        <FormRow>
          <FormLabel>{translate('SeedTime')}</FormLabel>
          <FormInputHelpText text={translate('TorrentFeedSeedTimeHelpText')} />
          <FormInput
            type={inputTypes.NUMBER}
            name="seedTime"
            value={draft.seedTime}
            min={0}
            unit="minutes"
            onChange={handleChange}
          />
        </FormRow>

        <div className={styles.testRow}>
          <SpinnerButton
            isSpinning={test.isPending}
            isDisabled={!draft.url.trim()}
            onPress={handleTest}
          >
            {translate('Test')}
          </SpinnerButton>

          {test.result ? (
            <span className={styles.testOk}>
              {translate('TorrentFeedTestOk', { count: test.result.count })}
            </span>
          ) : null}

          {test.error ? (
            <span className={styles.testFailed}>
              {apiErrorText(test.error)}
            </span>
          ) : null}
        </div>

        {test.result ? (
          <ul className={styles.feedTitles}>
            {test.result.titles.map((title) => (
              <li key={title}>{title}</li>
            ))}
          </ul>
        ) : null}
      </ModalBody>

      <ModalFooter>
        {feed ? (
          <SpinnerButton
            className={styles.deleteButton}
            kind={kinds.DANGER}
            isSpinning={remove.isPending}
            onPress={handleDelete}
          >
            {translate('Delete')}
          </SpinnerButton>
        ) : null}

        <Button onPress={onModalClose}>{translate('Cancel')}</Button>

        <SpinnerButton
          kind={kinds.PRIMARY}
          isSpinning={save.isPending}
          isDisabled={!draft.name.trim() || !draft.url.trim()}
          onPress={handleSave}
        >
          {translate('Save')}
        </SpinnerButton>
      </ModalFooter>
    </ModalContent>
  );
}

function seedingText(feed: TorrentFeed) {
  const parts: string[] = [];

  if (feed.seedRatio != null) {
    parts.push(translate('TorrentFeedRatio', { ratio: feed.seedRatio }));
  }

  if (feed.seedTime != null) {
    parts.push(translate('TorrentFeedMinutes', { minutes: feed.seedTime }));
  }

  return parts.length ? parts.join(', ') : translate('TorrentFeedClientLimits');
}

function lastReadText(feed: TorrentFeed) {
  if (feed.lastError) {
    return feed.lastError;
  }

  if (feed.lastCount == null) {
    return translate('TorrentFeedNotReadYet');
  }

  return translate('TorrentFeedLastCount', { count: feed.lastCount });
}

function FeedRow({
  feed,
  onEdit,
}: {
  feed: TorrentFeed;
  onEdit: (feed: TorrentFeed) => void;
}) {
  const handleEdit = useCallback(() => onEdit(feed), [feed, onEdit]);

  return (
    <tr className={styles.row}>
      <td className={styles.name}>
        {feed.name}
        {feed.enable ? null : (
          <Label kind={kinds.DISABLED}>{translate('Disabled')}</Label>
        )}
        {feed.lastError ? (
          <Label kind={kinds.DANGER} title={feed.lastError}>
            {translate('TorrentFeedFailed')}
          </Label>
        ) : null}
      </td>
      <td className={styles.hint}>{feed.urlHint}</td>
      <td>{feed.priority}</td>
      <td>{seedingText(feed)}</td>
      <td>{lastReadText(feed)}</td>
      <td>
        <Button onPress={handleEdit}>{translate('Edit')}</Button>
      </td>
    </tr>
  );
}

function TorrentFeeds() {
  const { data = [] } = useApiQuery<TorrentFeed[]>({ path: FEEDS });
  const [editing, setEditing] = useState<TorrentFeed | 'new' | null>(null);

  const handleAdd = useCallback(() => setEditing('new'), []);
  const handleClose = useCallback(() => setEditing(null), []);

  return (
    <FieldSet legend={translate('TorrentFeeds')}>
      <Alert kind={kinds.INFO}>{translate('TorrentFeedsInfo')}</Alert>

      {data.length ? (
        <table className={styles.table}>
          <thead>
            <tr>
              <th>{translate('Name')}</th>
              <th>{translate('TorrentFeedUrl')}</th>
              <th>{translate('Priority')}</th>
              <th>{translate('TorrentFeedSeeding')}</th>
              <th>{translate('TorrentFeedLastRead')}</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {data.map((feed) => (
              <FeedRow key={feed.id} feed={feed} onEdit={setEditing} />
            ))}
          </tbody>
        </table>
      ) : (
        <div className={styles.empty}>{translate('TorrentFeedsNone')}</div>
      )}

      <div className={styles.testRow}>
        <Button kind={kinds.PRIMARY} onPress={handleAdd}>
          {translate('AddTorrentFeed')}
        </Button>
      </div>

      <Modal isOpen={editing !== null} onModalClose={handleClose}>
        {editing === null ? null : (
          <FeedModalContent
            feed={editing === 'new' ? undefined : editing}
            onModalClose={handleClose}
          />
        )}
      </Modal>
    </FieldSet>
  );
}

export default TorrentFeeds;
