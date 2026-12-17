import React from 'react';
import { Navigate, Route } from 'react-router-dom';
import AddNewSeries from 'AddSeries/AddNewSeries/AddNewSeries';
import NotFound from 'Components/NotFound';
import SeriesDetailsPage from 'Series/Details/SeriesDetailsPage';
import SeriesIndex from 'Series/Index/SeriesIndex';
import CustomFormatSettingsPage from 'Settings/CustomFormats/CustomFormatSettingsPage';
import DownloadClientSettings from 'Settings/DownloadClients/DownloadClientSettings';
import Profiles from 'Settings/Profiles/Profiles';
import ProwlarrSettings from 'Settings/Prowlarr/ProwlarrSettings';
import Quality from 'Settings/Quality/Quality';
import Settings from 'Settings/Settings';
import ShokoSettings from 'Settings/Shoko/ShokoSettings';
import GeneralSettings from 'Settings/Sonoko/GeneralSettings';
import TagSettings from 'Settings/Tags/TagSettings';
import UISettings from 'Settings/UI/UISettings';
import Backups from 'System/Backup/Backups';
import Status from 'System/Status/Status';
import Tasks from 'System/Tasks/Tasks';

// Sonoko serves the pages it has a job for. Sonarr's other pages (calendar, activity, wanted, library import,
// media management, import lists, connect, updates, logs) stay in the tree, unrouted, to keep merges from upstream
// simple. Sonoko: Profiles, Quality, Custom Formats, Download Clients, Tasks and Backups came back with M2.
export function appRouteElements() {
  return (
    <>
      <Route path="/" element={<Navigate to="/series" replace={true} />} />

      {/*
        Franchises (Sonarr's series)
      */}

      <Route path="/series" element={<SeriesIndex />} />

      <Route path="/add/new" element={<AddNewSeries />} />

      <Route
        path="/serieseditor"
        element={<Navigate to="/series" replace={true} />}
      />

      <Route
        path="/series/:titleSlug/:seriesId"
        element={<SeriesDetailsPage />}
      />

      <Route path="/series/:titleSlug" element={<SeriesDetailsPage />} />

      {/*
        Settings
      */}

      <Route path="/settings" element={<Settings />} />

      <Route path="/settings/shoko" element={<ShokoSettings />} />

      <Route path="/settings/profiles" element={<Profiles />} />

      <Route path="/settings/quality" element={<Quality />} />

      <Route
        path="/settings/customformats"
        element={<CustomFormatSettingsPage />}
      />

      <Route
        path="/settings/downloadclients"
        element={<DownloadClientSettings />}
      />

      <Route path="/settings/indexers" element={<ProwlarrSettings />} />

      <Route path="/settings/tags" element={<TagSettings />} />

      <Route path="/settings/general" element={<GeneralSettings />} />

      <Route path="/settings/ui" element={<UISettings />} />

      {/*
        System
      */}

      <Route path="/system/status" element={<Status />} />

      <Route path="/system/tasks" element={<Tasks />} />

      <Route path="/system/backup" element={<Backups />} />

      {/*
        Not Found
      */}

      <Route path="*" element={<NotFound />} />
    </>
  );
}
