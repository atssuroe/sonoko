// Sonoko: add an anime's franchise. Shows the layout the franchise engine would build before adding it.
import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { useAppDimension } from 'App/appStore';
import Alert from 'Components/Alert';
import Form from 'Components/Form/Form';
import FormInput from 'Components/Form/FormInput';
import FormInputHelpText from 'Components/Form/FormInputHelpText';
import FormLabel from 'Components/Form/FormLabel';
import FormRow from 'Components/Form/FormRow';
import Label from 'Components/Label';
import Button from 'Components/Link/Button';
import Link from 'Components/Link/Link';
import SpinnerErrorButton from 'Components/Link/SpinnerErrorButton';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import ModalBody from 'Components/Modal/ModalBody';
import ModalContent from 'Components/Modal/ModalContent';
import ModalFooter from 'Components/Modal/ModalFooter';
import ModalHeader from 'Components/Modal/ModalHeader';
import { inputTypes, kinds } from 'Helpers/Props';
import {
  formatAirRange,
  kindName,
  monitorNewEntriesOptions,
  relationName,
} from 'Series/Franchise/franchise';
import { MonitorNewEntries } from 'Series/Series';
import SeriesPoster from 'Series/SeriesPoster';
import { useUiSettingsValues } from 'Settings/UI/useUiSettings';
import { InputChanged } from 'typings/inputs';
import { ApiError } from 'Utilities/Fetch/fetchJson';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import getSeriesPath from 'Utilities/Series/getSeriesPath';
import translate from 'Utilities/String/translate';
import {
  FranchisePreview,
  LookupResult,
  useAddSeries,
  useFranchisePreview,
} from './useAddSeries';
import styles from './AddNewSeriesModalContent.module.css';

function LayoutPreview({ preview }: { preview: FranchisePreview }) {
  const uiSettings = useUiSettingsValues();
  const dateFormat = uiSettings?.shortDateFormat ?? 'MMM D YYYY';
  const entries = preview.seasons.filter((entry) => !entry.hidden);

  return (
    <div className={styles.layout}>
      <div className={styles.layoutHeading}>
        {translate('FranchiseLayoutPreview', { title: preview.title })}
      </div>

      <ol className={styles.layoutList}>
        {entries.map((entry) => {
          const kindLabel = kindName(entry.kind);
          const relationLabel = relationName(entry.relationBadge);
          const airRange = formatAirRange(entry.airRange, dateFormat);

          return (
            <li
              key={entry.aid}
              className={
                entry.aid === preview.aid
                  ? styles.layoutEntrySelected
                  : styles.layoutEntry
              }
            >
              <span className={styles.layoutPosition}>
                {entry.mainLineSeason
                  ? translate('SeasonNumberToken', {
                      seasonNumber: entry.mainLineSeason,
                    })
                  : '·'}
              </span>
              <span className={styles.layoutTitle}>
                {entry.title || `a${entry.aid}`}
              </span>
              {kindLabel ? <Label kind={kinds.INFO}>{kindLabel}</Label> : null}
              {relationLabel ? <Label>{relationLabel}</Label> : null}
              {airRange ? (
                <span className={styles.layoutAirRange}>{airRange}</span>
              ) : null}
            </li>
          );
        })}
      </ol>

      {preview.missing.length ? (
        <div className={styles.layoutNote}>
          {translate('FranchisePreviewMissing', {
            count: preview.missing.length,
          })}
        </div>
      ) : null}

      {preview.needsReview ? (
        <div className={styles.layoutNote}>
          {translate('FranchisePreviewNeedsReview')}
        </div>
      ) : null}
    </div>
  );
}

export interface AddNewSeriesModalContentProps {
  anime: LookupResult;
  onModalClose: () => void;
}

