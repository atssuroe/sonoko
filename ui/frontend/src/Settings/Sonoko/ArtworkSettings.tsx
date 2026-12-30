// Sonoko: Settings > General > Artwork: the sites the Artwork page can take pictures from, and their keys.
import { useMutation } from '@tanstack/react-query';
import React, { useCallback } from 'react';
import Alert from 'Components/Alert';
import FieldSet from 'Components/FieldSet';
import FormInput from 'Components/Form/FormInput';
import FormInputHelpText from 'Components/Form/FormInputHelpText';
import FormLabel from 'Components/Form/FormLabel';
import FormRow from 'Components/Form/FormRow';
import Link from 'Components/Link/Link';
import SpinnerButton from 'Components/Link/SpinnerButton';
import { inputTypes, kinds } from 'Helpers/Props';
import { useManageSettings } from 'Settings/useSettings';
import { InputChanged } from 'typings/inputs';
import fetchJson, { ApiError } from 'Utilities/Fetch/fetchJson';
import getQueryPath from 'Utilities/Fetch/getQueryPath';
import getErrorMessage from 'Utilities/Object/getErrorMessage';
import translate from 'Utilities/String/translate';
import styles from './GeneralSettings.module.css';

interface ArtworkSettingsModel {
  tmdbToken: string;
  fanartKey: string;
  fanartPersonalKey: string;
  tvdbKey: string;
  tvdbPin: string;
  mediux: boolean;
  fillEpisodes: boolean;
  fillPosters: boolean;
  fillBackdrops: boolean;
  fillLogos: boolean;
  fillThumbs: boolean;
  fillBanners: boolean;
  fillLanguage: string;
}

interface SiteTest {
  name: string;
  error: string | null;
}

const KEYS = [
  {
    name: 'tmdbToken',
    label: 'ArtworkTmdbToken',
    help: 'ArtworkTmdbTokenHelpText',
    link: 'https://www.themoviedb.org/settings/api',
  },
  {
    name: 'fanartPersonalKey',
    label: 'ArtworkFanartPersonalKey',
    help: 'ArtworkFanartPersonalKeyHelpText',
    link: 'https://fanart.tv/get-an-api-key/',
  },
  {
    name: 'fanartKey',
    label: 'ArtworkFanartKey',
    help: 'ArtworkFanartKeyHelpText',
    link: 'https://fanart.tv/get-an-api-key/',
  },
  {
    name: 'tvdbKey',
    label: 'ArtworkTvdbKey',
    help: 'ArtworkTvdbKeyHelpText',
    link: 'https://www.thetvdb.com/dashboard/account/apikey',
  },
  {
    name: 'tvdbPin',
    label: 'ArtworkTvdbPin',
    help: 'ArtworkTvdbPinHelpText',
    link: 'https://www.thetvdb.com/subscribe',
  },
] as const;

const FILLS = [
  { name: 'fillPosters', label: 'ArtworkFillPosters' },
  { name: 'fillBackdrops', label: 'ArtworkFillBackdrops' },
  { name: 'fillLogos', label: 'ArtworkFillLogos' },
  { name: 'fillThumbs', label: 'ArtworkFillThumbs' },
  { name: 'fillBanners', label: 'ArtworkFillBanners' },
] as const;

const LANGUAGES = [
  {
    key: 'en',
    get value() {
      return translate('English');
    },
  },
  {
    key: 'ja',
    get value() {
      return translate('Japanese');
    },
  },
];

