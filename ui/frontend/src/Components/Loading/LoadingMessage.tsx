import React from 'react';
import styles from './LoadingMessage.module.css';

// Sonoko: its own lines, in place of Sonarr's.
const messages = [
  'Previously on Sonoko...',
  'Asking AniDB nicely. It has a rate limit.',
  'Untangling a franchise’s relations...',
  'Working out which season is really season 2...',
  'Sorting the OVAs from the movies...',
  'Skipping the recap episode...',
  'This is filler. Feel free to skip it.',
  'Waiting for the next cour...',
  'Humming the opening theme...',
  'Powering up (part 1 of 3)...',
  'Reading ahead in the light novel...',
  'Brewing tea for Shoko...',
  'Catching falling sakura petals...',
  'Rewatching the first season before the sequel...',
  'Timing the subtitles...',
  'Kira kira...',
  'To be continued...',
];

let message: string | null = null;

function LoadingMessage() {
  if (!message) {
    const index = Math.floor(Math.random() * messages.length);
    message = messages[index];
  }

  return <div className={styles.loadingMessage}>{message}</div>;
}

export default LoadingMessage;