function AddNewSeriesModalContent({
  anime,
  onModalClose,
}: AddNewSeriesModalContentProps) {
  const { aid, title, year, overview, images, cached } = anime;
  const isSmallScreen = useAppDimension('isSmallScreen');
  const navigate = useNavigate();

  const [monitored, setMonitored] = useState(true);
  const [monitorNewEntries, setMonitorNewEntries] =
    useState<MonitorNewEntries>('all');
  const [tags, setTags] = useState<number[]>([]);

  const {
    data: preview,
    isFetching: isPreviewFetching,
    error: previewError,
  } = useFranchisePreview(aid, cached);
  const { isAdding, addError, addSeries, added } = useAddSeries();

  const existingId = useMemo(() => {
    if (preview?.seriesId) {
      return preview.seriesId;
    }

    if (addError instanceof ApiError && addError.statusCode === 409) {
      const body = addError.statusBody as { seriesId?: number } | undefined;

      return body?.seriesId;
    }

    return undefined;
  }, [preview, addError]);

  const handleInputChange = useCallback(
    ({ name, value }: InputChanged<unknown>) => {
      if (name === 'monitored') {
        setMonitored(value as boolean);
      } else if (name === 'monitorNewEntries') {
        setMonitorNewEntries(value as MonitorNewEntries);
      } else if (name === 'tags') {
        setTags(value as number[]);
      }
    },
    []
  );

  const handleAddPress = useCallback(() => {
    addSeries({ aid, monitored, monitorNewEntries, tags });
  }, [aid, monitored, monitorNewEntries, tags, addSeries]);

  useEffect(() => {
    if (added && 'id' in added) {
      onModalClose();
      navigate(getSeriesPath(added));
    }
  }, [added, navigate, onModalClose]);

  const queuedMessage = added && !('id' in added) ? added.message : null;

  return (
    <ModalContent onModalClose={onModalClose}>
      <ModalHeader>
        {title}

        {!title.includes(String(year)) && year ? (
          <span className={styles.year}>({year})</span>
        ) : null}
      </ModalHeader>

      <ModalBody>
        <div className={styles.container}>
          {isSmallScreen ? null : (
            <SeriesPoster
              className={styles.poster}
              images={images}
              size={250}
              lazy={false}
              title={title}
            />
          )}

          <div className={styles.info}>
            {overview ? <p className={styles.intro}>{overview}</p> : null}

            {cached ? null : (
              <Alert kind={kinds.INFO}>
                {translate('AddNotCachedHelpText')}
              </Alert>
            )}

            {isPreviewFetching ? <LoadingIndicator /> : null}

            {!isPreviewFetching && previewError ? (
              <Alert kind={kinds.WARNING}>
                {getErrorMessage(
                  previewError as ApiError,
                  translate('FranchisePreviewUnavailable')
                )}
              </Alert>
            ) : null}

            {preview ? <LayoutPreview preview={preview} /> : null}

            {existingId ? (
              <Alert kind={kinds.INFO}>
                {translate('AnimeAlreadyInFranchise')}{' '}
                <Link
                  to={getSeriesPath({
                    id: existingId,
                    titleSlug: String(existingId),
                  })}
                  onPress={onModalClose}
                >
                  {translate('OpenFranchise')}
                </Link>
              </Alert>
            ) : null}

            {queuedMessage ? (
              <Alert kind={kinds.SUCCESS}>{queuedMessage}</Alert>
            ) : null}

            <Form>
              <FormRow>
                <FormLabel>{translate('Monitored')}</FormLabel>
                <FormInputHelpText
                  text={translate('MonitoredFranchiseHelpText')}
                />
                <FormInput
                  type={inputTypes.CHECK}
                  name="monitored"
                  value={monitored}
                  onChange={handleInputChange}
                />
              </FormRow>

              <FormRow>
                <FormLabel>{translate('MonitorNewEntries')}</FormLabel>
                <FormInputHelpText
                  text={translate('MonitorNewEntriesHelpText')}
                />
                <FormInput
                  type={inputTypes.SELECT}
                  name="monitorNewEntries"
                  value={monitorNewEntries}
                  values={monitorNewEntriesOptions()}
                  onChange={handleInputChange}
                />
              </FormRow>

              <FormRow>
                <FormLabel>{translate('Tags')}</FormLabel>
                <FormInput
                  type={inputTypes.TAG}
                  name="tags"
                  value={tags}
                  onChange={handleInputChange}
                />
              </FormRow>
            </Form>
          </div>
        </div>
      </ModalBody>

      <ModalFooter>
        <Button onPress={onModalClose}>
          {queuedMessage ? translate('Close') : translate('Cancel')}
        </Button>

        {queuedMessage || existingId ? null : (
          <SpinnerErrorButton
            className={styles.addButton}
            kind={kinds.PRIMARY}
            isSpinning={isAdding}
            error={addError}
            onPress={handleAddPress}
          >
            {translate('AddSeriesWithTitle', { title })}
          </SpinnerErrorButton>
        )}
      </ModalFooter>
    </ModalContent>
  );
}

export default AddNewSeriesModalContent;
