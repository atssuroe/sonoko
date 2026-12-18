import React, { useMemo, useRef, useState } from 'react';
import Button from 'Components/Link/Button';
import ModalBody from 'Components/Modal/ModalBody';
import ModalContent from 'Components/Modal/ModalContent';
import ModalFooter from 'Components/Modal/ModalFooter';
import ModalHeader from 'Components/Modal/ModalHeader';
import { scrollDirections } from 'Helpers/Props';
import InteractiveSearch from 'InteractiveSearch/InteractiveSearch';
import InteractiveSearchFilters from 'InteractiveSearch/InteractiveSearchFilters';
import { useClearReleasesOnUnmount } from 'InteractiveSearch/useReleases';
import formatSeason from 'Season/formatSeason';
import translate from 'Utilities/String/translate';
import styles from './SeasonInteractiveSearchModalContent.module.css';

export interface SeasonInteractiveSearchModalContentProps {
  episodeCount: number;
  seriesId: number;
  seasonNumber: number;
  // Sonoko: the entry's title, shown in place of the season number.
  seasonTitle?: string;
  onModalClose(): void;
}

function SeasonInteractiveSearchModalContent({
  episodeCount,
  seriesId,
  seasonNumber,
  seasonTitle,
  onModalClose,
}: SeasonInteractiveSearchModalContentProps) {
  useClearReleasesOnUnmount({ seriesId, seasonNumber });
  const modalBodyRef = useRef<HTMLDivElement>(null);
  const [filter, setFilter] = useState('');

  const searchPayload = useMemo(
    () => ({ seriesId, seasonNumber }),
    [seriesId, seasonNumber]
  );

  return (
    <ModalContent onModalClose={onModalClose}>
      <ModalHeader>
        {seasonNumber === null
          ? translate('InteractiveSearchModalHeader')
          : translate('InteractiveSearchModalHeaderSeason', {
              season: seasonTitle ?? (formatSeason(seasonNumber) as string),
            })}
      </ModalHeader>

      <ModalBody ref={modalBodyRef} scrollDirection={scrollDirections.BOTH}>
        <div className={styles.filterRow}>
          <InteractiveSearchFilters
            searchPayload={searchPayload}
            filter={filter}
            onFilterChange={setFilter}
          />
        </div>

        <InteractiveSearch
          searchPayload={searchPayload}
          scrollerRef={modalBodyRef}
          filter={filter}
        />
      </ModalBody>

      <ModalFooter className={styles.modalFooter}>
        <div>
          {translate('EpisodesInEntry', {
            episodeCount,
          })}
        </div>

        <Button onPress={onModalClose}>{translate('Close')}</Button>
      </ModalFooter>
    </ModalContent>
  );
}

export default SeasonInteractiveSearchModalContent;
