export const STEMS = ["vocals", "drums", "bass", "other"] as const;
export type Stem = (typeof STEMS)[number];

export interface Track {
  stem: Stem;
  gain: number;
  pan: number;
  muted: boolean;
  solo: boolean;
}

export interface Region {
  start: number;
  end: number;
}

export interface Mix {
  tracks: Track[];
  master: number;
  speed: number;
  semitones: number;
  region: Region | null;
}

export interface Song {
  id: string;
  title: string;
  artist: string | null;
  duration: number;
  model: string;
}

export interface PlayerState {
  position: number;
  duration: number;
  playing: boolean;
  underruns: number;
  error: string | null;
}

export interface Job {
  id: number;
  title: string;
  status: "queued" | "running" | "failed";
  stage: string;
  progress: number;
  error: string | null;
}

export interface ExportOptions {
  stem: Stem | null;
  apply_changes: boolean;
}

type Unsubscribe = () => void;

export interface Api {
  songs(): Promise<Song[]>;
  openSong(id: string): Promise<{ song: Song; mix: Mix }>;
  closeSong(): Promise<void>;
  peaks(id: string): Promise<Uint8Array>;
  removeSong(id: string): Promise<void>;
  play(): Promise<void>;
  pause(): Promise<void>;
  seek(position: number): Promise<void>;
  setMix(mix: Mix): Promise<void>;
  saveMix(id: string, mix: Mix): Promise<void>;
  playerState(): Promise<PlayerState>;
  jobs(): Promise<Job[]>;
  importSongs(paths: string[]): Promise<void>;
  cancelJob(id: number): Promise<void>;
  modelReady(): Promise<boolean>;
  installModel(path: string): Promise<void>;
  exportSong(id: string, mix: Mix, options: ExportOptions, target: string): Promise<void>;
  pickSongs(): Promise<string[]>;
  pickModel(): Promise<string | null>;
  pickTarget(name: string): Promise<string | null>;
  onJobs(listener: (jobs: Job[]) => void): Unsubscribe;
  onImported(listener: (song: Song) => void): Unsubscribe;
  onExportProgress(listener: (percent: number) => void): Unsubscribe;
  onDrop(listener: (event: { over: boolean; paths?: string[] }) => void): Unsubscribe;
}
