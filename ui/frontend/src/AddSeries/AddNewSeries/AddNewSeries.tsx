import React, { useCallback, useEffect, useRef, useState } from 'react';
import TextInput from 'Components/Form/TextInput';
import Icon from 'Components/Icon';
import IconButton from 'Components/Link/IconButton';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import PageContent from 'Components/Page/PageContent';
import PageContentBody from 'Components/Page/PageContentBody';
import PageHeading from 'Components/Page/PageHeading';
import useDebounce from 'Helpers/Hooks/useDebounce';
import useQueryParams from 'Helpers/Hooks/useQueryParams';
import { icons } from 'Helpers/Props';
import { useHasSeries } from 'Series/useSeries';
import { useIndexerSettings } from 'Settings/Indexers/Options/useIndexerSettings';
import { InputChanged } from 'typings/inputs';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import translate from 'Utilities/String/translate';
import AddNewSeriesSearchResult from './AddNewSeriesSearchResult';
import SeasonAnime, { AudioSwitch, SeasonSelect } from './Season/SeasonAnime';
import { SeasonAudio, SeasonChoice, seasonOf } from './Season/useSeasonAnime';
import { useLookupSeries } from './useAddSeries';
import styles from './AddNewSeries.module.css';

// Sonoko: the Subbed / Dubbed choice is kept in the browser; until one is made, it follows the library's audio rule.
const AUDIO_KEY = 'sonoko.addNew.audio';

function storedAudio(): SeasonAudio | null {
  const stored = window.localStorage.getItem(AUDIO_KEY);

  return stored === 'sub' || stored === 'dub' ? stored : null;
}

function AddNewSeries() {
  const { term: initialTerm = '' } = useQueryParams<{ term: string }>();
  const hasSeries = useHasSeries();
  const [term, setTerm] = useState(initialTerm);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const [isFetching, setIsFetching] = useState(false);
  const query = useDebounce(term, term ? 300 : 0);
  const { data: indexerSettings } = useIndexerSettings();
  const [chosenAudio, setChosenAudio] = useState<SeasonAudio | null>(
    storedAudio
  );
  const [season, setSeason] = useState<SeasonChoice>(() =>
    seasonOf(new Date())
  );
  const audio: SeasonAudio =
    chosenAudio ??
    (indexerSettings.audioLanguage === 'english' ? 'dub' : 'sub');

  const handleAudioChange = useCallback((value: SeasonAudio) => {
    window.localStorage.setItem(AUDIO_KEY, value);
    setChosenAudio(value);
  }, []);

  const handleSearchInputChange = useCallback(
    ({ value }: InputChanged<string>) => {
      setTerm(value);
      setIsFetching(!!value.trim());
    },
    []
  );

  const handleClearSeriesLookupPress = useCallback(() => {
    setTerm('');
    setIsFetching(false);
    searchInputRef.current?.focus();
  }, []);

  const { isFetching: isFetchingApi, error, data } = useLookupSeries(query);

  useEffect(() => {
    setIsFetching(isFetchingApi);
  }, [isFetchingApi]);

  useEffect(() => {
    setTerm(initialTerm);
  }, [initialTerm]);

  return (
    <PageContent title={translate('AddNewSeries')}>
      <PageContentBody>
        <PageHeading
          scope={translate('Media')}
          title={translate('AddNewSeries')}
        />

        <div className={styles.seasonBar}>
          <AudioSwitch audio={audio} onChange={handleAudioChange} />
          <SeasonSelect choice={season} onChange={setSeason} />
        </div>

        <div className={styles.searchSticky}>
          <div className={styles.searchWrap}>
            <Icon className={styles.searchIcon} name={icons.SEARCH} size={18} />

            <TextInput
              ref={searchInputRef}
              className={styles.searchInput}
              name="seriesLookup"
              value={term}
              placeholder={translate('AddNewSeriesPlaceholder')}
              autoFocus={true}
              onChange={handleSearchInputChange}
            />

            {term ? (
              <IconButton
                className={styles.clearLookupButton}
                name={icons.REMOVE}
                title={translate('ClearSeriesSearch')}
                aria-label={translate('ClearSeriesSearch')}
                onPress={handleClearSeriesLookupPress}
              />
            ) : null}
          </div>
        </div>

        {isFetching ? <LoadingIndicator /> : null}

        {!isFetching && !!error ? (
          <div className={styles.emptyState}>
            <div className={styles.emptyTitle}>
              {translate('AddNewSeriesError')}
            </div>
            <p className={styles.error}>{getErrorMessage(error)}</p>
          </div>
        ) : null}

        {!isFetching && !error && !!data.length ? (
          <div className={styles.searchResults}>
            <div className={styles.resultsLabel}>
              {data.length === 1
                ? translate('CountResult', { count: data.length })
                : translate('CountResults', { count: data.length })}
            </div>

            {data.map((item) => (
              <AddNewSeriesSearchResult key={item.aid} anime={item} />
            ))}
          </div>
        ) : null}

        {!isFetching && !error && !data.length && term ? (
          <div className={styles.emptyState}>
            <div className={styles.emptyTitle}>
              {translate('CouldNotFindResults', { term })}
            </div>
            <div className={styles.emptyBody}>
              {translate('SearchByAniDbId')}
            </div>
          </div>
        ) : null}

        {term ? null : (
          <>
            {hasSeries ? null : (
              <div className={styles.emptyNoLibrary}>
                {translate('NoSeriesHaveBeenAdded')}
              </div>
            )}

            <SeasonAnime choice={season} audio={audio} />
          </>
        )}
      </PageContentBody>
    </PageContent>
  );
}

export default AddNewSeries;
