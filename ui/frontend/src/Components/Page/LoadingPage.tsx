import React from 'react';
import LoadingIndicator from 'Components/Loading/LoadingIndicator';
import LoadingMessage from 'Components/Loading/LoadingMessage';
import styles from './LoadingPage.module.css';

// Sonoko: Sonoko's logo, as in the header, in place of Sonarr's.
function LoadingPage() {
  return (
    <div className={styles.page}>
      <img
        alt=""
        className={styles.logoFull}
        src={`${window.Sonoko.urlBase}/Content/Images/logo.svg`}
      />
      <LoadingMessage />
      <LoadingIndicator />
    </div>
  );
}

export default LoadingPage;
