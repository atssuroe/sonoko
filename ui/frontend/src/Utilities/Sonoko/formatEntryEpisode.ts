import padNumber from 'Utilities/Number/padNumber';

/**
 * Sonoko: a season is an AniDB entry, so an episode is named by its entry and number ("Dragon Ball Super: Beerus ·
 * 04"), never by the entry's position in the franchise (33x04). Specials keep AniDB's "S" prefix.
 */
export default function formatEntryEpisode(
  entryTitle: string | null | undefined,
  episodeNumber: number,
  lastEpisodeNumber?: number,
  special = false
): string {
  const prefix = special ? 'S' : '';
  let numbers = `${prefix}${padNumber(episodeNumber, 2)}`;

  if (lastEpisodeNumber !== undefined && lastEpisodeNumber !== episodeNumber) {
    numbers = `${numbers}-${prefix}${padNumber(lastEpisodeNumber, 2)}`;
  }

  return entryTitle ? `${entryTitle} · ${numbers}` : numbers;
}
