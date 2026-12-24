// Sonoko: how the calendar names an episode and its release time. AniDB numbers episodes per anime (an entry, shown
// by its title, where Sonarr shows a season number), and a date from AniDB has no time of day.
import formatTime from 'Utilities/Date/formatTime';
import padNumber from 'Utilities/Number/padNumber';
import translate from 'Utilities/String/translate';

export function episodeLabel(
  seasonTitle: string | undefined,
  first: number,
  last?: number
) {
  const numbers =
    last !== undefined && last !== first
      ? `${padNumber(first, 2)}-${padNumber(last, 2)}`
      : padNumber(first, 2);

  return seasonTitle
    ? translate('CalendarEpisodeOf', { entry: seasonTitle, numbers })
    : translate('CalendarEpisode', { numbers });
}

/** The release time, or "Date only" when only the date is known. */
export function airTimeLabel(
  airDateUtc: string,
  airTimeKnown: boolean | undefined,
  timeFormat: string
) {
  return airTimeKnown === false
    ? translate('CalendarDateOnly')
    : formatTime(airDateUtc, timeFormat);
}
