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

/** Cliques por batida: metade, um ou dois. */
export type ClickRate = "half" | "normal" | "double";

export interface Metronome {
  gain: number;
  pan: number;
  muted: boolean;
  solo: boolean;
  rate: ClickRate;
}

export type Quality =
  | "min"
  | "maj"
  | "dim"
  | "aug"
  | "min6"
  | "maj6"
  | "min7"
  | "min_maj7"
  | "maj7"
  | "dominant7"
  | "dim7"
  | "half_dim7"
  | "sus2"
  | "sus4";

export interface Chord {
  /** De 0 (dó) a 11 (si). */
  root: number;
  quality: Quality;
}

export interface Beat {
  time: number;
  /** Primeiro tempo do compasso. */
  downbeat: boolean;
  chord: Chord | null;
}

export interface Key {
  tonic: number;
  minor: boolean;
}

export interface Analysis {
  bpm: number | null;
  key: Key | null;
  beats: Beat[];
}

export interface Mix {
  tracks: Track[];
  master: number;
  speed: number;
  semitones: number;
  region: Region | null;
  metronome: Metronome;
}

/** Do mais rápido ao de maior qualidade. */
export type Model = "htdemucs" | "scnet-xl";

/** Modelo que o aplicativo baixa. */
export interface ModelInfo {
  name: Model | "beats" | "chords";
  bytes: number;
  installed: boolean;
  optional: boolean;
}

export interface Song {
  id: string;
  title: string;
  artist: string | null;
  duration: number;
  model: Model;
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
  /** Segundos que faltam, quando já dá para estimar. */
  remaining: number | null;
  model: Model;
  error: string | null;
}

export interface ExportOptions {
  stem: Stem | null;
  apply_changes: boolean;
}

export interface Video {
  id: string;
  title: string;
  channel: string | null;
  duration: number | null;
}

export interface Resolution {
  song: { title: string; artist: string | null; duration: number | null };
  videos: Video[];
  searched: boolean;
}

type Unsubscribe = () => void;

export interface Api {
  songs(): Promise<Song[]>;
  /** `analysis` é nula enquanto a música não passar por `analyzeSong`. */
  openSong(id: string): Promise<{ song: Song; mix: Mix; analysis: Analysis | null }>;
  analyzeSong(id: string): Promise<Analysis>;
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
  importSongs(paths: string[], model: Model): Promise<void>;
  linkToolsReady(): Promise<boolean>;
  installLinkTools(): Promise<void>;
  resolveLink(link: string): Promise<Resolution>;
  importVideo(id: string, title: string, artist: string | null, model: Model): Promise<void>;
  /** `false` quando é preciso indicar o arquivo original de novo. */
  improveSong(id: string): Promise<boolean>;
  cancelJob(id: number): Promise<void>;
  models(): Promise<ModelInfo[]>;
  /** Instala os necessários que faltarem; com `optional`, os opcionais também. */
  installModels(optional: boolean): Promise<void>;
  exportSong(id: string, mix: Mix, options: ExportOptions, target: string): Promise<void>;
  pickSongs(): Promise<string[]>;
  pickTarget(name: string): Promise<string | null>;
  onJobs(listener: (jobs: Job[]) => void): Unsubscribe;
  onImported(listener: (song: Song) => void): Unsubscribe;
  onExportProgress(listener: (percent: number) => void): Unsubscribe;
  onModelsProgress(listener: (percent: number) => void): Unsubscribe;
  onLinkToolsProgress(listener: (percent: number) => void): Unsubscribe;
  onDrop(listener: (event: { over: boolean; paths?: string[] }) => void): Unsubscribe;
}
