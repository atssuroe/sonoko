import React from 'react';
import DescriptionList from 'Components/DescriptionList/DescriptionList';
import DescriptionListItemDescription from 'Components/DescriptionList/DescriptionListItemDescription';
import DescriptionListItemTitle from 'Components/DescriptionList/DescriptionListItemTitle';
import FieldSet from 'Components/FieldSet';
import Link from 'Components/Link/Link';
import translate from 'Utilities/String/translate';

function MoreInfo() {
  return (
    <FieldSet legend={translate('MoreInfo')}>
      <DescriptionList>
        <DescriptionListItemTitle>
          {translate('Source')}
        </DescriptionListItemTitle>
        <DescriptionListItemDescription>
          <Link to="https://github.com/atssuroe/sonoko">
            github.com/atssuroe/sonoko
          </Link>
        </DescriptionListItemDescription>

        <DescriptionListItemTitle>
          {translate('FeatureRequests')}
        </DescriptionListItemTitle>
        <DescriptionListItemDescription>
          <Link to="https://github.com/atssuroe/sonoko/issues">
            github.com/atssuroe/sonoko/issues
          </Link>
        </DescriptionListItemDescription>

        <DescriptionListItemTitle>
          {translate('WebUiBasedOn')}
        </DescriptionListItemTitle>
        <DescriptionListItemDescription>
          <Link to="https://github.com/Sonarr/Sonarr">Sonarr (GPL-3.0)</Link>
        </DescriptionListItemDescription>

        <DescriptionListItemTitle>
          {translate('LibraryData')}
        </DescriptionListItemTitle>
        <DescriptionListItemDescription>
          <Link to="https://shokoanime.com/">Shoko</Link>
          {' · '}
          <Link to="https://anidb.net/">AniDB</Link>
        </DescriptionListItemDescription>
      </DescriptionList>
    </FieldSet>
  );
}

export default MoreInfo;
