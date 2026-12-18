// Sonoko: words and helpers for franchises (Sonarr's series) and their entries (Sonarr's seasons).
import moment from 'moment-timezone';
import Episode from 'Episode/Episode';
import { AirRange, Season } from 'Series/Series';
import translate from 'Utilities/String/translate';

const KIND_KEYS: Record<string, string> = {
  tv: 'KindTv',
  tv_series: 'KindTv',
  tv_special: 'KindTvSpecial',
  movie: 'KindMovie',
  ova: 'KindOva',
  web: 'KindWeb',
  music_video: 'KindMusicVideo',
  other: 'KindOther',
};

function words(value: string) {
  const text = value.replace(/_/g, ' ');

  return text.charAt(0).toUpperCase() + text.slice(1);
}

/** AniDB's type of an entry, as a badge: TV, Movie, OVA… */
export function kindName(kind?: string | null) {
  if (!kind || kind === 'unknown') {
    return null;
  }

  const key = KIND_KEYS[kind];

  return key ? translate(key) : words(kind);
}

const RELATION_KEYS: Record<string, string> = {
  side_story: 'RelationSideStory',
  sequel: 'RelationSequel',
  prequel: 'RelationPrequel',
  summary: 'RelationSummary',
  full_story: 'RelationFullStory',
  parent_story: 'RelationParentStory',
  alternative_setting: 'RelationAlternativeSetting',
  alternative_version: 'RelationAlternativeVersion',
  same_setting: 'RelationSameSetting',
  spin_off: 'RelationSpinOff',
  character: 'RelationCharacter',
  other: 'RelationOther',
};

/** How an entry relates to the main line, when it is not on it. */
export function relationName(relation?: string | null) {
  if (!relation) {
    return null;
  }

  const key = RELATION_KEYS[relation];

  return key ? translate(key) : words(relation);
}

function formatDay(date: string, format: string) {
  return moment(date).format(format);
}

/** "Jan 1 2010 – Mar 20 2010", "from Apr 2024", "~2025" … */
export function formatAirRange(
  range: AirRange | null | undefined,
  shortDateFormat: string
) {
  if (!range || (!range.start && !range.end)) {
    return null;
  }

  const prefix = range.approx ? '~' : '';
  const start = range.start ? formatDay(range.start, shortDateFormat) : null;
  const end = range.end ? formatDay(range.end, shortDateFormat) : null;

  if (start && end) {
    return start === end ? `${prefix}${start}` : `${prefix}${start} – ${end}`;
  }

  if (start) {
    return translate('AirRangeFrom', { date: `${prefix}${start}` });
  }

  return translate('AirRangeUntil', { date: `${prefix}${end}` });
}

/** Entries shown on the franchise page: hidden and merged entries are not. */
export function shownEntries(
  seasons: Season[],
  direction: 'asc' | 'desc'
): Season[] {
  const shown = seasons
    .filter((season) => !season.hidden && season.mergedIntoAid == null)
    .sort((a, b) => a.seasonNumber - b.seasonNumber);

  return direction === 'desc' ? shown.reverse() : shown;
}

export function isRegular(episode: Episode) {
  return !episode.episodeType || episode.episodeType === 'regular';
}

export function anidbAnimeUrl(aid: number) {
  return `https://anidb.net/anime/${aid}`;
}

export function anidbEpisodeUrl(eid: number) {
  return `https://anidb.net/episode/${eid}`;
}

/** Shoko's own page for the series behind an entry, next to the franchise's link. */
export function shokoSeriesUrl(
  franchiseShokoUrl: string | null | undefined,
  shokoSeriesId: number | null | undefined
) {
  if (!franchiseShokoUrl || shokoSeriesId == null) {
    return null;
  }

  return franchiseShokoUrl.replace(/\/\d+$/, `/${shokoSeriesId}`);
}

/** Choices for monitoring entries that join the franchise later. */
/** Sonoko: a franchise's audio-language rule; `default` follows the library's (sent as null). */
export function audioLanguageOptions() {
  return [
    { key: 'default', value: translate('AudioLanguageDefault') },
    { key: 'english', value: translate('AudioLanguageEnglish') },
    { key: 'japanese', value: translate('AudioLanguageJapanese') },
    { key: 'any', value: translate('AudioLanguageAny') },
  ];
}

export function monitorNewEntriesOptions() {
  return [
    { key: 'all', value: translate('MonitorNewEntriesAll') },
    { key: 'main_only', value: translate('MonitorNewEntriesMainOnly') },
    { key: 'none', value: translate('MonitorNewEntriesNone') },
  ];
}
