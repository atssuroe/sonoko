import React from 'react';
import Episode from 'Episode/Episode';
import SeasonEpisodeNumber from 'Episode/SeasonEpisodeNumber';
import Series from 'Series/Series';
import formatEntryEpisode from 'Utilities/Sonoko/formatEntryEpisode';

interface EpisodeCellContentProps {
  episodes: Episode[];
  isFullSeason: boolean;
  seasonNumbers: number[];
  series?: Series;
}

export default function EpisodeCellContent({
  episodes,
  isFullSeason,
  seasonNumbers,
  series,
}: EpisodeCellContentProps) {
  if (episodes.length === 0) {
    return '-';
  }

  // Sonoko: a whole entry is named by its title, never by its position in the franchise.
  if (isFullSeason && seasonNumbers.length) {
    const titles = [
      ...new Set(
        episodes.map((episode) => episode.seasonTitle).filter(Boolean)
      ),
    ];

    return titles.length ? titles.join(', ') : '-';
  }

  if (episodes.length === 1) {
    const episode = episodes[0];

    return (
      <SeasonEpisodeNumber
        seasonNumber={episode.seasonNumber}
        seasonTitle={episode.seasonTitle}
        episodeNumber={episode.episodeNumber}
        absoluteEpisodeNumber={episode.absoluteEpisodeNumber}
        seriesType={series?.seriesType}
        alternateTitles={series?.alternateTitles}
        sceneSeasonNumber={episode.sceneSeasonNumber}
        sceneEpisodeNumber={episode.sceneEpisodeNumber}
        sceneAbsoluteEpisodeNumber={episode.sceneAbsoluteEpisodeNumber}
        unverifiedSceneNumbering={episode.unverifiedSceneNumbering}
      />
    );
  }

  const firstEpisode = episodes[0];
  const lastEpisode = episodes[episodes.length - 1];

  // Sonoko: one entry's range ("Title · 01-12"), or each end named when they differ.
  if (firstEpisode.seasonTitle === lastEpisode.seasonTitle) {
    return formatEntryEpisode(
      firstEpisode.seasonTitle,
      firstEpisode.episodeNumber,
      lastEpisode.episodeNumber
    );
  }

  return `${formatEntryEpisode(
    firstEpisode.seasonTitle,
    firstEpisode.episodeNumber
  )} - ${formatEntryEpisode(
    lastEpisode.seasonTitle,
    lastEpisode.episodeNumber
  )}`;
}
