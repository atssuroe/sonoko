import React from 'react';
import CheckInput from 'Components/Form/CheckInput';
import FormInputHelpText from 'Components/Form/FormInputHelpText';
import FormLabel from 'Components/Form/FormLabel';
import FormRow from 'Components/Form/FormRow';
import { CheckInputChanged } from 'typings/inputs';
import { PendingSection } from 'typings/pending';
import translate from 'Utilities/String/translate';
import { NotificationModel } from '../useConnections';
import styles from './NotificationEventItems.module.css';

interface NotificationEventItemsProps {
  item: PendingSection<NotificationModel>;
  onInputChange: (change: CheckInputChanged) => void;
}

// Sonoko: the bible's five triggers (bible, "Notifications"). On Verified rides on Sonarr's `onDownload`, On
// Unrecognized on `onManualInteractionRequired`; On Download Failure is Sonoko's own. Sonarr's other triggers
// (rename, series add/delete, file delete, health restored, application update) have no Sonoko event.
function NotificationEventItems({
  item,
  onInputChange,
}: NotificationEventItemsProps) {
  const {
    onGrab,
    onDownload,
    onManualInteractionRequired,
    onDownloadFailure,
    onHealthIssue,
    supportsOnGrab,
    supportsOnDownload,
    supportsOnManualInteractionRequired,
    supportsOnDownloadFailure,
    supportsOnHealthIssue,
    includeHealthWarnings,
  } = item;

  return (
    <FormRow>
      <FormLabel>{translate('NotificationTriggers')}</FormLabel>
      <div>
        <FormInputHelpText
          text={translate('SonokoNotificationTriggersHelpText')}
        />
        <div className={styles.events}>
          <div>
            <CheckInput
              name="onGrab"
              helpText={translate('OnGrab')}
              isDisabled={!supportsOnGrab.value}
              {...onGrab}
              onChange={onInputChange}
            />
          </div>

          <div>
            <CheckInput
              name="onDownload"
              helpText={translate('OnVerified')}
              isDisabled={!supportsOnDownload.value}
              {...onDownload}
              onChange={onInputChange}
            />
          </div>

          <div>
            <CheckInput
              name="onManualInteractionRequired"
              helpText={translate('OnUnrecognized')}
              isDisabled={!supportsOnManualInteractionRequired.value}
              {...onManualInteractionRequired}
              onChange={onInputChange}
            />
          </div>

          <div>
            <CheckInput
              name="onDownloadFailure"
              helpText={translate('OnDownloadFailure')}
              isDisabled={!supportsOnDownloadFailure?.value}
              {...onDownloadFailure}
              onChange={onInputChange}
            />
          </div>

          <div>
            <CheckInput
              name="onHealthIssue"
              helpText={translate('OnHealthIssue')}
              isDisabled={!supportsOnHealthIssue.value}
              {...onHealthIssue}
              onChange={onInputChange}
            />
          </div>

          {onHealthIssue.value && (
            <div>
              <CheckInput
                name="includeHealthWarnings"
                helpText={translate('IncludeHealthWarnings')}
                isDisabled={!supportsOnHealthIssue.value}
                {...includeHealthWarnings}
                onChange={onInputChange}
              />
            </div>
          )}
        </div>
      </div>
    </FormRow>
  );
}

export default NotificationEventItems;