function ArtworkSettings() {
  const { settings, updateSetting, saveSettings, isSaving, saveError } =
    useManageSettings<ArtworkSettingsModel>('/settings/artwork');

  const {
    mutate: test,
    data: tests,
    isPending: isTesting,
    error: testError,
  } = useMutation<SiteTest[], ApiError, void>({
    mutationFn: () =>
      fetchJson<SiteTest[], unknown>({
        path: getQueryPath('/artwork/sources/test'),
        method: 'POST',
        headers: {
          'X-Api-Key': window.Sonoko.apiKey,
          'X-Sonoko-Client': 'Sonoko',
        },
      }),
  });

  const handleInputChange = useCallback(
    ({ name, value }: InputChanged) => {
      updateSetting(name as keyof ArtworkSettingsModel, value as string);
    },
    [updateSetting]
  );

  const handleTestPress = useCallback(() => test(), [test]);

  const hasChanges =
    KEYS.some(({ name }) => !!settings[name]?.pending) ||
    !!settings.mediux?.pending ||
    FILLS.some(({ name }) => !!settings[name]?.pending) ||
    !!settings.fillLanguage?.pending ||
    !!settings.fillEpisodes?.pending;

  return (
    <FieldSet legend={translate('Artwork')}>
      <Alert kind={kinds.INFO}>{translate('ArtworkSettingsInfo')}</Alert>

      <FormRow>
        <FormLabel>MediUX</FormLabel>
        <FormInputHelpText text={translate('ArtworkMediuxHelpText')} />
        <FormInput
          type={inputTypes.CHECK}
          name="mediux"
          onChange={handleInputChange}
          {...settings.mediux}
        />
      </FormRow>

      {KEYS.map(({ name, label, help, link }) => (
        <FormRow key={name}>
          <FormLabel>{translate(label)}</FormLabel>
          <FormInputHelpText text={translate(help)} link={link} />
          <FormInput
            type={inputTypes.PASSWORD}
            name={name}
            onChange={handleInputChange}
            {...settings[name]}
          />
        </FormRow>
      ))}

      <FormRow>
        <FormLabel>{translate('ArtworkFillEpisodesDaily')}</FormLabel>
        <FormInputHelpText
          text={translate('ArtworkFillEpisodesDailyHelpText')}
        />
        <FormInput
          type={inputTypes.CHECK}
          name="fillEpisodes"
          onChange={handleInputChange}
          {...settings.fillEpisodes}
        />
      </FormRow>

      <Alert kind={kinds.INFO}>{translate('ArtworkFillDailyInfo')}</Alert>

      {FILLS.map(({ name, label }) => (
        <FormRow key={name}>
          <FormLabel>
            {translate('ArtworkFillDaily', { label: translate(label) })}
          </FormLabel>
          <FormInput
            type={inputTypes.CHECK}
            name={name}
            onChange={handleInputChange}
            {...settings[name]}
          />
        </FormRow>
      ))}

      <FormRow>
        <FormLabel>{translate('ArtworkFillLanguage')}</FormLabel>
        <FormInputHelpText text={translate('ArtworkFillLanguageHelpText')} />
        <FormInput
          type={inputTypes.SELECT}
          name="fillLanguage"
          values={LANGUAGES}
          onChange={handleInputChange}
          {...settings.fillLanguage}
        />
      </FormRow>

      {saveError || testError ? (
        <Alert className={styles.result} kind={kinds.DANGER}>
          {getErrorMessage((saveError ?? testError) as ApiError)}
        </Alert>
      ) : null}

      {tests?.map(({ name, error }) => (
        <Alert
          key={name}
          className={styles.result}
          kind={error ? kinds.DANGER : kinds.SUCCESS}
        >
          {error ?? translate('ArtworkSiteWorks', { name })}
        </Alert>
      ))}

      {tests && !tests.length ? (
        <Alert className={styles.result} kind={kinds.INFO}>
          {translate('ArtworkNoSites')}
        </Alert>
      ) : null}

      <div className={styles.buttons}>
        <SpinnerButton
          kind={kinds.PRIMARY}
          isSpinning={isSaving}
          isDisabled={!hasChanges}
          onPress={saveSettings}
        >
          {translate('Save')}
        </SpinnerButton>
        <SpinnerButton
          isSpinning={isTesting}
          isDisabled={hasChanges}
          onPress={handleTestPress}
        >
          {translate('Test')}
        </SpinnerButton>
      </div>

      <p className={styles.credit}>
        {translate('ArtworkTmdbCredit')}{' '}
        <Link to="https://www.themoviedb.org">themoviedb.org</Link>
      </p>

      <p className={styles.credit}>
        {translate('ArtworkTvdbCredit')}{' '}
        <Link to="https://www.thetvdb.com">thetvdb.com</Link>
      </p>
    </FieldSet>
  );
}

export default ArtworkSettings;
