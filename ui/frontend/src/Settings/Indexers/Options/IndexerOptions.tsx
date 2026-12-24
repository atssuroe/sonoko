import React, { useCallback, useEffect } from 'react';
import Alert from 'Components/Alert';
import FieldSet from 'Components/FieldSet';
import Form from 'Components/Form/Form';
import FormInput from 'Components/Form/FormInput';
import FormInputHelpText from 'Components/Form/FormInputHelpText';
import FormLabel from 'Components/Form/FormLabel';
import FormRow from 'Components/Form/FormRow';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import { inputTypes, kinds } from 'Helpers/Props';
import { audioLanguageOptions } from 'Series/Franchise/franchise';
import { useShowAdvancedSettings } from 'Settings/advancedSettingsStore';
import { InputChanged } from 'typings/inputs';
import {
  OnChildStateChange,
  SetChildSave,
} from 'typings/Settings/SettingsState';
import translate from 'Utilities/String/translate';
import { useManageIndexerSettings } from './useIndexerSettings';

interface IndexerOptionsProps {
  setChildSave: SetChildSave;
  onChildStateChange: OnChildStateChange;
}

function IndexerOptions({
  setChildSave,
  onChildStateChange,
}: IndexerOptionsProps) {
  const {
    isFetching,
    isFetched,
    isSaving,
    error,
    settings,
    hasSettings,
    hasPendingChanges,
    saveSettings,
    updateSetting,
  } = useManageIndexerSettings();

  const showAdvancedSettings = useShowAdvancedSettings();

  const handleInputChange = useCallback(
    ({ name, value }: InputChanged) => {
      // @ts-expect-error - InputChanged name/value are not typed as keyof IndexerSettingsModel
      updateSetting(name, value);
    },
    [updateSetting]
  );

  useEffect(() => {
    setChildSave(saveSettings);
  }, [saveSettings, setChildSave]);

  useEffect(() => {
    onChildStateChange({
      isSaving,
      hasPendingChanges,
    });
  }, [hasPendingChanges, isSaving, onChildStateChange]);

  return (
    <FieldSet
      legend={translate('Options')}
      caption={translate('IndexerOptionsCaption')}
    >
      {isFetching ? <LoadingIndicator /> : null}
      {!isFetching && error ? (
        <Alert kind={kinds.DANGER}>
          {translate('IndexerOptionsLoadError')}
        </Alert>
      ) : null}
      {hasSettings && isFetched && !error ? (
        <Form>
          <FormRow>
            <FormLabel>{translate('MinimumAge')}</FormLabel>
            <FormInputHelpText text={translate('MinimumAgeHelpText')} />
            <FormInput
              type={inputTypes.NUMBER}
              name="minimumAge"
              min={0}
              unit="minutes"
              onChange={handleInputChange}
              {...settings.minimumAge}
            />
          </FormRow>

          <FormRow>
            <FormLabel>{translate('Retention')}</FormLabel>
            <FormInputHelpText text={translate('RetentionHelpText')} />
            <FormInput
              type={inputTypes.NUMBER}
              name="retention"
              min={0}
              unit="days"
              onChange={handleInputChange}
              {...settings.retention}
            />
          </FormRow>

          <FormRow>
            <FormLabel>{translate('MaximumSize')}</FormLabel>
            <FormInputHelpText text={translate('MaximumSizeHelpText')} />
            <FormInput
              type={inputTypes.NUMBER}
              name="maximumSize"
              min={0}
              unit="MB"
              onChange={handleInputChange}
              {...settings.maximumSize}
            />
          </FormRow>

          <FormRow advancedSettings={showAdvancedSettings} isAdvanced={true}>
            <FormLabel>{translate('RssSyncInterval')}</FormLabel>
            <FormInputHelpText
              text={translate('RssSyncIntervalHelpText')}
              link="https://wiki.servarr.com/sonarr/faq#how-does-sonarr-find-episodes"
            />
            <FormInputHelpText
              text={translate('RssSyncIntervalHelpTextWarning')}
              isWarning={true}
            />
            <FormInput
              type={inputTypes.NUMBER}
              name="rssSyncInterval"
              min={0}
              max={120}
              unit="minutes"
              onChange={handleInputChange}
              {...settings.rssSyncInterval}
            />
          </FormRow>

          {/* Sonoko: automatic grabbing, off by default (bible, "Automatic grabbing"). */}
          <FormRow>
            <FormLabel>{translate('EnableRssSync')}</FormLabel>
            <FormInput
              type={inputTypes.CHECK}
              name="enableRss"
              helpText={translate('EnableRssSyncHelpText')}
              onChange={handleInputChange}
              {...settings.enableRss}
            />
          </FormRow>

          <FormRow>
            <FormLabel>{translate('ResearchOnDelete')}</FormLabel>
            <FormInput
              type={inputTypes.CHECK}
              name="researchOnDelete"
              helpText={translate('ResearchOnDeleteHelpText')}
              onChange={handleInputChange}
              {...settings.researchOnDelete}
            />
          </FormRow>

          {/* Sonoko: search and decision settings (bible, "Search actions" and "Decision specifications"). */}
          <FormRow>
            <FormLabel>{translate('MinimumSeeders')}</FormLabel>
            <FormInputHelpText
              text={translate('MinimumSeedersSonokoHelpText')}
            />
            <FormInput
              type={inputTypes.NUMBER}
              name="minimumSeeders"
              min={0}
              onChange={handleInputChange}
              {...settings.minimumSeeders}
            />
          </FormRow>

          <FormRow>
            <FormLabel>{translate('AutoGrabConfidence')}</FormLabel>
            <FormInputHelpText text={translate('AutoGrabConfidenceHelpText')} />
            <FormInput
              type={inputTypes.NUMBER}
              name="autoGrabConfidence"
              min={0}
              max={100}
              unit="%"
              onChange={handleInputChange}
              {...settings.autoGrabConfidence}
            />
          </FormRow>

          <FormRow>
            <FormLabel>{translate('BatchMinCoverage')}</FormLabel>
            <FormInputHelpText text={translate('BatchMinCoverageHelpText')} />
            <FormInput
              type={inputTypes.NUMBER}
              name="batchMinCoverage"
              min={0}
              max={100}
              unit="%"
              onChange={handleInputChange}
              {...settings.batchMinCoverage}
            />
          </FormRow>

          <FormRow>
            <FormLabel>{translate('MaxQueriesPerSearch')}</FormLabel>
            <FormInputHelpText
              text={translate('MaxQueriesPerSearchHelpText')}
            />
            <FormInput
              type={inputTypes.NUMBER}
              name="maxQueriesPerSearch"
              min={1}
              max={20}
              onChange={handleInputChange}
              {...settings.maxQueriesPerSearch}
            />
          </FormRow>

          {/* Sonoko: Search All Missing's pace. */}
          <FormRow>
            <FormLabel>{translate('CatchupPause')}</FormLabel>
            <FormInputHelpText text={translate('CatchupPauseHelpText')} />
            <FormInput
              type={inputTypes.NUMBER}
              name="catchupPause"
              min={5}
              max={3600}
              unit="seconds"
              onChange={handleInputChange}
              {...settings.catchupPause}
            />
          </FormRow>

          {/* Sonoko: the audio-language rule: the library's default and what counts as a sign of English audio. */}
          <FormRow>
            <FormLabel>{translate('AudioLanguage')}</FormLabel>
            <FormInputHelpText
              text={translate('AudioLanguageLibraryHelpText')}
            />
            <FormInput
              type={inputTypes.SELECT}
              name="audioLanguage"
              values={audioLanguageOptions().filter(
                (option) => option.key !== 'default'
              )}
              onChange={handleInputChange}
              {...settings.audioLanguage}
            />
          </FormRow>

          <FormRow>
            <FormLabel>{translate('DubTerms')}</FormLabel>
            <FormInputHelpText text={translate('DubTermsHelpText')} />
            <FormInput
              type={inputTypes.TEXT_TAG}
              name="dubTerms"
              onChange={handleInputChange}
              {...settings.dubTerms}
            />
          </FormRow>

          <FormRow>
            <FormLabel>{translate('DubGroups')}</FormLabel>
            <FormInputHelpText text={translate('DubGroupsHelpText')} />
            <FormInput
              type={inputTypes.TEXT_TAG}
              name="dubGroups"
              onChange={handleInputChange}
              {...settings.dubGroups}
            />
          </FormRow>

          <FormRow>
            <FormLabel>{translate('VerifyAudioTracks')}</FormLabel>
            <FormInput
              type={inputTypes.CHECK}
              name="verifyAudioTracks"
              helpText={translate('VerifyAudioTracksHelpText')}
              onChange={handleInputChange}
              {...settings.verifyAudioTracks}
            />
          </FormRow>

          <FormRow>
            <FormLabel>{translate('LearnDubGroups')}</FormLabel>
            <FormInput
              type={inputTypes.CHECK}
              name="learnDubGroups"
              helpText={translate('LearnDubGroupsHelpText')}
              onChange={handleInputChange}
              {...settings.learnDubGroups}
            />
          </FormRow>

          {/* Sonoko: which files Check Library Files and the hand-off check judge for their audio. */}
          <FormRow>
            <FormLabel>{translate('AudioCheckScope')}</FormLabel>
            <FormInputHelpText text={translate('AudioCheckScopeHelpText')} />
            <FormInput
              type={inputTypes.SELECT}
              name="audioCheckScope"
              values={[
                {
                  key: 'skipExtras',
                  value: translate('AudioCheckScopeSkipExtras'),
                },
                {
                  key: 'skipExtrasAndSpecials',
                  value: translate('AudioCheckScopeSkipExtrasAndSpecials'),
                },
                { key: 'all', value: translate('AudioCheckScopeAll') },
              ]}
              onChange={handleInputChange}
              {...settings.audioCheckScope}
            />
          </FormRow>

          {/* Sonoko: Anime Tosho, the one indexer looked up directly, by AniDB anime and episode IDs. */}
          <FormRow>
            <FormLabel>{translate('AnimeToshoEnabled')}</FormLabel>
            <FormInput
              type={inputTypes.CHECK}
              name="animeToshoEnabled"
              helpText={translate('AnimeToshoEnabledHelpText')}
              onChange={handleInputChange}
              {...settings.animeToshoEnabled}
            />
          </FormRow>

          {settings.animeToshoEnabled.value ? (
            <>
              <FormRow>
                <FormLabel>{translate('AnimeToshoUrl')}</FormLabel>
                <FormInputHelpText text={translate('AnimeToshoUrlHelpText')} />
                <FormInput
                  type={inputTypes.TEXT}
                  name="animeToshoUrl"
                  onChange={handleInputChange}
                  {...settings.animeToshoUrl}
                />
              </FormRow>

              <FormRow>
                <FormLabel>{translate('AnimeToshoTorrent')}</FormLabel>
                <FormInput
                  type={inputTypes.CHECK}
                  name="animeToshoTorrent"
                  helpText={translate('AnimeToshoTorrentHelpText')}
                  onChange={handleInputChange}
                  {...settings.animeToshoTorrent}
                />
              </FormRow>

              <FormRow>
                <FormLabel>{translate('AnimeToshoUsenet')}</FormLabel>
                <FormInput
                  type={inputTypes.CHECK}
                  name="animeToshoUsenet"
                  helpText={translate('AnimeToshoUsenetHelpText')}
                  onChange={handleInputChange}
                  {...settings.animeToshoUsenet}
                />
              </FormRow>

              <FormRow>
                <FormLabel>{translate('AnimeToshoAutomatic')}</FormLabel>
                <FormInput
                  type={inputTypes.CHECK}
                  name="animeToshoAutomatic"
                  helpText={translate('AnimeToshoAutomaticHelpText')}
                  onChange={handleInputChange}
                  {...settings.animeToshoAutomatic}
                />
              </FormRow>

              <FormRow>
                <FormLabel>{translate('AnimeToshoPriority')}</FormLabel>
                <FormInputHelpText
                  text={translate('AnimeToshoPriorityHelpText')}
                />
                <FormInput
                  type={inputTypes.NUMBER}
                  name="animeToshoPriority"
                  min={1}
                  max={50}
                  onChange={handleInputChange}
                  {...settings.animeToshoPriority}
                />
              </FormRow>
            </>
          ) : null}
        </Form>
      ) : null}
    </FieldSet>
  );
}

export default IndexerOptions;
