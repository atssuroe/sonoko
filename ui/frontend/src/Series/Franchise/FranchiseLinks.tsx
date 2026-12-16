// Sonoko: the Links popover of a franchise: AniDB pages of its entries, Shoko, and related franchises.
import React from 'react';
import Link from 'Components/Link/Link';
import styles from 'Series/Details/SeriesDetailsLinks.module.css';
import { FranchiseLink, Season } from 'Series/Series';
import getSeriesPath from 'Utilities/Series/getSeriesPath';
import translate from 'Utilities/String/translate';
import { anidbAnimeUrl, relationName } from './franchise';

interface FranchiseLinksProps {
  seasons: Season[];
  links: FranchiseLink[];
  shokoUrl?: string | null;
}

function FranchiseLinks({ seasons, links, shokoUrl }: FranchiseLinksProps) {
  const entries = seasons.filter((season) => season.aid && !season.hidden);
  const related = links.filter((link) => link.relatedSeriesId);

  return (
    <div className={styles.links}>
      {shokoUrl ? (
        <div className={styles.linkBlock}>
          <Link className={styles.link} to={shokoUrl}>
            Shoko
          </Link>
        </div>
      ) : null}

      {entries.map((season) => (
        <div key={season.aid} className={styles.linkBlock}>
          <Link className={styles.link} to={anidbAnimeUrl(season.aid!)}>
            {season.title || `AniDB ${season.aid}`}
          </Link>
          <span className={styles.copyButton}>a{season.aid}</span>
        </div>
      ))}

      {related.map((link) => (
        <div
          key={`${link.aid}-${link.relatedAid}`}
          className={styles.linkBlock}
        >
          <Link
            className={styles.link}
            to={getSeriesPath({
              id: link.relatedSeriesId!,
              titleSlug: String(link.relatedSeriesId),
            })}
          >
            {link.relatedTitle ||
              translate('AniDbAnimeNumber', { aid: link.relatedAid })}
          </Link>
          <span className={styles.copyButton}>{relationName(link.type)}</span>
        </div>
      ))}
    </div>
  );
}

export default FranchiseLinks;
