import React from 'react';
import { Navigate, Route } from 'react-router-dom';
import AddNewSeries from 'AddSeries/AddNewSeries/AddNewSeries';
import NotFound from 'Components/NotFound';
import SeriesDetailsPage from 'Series/Details/SeriesDetailsPage';
import SeriesIndex from 'Series/Index/SeriesIndex';
import Settings from 'Settings/Settings';
import TagSettings from 'Settings/Tags/TagSettings';
import UISettings from 'Settings/UI/UISettings';
import Status from 'System/Status/Status';

// Sonoko serves the pages it has a job for. Sonarr's other pages (calendar, activity, wanted, library import,
// download and indexer settings, backups, updates, logs) stay in the tree, unrouted, to keep merges from upstream simple.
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

      <Route path="/settings/tags" element={<TagSettings />} />

      <Route path="/settings/ui" element={<UISettings />} />

      {/*
        System
      */}

      <Route path="/system/status" element={<Status />} />

      {/*
        Not Found
      */}

      <Route path="*" element={<NotFound />} />
    </>
  );
}
