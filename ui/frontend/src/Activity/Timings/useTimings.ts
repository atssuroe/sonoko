// Sonoko: how long recent downloads took, step by step (Activity > Timings).
import useApiQuery from 'Helpers/Hooks/useApiQuery';

export type StepKey = 'publish' | 'grab' | 'download' | 'handoff' | 'identify';

export interface TimingStep {
  key: StepKey;
  seconds: number;
}

export interface TimedDownload {
  id: number;
  seriesId?: number;
  seriesTitle?: string;
  /** The anime its episodes belong to. */
  entryTitle?: string;
  episodeNumbers: number[];
  releaseTitle: string;
  protocol: string;
  /** What its release time is of. Absent: no time is known, so it counts from the release's publication. */
  releaseKind?: 'dub' | 'sub';
  start?: string;
  verified?: string;
  steps: TimingStep[];
  total?: number;
}

interface Timings {
  downloads: TimedDownload[];
  medians: (TimingStep & { count: number })[];
  total?: number;
}

/** A setting that makes episodes wait: minutes or seconds in `value`, where that is known. */
export interface Wait {
  key: string;
  value?: number;
  link?: string;
}

export const useTimings = () => {
  return useApiQuery<Timings>({ path: '/timings' });
};

export const useWaits = () => {
  return useApiQuery<Wait[]>({ path: '/timings/waits' });
};
