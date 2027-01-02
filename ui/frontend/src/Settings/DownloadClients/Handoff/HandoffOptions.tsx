// Sonoko: how finished downloads reach Shoko, and what happens to failed ones (bible, "Hand-off to Shoko and import
// verification" and "Queue polling and failure handling").
import React, { useCallback } from 'react';
import Alert from 'Components/Alert';
import FieldSet from 'Components/FieldSet';
import Form from 'Components/Form/Form';
import FormInput from 'Components/Form/FormInput';
import FormInputHelpText from 'Components/Form/FormInputHelpText';
import FormLabel from 'Components/Form/FormLabel';
import FormRow from 'Components/Form/FormRow';
import { EnhancedSelectInputValue } from 'Components/Form/Select/EnhancedSelectInput';
import SpinnerButton from 'Components/Link/SpinnerButton';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import { inputTypes, kinds } from 'Helpers/Props';
import { useManageSettings } from 'Settings/useSettings';
import { InputChanged } from 'typings/inputs';
import translate from 'Utilities/String/translate';

interface HandoffSettingsModel {
  placeNextToExisting: boolean;
  shokoIdentifyTimeout: number;
  removeReplacedFiles: boolean;
  stallTimeout: number;
  redownloadFailed: boolean;
  torrentTransfer: string;
  wrongAudioFolder: string;
  duplicatesFolder: string;
  dumpFolder: string;
  moveWrongAudio: boolean;
  moveDuplicates: boolean;
}

const torrentTransferOptions: EnhancedSelectInputValue<string>[] = [
  {
    key: 'hardlink',
    get value() {
      return translate('TorrentTransferHardlink');
    },
  },
  // Sonoko: qBittorrent moves the files itself and seeds them from Shoko's folder.
  {
    key: 'moveAndSeed',
    get value() {
      return translate('TorrentTransferMoveAndSeed');
    },
  },
  {
    key: 'move',
    get value() {
      return translate('TorrentTransferMove');
    },
  },
  // Sonoko: seed to the client's limits, then move.
  {
    key: 'seedThenMove',
    get value() {
      return translate('TorrentTransferSeedThenMove');
    },
  },
];

