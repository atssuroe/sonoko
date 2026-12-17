// Sonoko: map a download Sonoko did not grab (in its category, added by hand) to a franchise's episodes. Mapped, it
// is followed like any grab: handed to Shoko and verified.
import React, { useCallback, useEffect, useMemo, useState } from 'react';
import Alert from 'Components/Alert';
import CheckInput from 'Components/Form/CheckInput';
import SelectInput from 'Components/Form/SelectInput';
import Button from 'Components/Link/Button';
import SpinnerButton from 'Components/Link/SpinnerButton';
import Modal from 'Components/Modal/Modal';
import ModalBody from 'Components/Modal/ModalBody';
import ModalContent from 'Components/Modal/ModalContent';
import ModalFooter from 'Components/Modal/ModalFooter';
import ModalHeader from 'Components/Modal/ModalHeader';
import Episode from 'Episode/Episode';
import useApiMutation from 'Helpers/Hooks/useApiMutation';
import useApiQuery from 'Helpers/Hooks/useApiQuery';
import { kinds } from 'Helpers/Props';
import { anidbNumber } from 'Series/Franchise/FranchiseEpisodeRow';
import { useSeriesIndex } from 'Series/useSeries';
import { CheckInputChanged, InputChanged } from 'typings/inputs';
import translate from 'Utilities/String/translate';
import { forceRefreshQueue } from '../queueRefresh';
import styles from './SonokoQueueModal.module.css';

interface Suggestion {
  title: string;
  seriesId?: number;
  episodeIds: number[];
  confidence?: number;
}

interface MapUnknownModalProps {
  isOpen: boolean;
  downloadClientId: number;
  downloadId: string;
  title: string;
  onModalClose: () => void;
}

function MapUnknownContent({
  downloadClientId,
  downloadId,
  title,
  onModalClose,
}: Omit<MapUnknownModalProps, 'isOpen'>) {
  const { data: allSeries } = useSeriesIndex();
  const { data: suggestion } = useApiQuery<Suggestion>({
    path: '/queue/unknown/suggest',
    queryParams: { downloadClientId, downloadId },
  });
  const [seriesId, setSeriesId] = useState<number>(0);
  const [chosen, setChosen] = useState<Set<number>>(new Set());

  useEffect(() => {
    if (suggestion?.seriesId) {
      setSeriesId(suggestion.seriesId);
      setChosen(new Set(suggestion.episodeIds));
    }
  }, [suggestion]);

  // Fetched directly: useEpisodes would take over the page's own episode list (the queue's).
  const { data: episodes } = useApiQuery<Episode[]>({
    path: '/episode',
    queryParams: { seriesId },
    queryOptions: { enabled: seriesId > 0 },
  });

  const seriesOptions = useMemo(
    () => [
      { key: 0, value: translate('SelectSeries') },
      ...allSeries
        .map((series) => ({ key: series.id, value: series.title }))
        .sort((a, b) => a.value.localeCompare(b.value)),
    ],
    [allSeries]
  );

  const { mutate, isPending, error } = useApiMutation<
    { grabId: number },
    {
      downloadClientId: number;
      downloadId: string;
      seriesId: number;
      episodeIds: number[];
    }
  >({
    path: '/queue/unknown/map',
    method: 'POST',
    mutationOptions: {
      onSuccess: () => {
        forceRefreshQueue();
        onModalClose();
      },
    },
  });

  const handleSeriesChange = useCallback(({ value }: InputChanged<string>) => {
    setSeriesId(Number(value));
    setChosen(new Set());
  }, []);

  const handleCheck = useCallback(({ name, value }: CheckInputChanged) => {
    const id = Number(name);
    setChosen((current) => {
      const next = new Set(current);

      if (value) {
        next.add(id);
      } else {
        next.delete(id);
      }

      return next;
    });
  }, []);

  const handleSave = useCallback(() => {
    mutate({
      downloadClientId,
      downloadId,
      seriesId,
      episodeIds: Array.from(chosen),
    });
  }, [mutate, downloadClientId, downloadId, seriesId, chosen]);

  return (
    <ModalContent onModalClose={onModalClose}>
      <ModalHeader>{translate('MapToEpisodesFor', { title })}</ModalHeader>

      <ModalBody>
        {suggestion?.seriesId ? (
          <Alert kind={kinds.INFO}>
            {translate('MapSuggestion', {
              confidence: Math.round((suggestion.confidence ?? 0) * 100),
            })}
          </Alert>
        ) : null}

        {error ? (
          <Alert kind={kinds.DANGER}>
            {error.statusBody?.message ?? translate('MapUnknownError')}
          </Alert>
        ) : null}

        <SelectInput
          name="seriesId"
          value={seriesId}
          values={seriesOptions}
          onChange={handleSeriesChange}
        />

        <div className={styles.episodes}>
          {seriesId
            ? (episodes ?? []).map((episode) => (
                <label key={episode.id} className={styles.row}>
                  <CheckInput
                    containerClassName={styles.check}
                    name={String(episode.id)}
                    value={chosen.has(episode.id)}
                    onChange={handleCheck}
                  />
                  <span className={styles.name}>
                    {translate('SeasonNumberToken', {
                      seasonNumber: episode.seasonNumber,
                    })}{' '}
                    · {anidbNumber(episode)}{' '}
                    {episode.title ? `· ${episode.title}` : ''}
                  </span>
                </label>
              ))
            : null}
        </div>
      </ModalBody>

      <ModalFooter>
        <Button onPress={onModalClose}>{translate('Cancel')}</Button>
        <SpinnerButton
          kind={kinds.PRIMARY}
          isSpinning={isPending}
          isDisabled={!seriesId || chosen.size === 0}
          onPress={handleSave}
        >
          {translate('MapToEpisodes')}
        </SpinnerButton>
      </ModalFooter>
    </ModalContent>
  );
}

function MapUnknownModal({ isOpen, ...props }: MapUnknownModalProps) {
  return (
    <Modal isOpen={isOpen} onModalClose={props.onModalClose}>
      {isOpen ? <MapUnknownContent {...props} /> : null}
    </Modal>
  );
}

export default MapUnknownModal;
