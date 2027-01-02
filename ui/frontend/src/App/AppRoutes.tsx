import React from 'react';
import { Navigate, Route } from 'react-router-dom';
import Blocklist from 'Activity/Blocklist/Blocklist';
import DumpFolder from 'Activity/DumpFolder/DumpFolder';
import Duplicates from 'Activity/Duplicates/Duplicates';
import History from 'Activity/History/History';
import MissingArtwork from 'Activity/MissingArtwork/MissingArtwork';
import Queue from 'Activity/Queue/Queue';
import Timings from 'Activity/Timings/Timings';
import WrongAudio from 'Activity/WrongAudio/WrongAudio';
import AddNewSeries from 'AddSeries/AddNewSeries/AddNewSeries';
import CalendarPage from 'Calendar/CalendarPage';
import NotFound from 'Components/NotFound';
import SeriesDetailsPage from 'Series/Details/SeriesDetailsPage';
import ArtworkPage from 'Series/Franchise/Artwork/ArtworkPage';
import FranchiseAudit from 'Series/FranchiseAudit/FranchiseAudit';
import SeriesIndex from 'Series/Index/SeriesIndex';
import CustomFormatSettingsPage from 'Settings/CustomFormats/CustomFormatSettingsPage';
import DownloadClientSettings from 'Settings/DownloadClients/DownloadClientSettings';
import NotificationSettings from 'Settings/Notifications/NotificationSettings';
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

// Sonoko serves the pages it has a job for. Sonarr's other pages (wanted, library import,
// media management, import lists, updates, logs) stay in the tree, unrouted, to keep merges from upstream
// simple. Sonoko: Profiles, Quality, Custom Formats, Download Clients, Tasks and Backups came back with M2; Activity
// with M4; Connect (webhook and Discord) after it.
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

      {/* Sonoko: the pictures Jellyfin shows for a franchise. */}
      <Route
        path="/series/:titleSlug/:seriesId/artwork"
        element={<ArtworkPage />}
      />

      <Route
        path="/series/:titleSlug/:seriesId"
        element={<SeriesDetailsPage />}
      />

      <Route path="/series/:titleSlug" element={<SeriesDetailsPage />} />

      {/*
        Calendar: the franchises' episodes by release date (Sonoko: AniDB, Shoko or AnimeSchedule.net).
      */}

      <Route path="/calendar" element={<CalendarPage />} />

      {/*
        Activity (M4). Duplicates, Wrong Audio and Missing Artwork are Sonoko's own pages.
      */}

      {/* Sonoko: franchises compared with AniDB's relations. */}
      <Route path="/franchises/audit" element={<FranchiseAudit />} />

      <Route path="/activity/queue" element={<Queue />} />

      <Route path="/activity/history" element={<History />} />

      <Route path="/activity/blocklist" element={<Blocklist />} />

      <Route path="/activity/duplicates" element={<Duplicates />} />

      <Route path="/activity/dumpfolder" element={<DumpFolder />} />

      <Route path="/activity/wrongaudio" element={<WrongAudio />} />
      <Route path="/activity/timings" element={<Timings />} />

      <Route path="/activity/artwork" element={<MissingArtwork />} />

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

      <Route path="/settings/connect" element={<NotificationSettings />} />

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
