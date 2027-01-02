// Sonoko: picks the episode a file really holds, when its name does not settle it.
import classNames from 'classnames';
import React, { useCallback, useMemo, useState } from 'react';
import Alert from 'Components/Alert';
import SelectInput from 'Components/Form/SelectInput';
import TextInput from 'Components/Form/TextInput';
import Button from 'Components/Link/Button';
import Link from 'Components/Link/Link';
import SpinnerButton from 'Components/Link/SpinnerButton';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import Modal from 'Components/Modal/Modal';
import ModalBody from 'Components/Modal/ModalBody';
import ModalContent from 'Components/Modal/ModalContent';
import ModalFooter from 'Components/Modal/ModalFooter';
import ModalHeader from 'Components/Modal/ModalHeader';
import Episode from 'Episode/Episode';
import useEpisodes from 'Episode/useEpisodes';
import { kinds } from 'Helpers/Props';
import useSeries from 'Series/useSeries';
import { InputChanged } from 'typings/inputs';
import translate from 'Utilities/String/translate';
import styles from './ChooseEpisodeModal.module.css';

interface ChooseEpisodeProps {
  fileName: string;
  seriesId?: number;
  /** Selected at first. */
  eid?: number;
  confirmLabel: string;
  isSaving: boolean;
  error?: string;
  onChoose: (eid: number) => void;
  onModalClose: () => void;
}

interface EpisodeOptionProps {
  episode: Episode;
  isSelected: boolean;
  onSelect: (eid: number) => void;
}

function EpisodeOption({ episode, isSelected, onSelect }: EpisodeOptionProps) {
  const handlePress = useCallback(
    () => onSelect(episode.id),
    [episode.id, onSelect]
  );

  return (
    <li>
      <Link
        className={classNames(styles.episode, isSelected && styles.selected)}
        aria-pressed={isSelected}
        onPress={handlePress}
      >
        <span className={styles.number}>{episode.episodeNumber}</span>
        <span className={styles.title}>{episode.title}</span>
        <span className={styles.season}>{episode.seasonTitle}</span>
      </Link>
    </li>
  );
}

function ChooseEpisodeContent({
  fileName,
  seriesId: initialSeriesId,
  eid,
  confirmLabel,
  isSaving,
  error,
  onChoose,
  onModalClose,
}: ChooseEpisodeProps) {
  const [seriesId, setSeriesId] = useState(initialSeriesId);
  const [selected, setSelected] = useState(eid);
  const [filter, setFilter] = useState('');
  const { data: series } = useSeries();
  const { data: episodes, isFetching } = useEpisodes({
    seriesId,
    seasonNumber: undefined,
    isSelection: true,
  });

  const seriesOptions = useMemo(
    () => [
      { key: 0, value: translate('ChooseSeries'), disabled: true },
      ...[...series]
        .sort((a, b) => a.sortTitle.localeCompare(b.sortTitle))
        .map(({ id, title }) => ({ key: id, value: title })),
    ],
    [series]
  );

  const shown = useMemo(() => {
    const words = filter.toLowerCase().split(/\s+/).filter(Boolean);

    return episodes.filter((episode) => {
      const text =
        `${episode.episodeNumber} ${episode.title} ${episode.seasonTitle}`.toLowerCase();

      return words.every((word) => text.includes(word));
    });
  }, [episodes, filter]);

  const handleSeriesChange = useCallback(({ value }: InputChanged<string>) => {
    setSeriesId(Number(value));
    setSelected(undefined);
  }, []);

  const handleFilterChange = useCallback(
    ({ value }: InputChanged<string>) => setFilter(value),
    []
  );

  const handleConfirm = useCallback(() => {
    if (selected) {
      onChoose(selected);
    }
  }, [onChoose, selected]);

  return (
    <ModalContent onModalClose={onModalClose}>
      <ModalHeader>{translate('ChooseEpisode')}</ModalHeader>

      <ModalBody>
        <div className={styles.fileName}>{fileName}</div>

        <div className={styles.fields}>
          <SelectInput
            name="series"
            value={seriesId ?? 0}
            values={seriesOptions}
            onChange={handleSeriesChange}
          />
          <TextInput
            name="filter"
            value={filter}
            placeholder={translate('FilterEpisodes')}
            onChange={handleFilterChange}
          />
        </div>

        {error ? <Alert kind={kinds.DANGER}>{error}</Alert> : null}

        {seriesId && isFetching && !episodes.length ? (
          <LoadingIndicator />
        ) : null}

        <ul className={styles.episodes}>
          {shown.map((episode) => (
            <EpisodeOption
              key={episode.id}
              episode={episode}
              isSelected={episode.id === selected}
              onSelect={setSelected}
            />
          ))}
        </ul>
      </ModalBody>

      <ModalFooter>
        <Button onPress={onModalClose}>{translate('Cancel')}</Button>
        <SpinnerButton
          kind={kinds.PRIMARY}
          isSpinning={isSaving}
          isDisabled={!selected}
          onPress={handleConfirm}
        >
          {confirmLabel}
        </SpinnerButton>
      </ModalFooter>
    </ModalContent>
  );
}

function ChooseEpisodeModal({
  isOpen,
  ...props
}: ChooseEpisodeProps & { isOpen: boolean }) {
  return (
    <Modal isOpen={isOpen} onModalClose={props.onModalClose}>
      {isOpen ? <ChooseEpisodeContent {...props} /> : null}
    </Modal>
  );
}

export default ChooseEpisodeModal;
