import React from 'react';
import Icon, { IconName } from 'Components/Icon';
import Link from 'Components/Link/Link';
import PageContentBody from 'Components/Page/PageContentBody';
import PageHeading from 'Components/Page/PageHeading';
import { icons } from 'Helpers/Props';
import translate from 'Utilities/String/translate';
import SettingsPage from './SettingsPage';
import styles from './Settings.module.css';

interface SectionEntry {
  to: string;
  iconName: IconName;
  title: string;
  summary: string;
}

// Sonoko: the settings sections the bible keeps, in the order Sonarr lists them, with Shoko first.
function buildSections(): SectionEntry[] {
  return [
    {
      to: '/settings/shoko',
      iconName: icons.SERIES_CONTINUING,
      title: translate('Shoko'),
      summary: translate('ShokoSettingsSummary'),
    },
    {
      to: '/settings/profiles',
      iconName: icons.PROFILE,
      title: translate('Profiles'),
      summary: translate('ProfilesSettingsSummary'),
    },
    {
      to: '/settings/quality',
      iconName: icons.MEDIA_INFO,
      title: translate('Quality'),
      summary: translate('QualitySettingsSummary'),
    },
    {
      to: '/settings/customformats',
      iconName: icons.SCORE,
      title: translate('CustomFormats'),
      summary: translate('CustomFormatsSettingsSummary'),
    },
    {
      to: '/settings/indexers',
      iconName: icons.SEARCH,
      title: translate('Indexers'),
      summary: translate('ProwlarrIndexersSettingsSummary'),
    },
    {
      to: '/settings/downloadclients',
      iconName: icons.DOWNLOAD,
      title: translate('DownloadClients'),
      summary: translate('DownloadClientsSettingsSummary'),
    },
    {
      to: '/settings/connect',
      iconName: icons.CONNECT,
      title: translate('Connect'),
      summary: translate('SonokoConnectSettingsSummary'),
    },
    {
      to: '/settings/tags',
      iconName: icons.TAGS,
      title: translate('Tags'),
      summary: translate('TagsSettingsSummary'),
    },
    {
      to: '/settings/general',
      iconName: icons.SETTINGS,
      title: translate('General'),
      summary: translate('SonokoGeneralSettingsSummary'),
    },
    {
      to: '/settings/ui',
      iconName: icons.VIEW,
      title: translate('Ui'),
      summary: translate('UiSettingsSummary'),
    },
  ];
}

function Settings() {
  const sections = buildSections();

  return (
    <SettingsPage title={translate('Settings')} showSave={false}>
      <PageContentBody className={styles.body}>
        <div className={styles.section}>
          <PageHeading title={translate('Settings')} />

          <div className={styles.grid}>
            {sections.map((section) => (
              <Link key={section.to} className={styles.card} to={section.to}>
                <div className={styles.cardHead}>
                  <span className={styles.cardIcon}>
                    <Icon name={section.iconName} size={16} />
                  </span>
                  <h2 className={styles.cardTitle}>{section.title}</h2>
                </div>
                <p className={styles.cardSummary}>{section.summary}</p>
              </Link>
            ))}
          </div>
        </div>
      </PageContentBody>
    </SettingsPage>
  );
}

export default Settings;