function HandoffOptions() {
  const {
    isFetching,
    isFetched,
    error,
    hasSettings,
    settings,
    hasPendingChanges,
    isSaving,
    saveError,
    saveSettings,
    updateSetting,
  } = useManageSettings<HandoffSettingsModel>('/settings/handoff');

  const handleInputChange = useCallback(
    ({ name, value }: InputChanged) => {
      // @ts-expect-error - InputChanged name/value are not typed as keyof HandoffSettingsModel
      updateSetting(name, value);
    },
    [updateSetting]
  );

  // Beside Save as well: the field the server names may be far above it.
  const problems = Array.isArray(saveError?.statusBody)
    ? (saveError.statusBody as { errorMessage?: string }[])
        .map(({ errorMessage }) => errorMessage)
        .filter((message) => !!message)
    : [];

  const handleSavePress = useCallback(() => saveSettings(), [saveSettings]);

  return (
    <FieldSet legend={translate('HandoffToShoko')}>
      {isFetching && !isFetched ? <LoadingIndicator /> : null}

      {!isFetching && error ? (
        <Alert kind={kinds.DANGER}>
          {translate('HandoffOptionsLoadError')}
        </Alert>
      ) : null}

      {hasSettings && isFetched && !error ? (
        <Form>
          <FormRow>
            <FormLabel>{translate('TorrentTransfer')}</FormLabel>
            <FormInputHelpText text={translate('TorrentTransferHelpText')} />
            <FormInput
              type={inputTypes.SELECT}
              name="torrentTransfer"
              values={torrentTransferOptions}
              onChange={handleInputChange}
              {...settings.torrentTransfer}
            />
          </FormRow>

          <FormRow>
            <FormLabel>{translate('PlaceNextToExisting')}</FormLabel>
            <FormInput
              type={inputTypes.CHECK}
              name="placeNextToExisting"
              helpText={translate('PlaceNextToExistingHelpText')}
              onChange={handleInputChange}
              {...settings.placeNextToExisting}
            />
          </FormRow>

          <FormRow>
            <FormLabel>{translate('ShokoIdentifyTimeout')}</FormLabel>
            <FormInputHelpText
              text={translate('ShokoIdentifyTimeoutHelpText')}
            />
            <FormInput
              type={inputTypes.NUMBER}
              name="shokoIdentifyTimeout"
              min={1}
              unit="minutes"
              onChange={handleInputChange}
              {...settings.shokoIdentifyTimeout}
            />
          </FormRow>

          <FormRow>
            <FormLabel>{translate('RemoveReplacedFiles')}</FormLabel>
            <FormInput
              type={inputTypes.CHECK}
              name="removeReplacedFiles"
              helpText={translate('RemoveReplacedFilesHelpText')}
              onChange={handleInputChange}
              {...settings.removeReplacedFiles}
            />
          </FormRow>

          <FormRow>
            <FormLabel>{translate('StallTimeout')}</FormLabel>
            <FormInputHelpText text={translate('StallTimeoutHelpText')} />
            <FormInput
              type={inputTypes.NUMBER}
              name="stallTimeout"
              min={1}
              unit="minutes"
              onChange={handleInputChange}
              {...settings.stallTimeout}
            />
          </FormRow>

          <FormRow>
            <FormLabel>{translate('RedownloadFailed')}</FormLabel>
            <FormInput
              type={inputTypes.CHECK}
              name="redownloadFailed"
              helpText={translate('RedownloadFailedHelpText')}
              onChange={handleInputChange}
              {...settings.redownloadFailed}
            />
          </FormRow>

          {/* Sonoko: where files leave the library for checking (Activity > Wrong Audio and Duplicates). */}
          <FieldSet legend={translate('LibraryCleanup')}>
            <FormRow>
              <FormLabel>{translate('WrongAudioFolder')}</FormLabel>
              <FormInputHelpText text={translate('WrongAudioFolderHelpText')} />
              <FormInput
                type={inputTypes.TEXT}
                name="wrongAudioFolder"
                placeholder="/wronglanguage"
                onChange={handleInputChange}
                {...settings.wrongAudioFolder}
              />
            </FormRow>

            <FormRow>
              <FormLabel>{translate('MoveWrongAudio')}</FormLabel>
              <FormInput
                type={inputTypes.CHECK}
                name="moveWrongAudio"
                helpText={translate('MoveWrongAudioHelpText')}
                onChange={handleInputChange}
                {...settings.moveWrongAudio}
              />
            </FormRow>

            <FormRow>
              <FormLabel>{translate('DuplicatesFolder')}</FormLabel>
              <FormInputHelpText text={translate('DuplicatesFolderHelpText')} />
              <FormInput
                type={inputTypes.TEXT}
                name="duplicatesFolder"
                placeholder="/duplicates"
                onChange={handleInputChange}
                {...settings.duplicatesFolder}
              />
            </FormRow>

            <FormRow>
              <FormLabel>{translate('MoveDuplicates')}</FormLabel>
              <FormInput
                type={inputTypes.CHECK}
                name="moveDuplicates"
                helpText={translate('MoveDuplicatesHelpText')}
                onChange={handleInputChange}
                {...settings.moveDuplicates}
              />
            </FormRow>

            <FormRow>
              <FormLabel>{translate('DumpFolder')}</FormLabel>
              <FormInputHelpText
                text={translate('DumpFolderSettingHelpText')}
              />
              <FormInput
                type={inputTypes.TEXT}
                name="dumpFolder"
                placeholder="/data/check/dump"
                onChange={handleInputChange}
                {...settings.dumpFolder}
              />
            </FormRow>
          </FieldSet>

          <SpinnerButton
            kind={kinds.PRIMARY}
            isSpinning={isSaving}
            isDisabled={!hasPendingChanges}
            onPress={handleSavePress}
          >
            {translate('Save')}
          </SpinnerButton>

          {problems.map((problem) => (
            <Alert key={problem} kind={kinds.DANGER}>
              {problem}
            </Alert>
          ))}
        </Form>
      ) : null}
    </FieldSet>
  );
}

export default HandoffOptions;
