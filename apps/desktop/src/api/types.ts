export const STEMS = ["vocals", "drums", "bass", "guitar", "piano", "other"] as const;
export type Stem = (typeof STEMS)[number];

export interface Amount {
  on: boolean;
  /** De 0 a 1. */
  amount: number;
}

export interface Effects {
  /** Ganhos em decibéis, de -12 a 12. */
  equalizer: { on: boolean; low: number; mid: number; high: number };
  compressor: Amount;
  /** `time` em segundos. */
  echo: Amount & { time: number };
  reverb: Amount;
}

/** Os mesmos padrões do motor de áudio. */
export const NO_EFFECTS: Effects = {
  equalizer: { on: false, low: 0, mid: 0, high: 0 },
  compressor: { on: false, amount: 0.4 },
  echo: { on: false, amount: 0.4, time: 0.35 },
  reverb: { on: false, amount: 0.4 },
};

export interface Track {
  stem: Stem;
  gain: number;
  pan: number;
  muted: boolean;
  solo: boolean;
  effects: Effects;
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
  /** Acorde que soa a partir da batida. */
  chord: Chord | null;
  /** Acorde que soa do meio da batida até a próxima. */
  offbeat: Chord | null;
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

/** Modelo de letra, do mais rápido ao de maior qualidade. */
export type Transcriber = "whisper-small" | "whisper-turbo";
export type Language = "pt" | "en" | "es" | "fr" | "it" | "de" | "ja" | "ko";

export interface Line {
  start: number;
  end: number;
  text: string;
}

export interface Lyrics {
  language: Language;
  model: Transcriber;
  lines: Line[];
}

export interface Transcribing {
  /** Ainda baixando o modelo. */
  installing: boolean;
  percent: number;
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

/** Como separar uma música. */
export interface Plan {
  model: Model;
  /** Põe a guitarra e o teclado em faixas próprias. */
  split: boolean;
}

/** Item que o aplicativo baixa: um modelo ou, em `links`, os programas do YouTube. */
export interface ModelInfo {
  name: Model | "htdemucs-6s" | Transcriber | "beats" | "chords-cnn" | "graphics" | "links";
  /** Tamanho do download. */
  bytes: number;
  /** Espaço ocupado, se estiver instalado. */
  disk: number | null;
  installed: boolean;
  optional: boolean;
  /** Placa de vídeo encontrada, só em `graphics`. */
  card: string | null;
}

export interface Song {
  id: string;
  title: string;
  artist: string | null;
  duration: number;
  model: Model;
  /** Tem guitarra e teclado em faixas próprias. */
  split: boolean;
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
  split: boolean;
  /** Música da biblioteca que esta tarefa completa. */
  song: string | null;
  error: string | null;
  /** Lugar que a música vai ocupar em uma playlist. */
  item: { playlist: number; id: number } | null;
}

export interface PlaylistItem {
  id: number;
  title: string;
  artist: string | null;
  duration: number | null;
  /** Música da biblioteca. Nula enquanto não for separada. */
  song: string | null;
}

export interface Playlist {
  id: number;
  name: string;
  items: PlaylistItem[];
}

/** Música de um link de playlist, ainda não importada. */
export interface LinkTrack {
  source: string;
  title: string;
  artist: string | null;
  duration: number | null;
}

export interface ExportOptions {
  stem: Stem | null;
  apply_changes: boolean;
  apply_effects: boolean;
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

/** O que há em um link. `partial` indica que o site pode ter mais músicas. */
export type Found =
  | ({ kind: "song" } & Resolution)
  | { kind: "playlist"; name: string; tracks: LinkTrack[]; partial: boolean };

type Unsubscribe = () => void;

export interface Api {
  songs(): Promise<Song[]>;
  /** `analysis` é nula enquanto a música não passar por `analyzeSong`, e `lyrics`, por `transcribeSong`. */
  openSong(id: string): Promise<{ song: Song; mix: Mix; analysis: Analysis | null; lyrics: Lyrics | null }>;
  analyzeSong(id: string): Promise<Analysis>;
  /** Sem `language`, reconhece o idioma. Nula se for cancelada. */
  transcribeSong(id: string, model: Transcriber, language: Language | null): Promise<Lyrics | null>;
  cancelTranscription(): Promise<void>;
  /** Devolve a letra como ficou, sem as linhas vazias. */
  saveLyrics(id: string, lyrics: Lyrics): Promise<Lyrics>;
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
  importSongs(paths: string[], plan: Plan): Promise<void>;
  linkToolsReady(): Promise<boolean>;
  installLinkTools(): Promise<void>;
  resolveLink(link: string): Promise<Found>;
  importVideo(id: string, title: string, artist: string | null, plan: Plan): Promise<void>;
  playlists(): Promise<Playlist[]>;
  /** Cria a playlist e põe as músicas na fila. Devolve o identificador. */
  importPlaylist(name: string, tracks: LinkTrack[], plan: Plan): Promise<number>;
  /** Separa as músicas que faltam. */
  resumePlaylist(id: number, plan: Plan): Promise<void>;
  pausePlaylist(id: number): Promise<void>;
  renamePlaylist(id: number, name: string): Promise<void>;
  /** Com `songs`, apaga também as músicas que não estão em outra playlist. */
  removePlaylist(id: number, songs: boolean): Promise<void>;
  removePlaylistItem(id: number): Promise<void>;
  /** `false` quando é preciso indicar o arquivo original de novo. */
  improveSong(id: string): Promise<boolean>;
  /** Põe a guitarra e o teclado de uma música em faixas próprias. */
  splitSong(id: string): Promise<void>;
  cancelJob(id: number): Promise<void>;
  models(): Promise<ModelInfo[]>;
  /** Instala os necessários que faltarem e os opcionais escolhidos. */
  installModels(optional: ModelInfo["name"][]): Promise<void>;
  /** Um de cada vez. `false` se for cancelado. */
  installModel(name: ModelInfo["name"]): Promise<boolean>;
  cancelModel(): Promise<void>;
  /** Falha se algum modelo estiver em uso. */
  removeModel(name: ModelInfo["name"]): Promise<void>;
  /** `updatable` é falso no AppImage e em desenvolvimento, que são trocados à mão. */
  version(): Promise<{ current: string; updatable: boolean }>;
  /** Número da versão nova, se houver. */
  checkUpdate(): Promise<string | null>;
  /** Baixa, instala e abre o aplicativo de novo. */
  installUpdate(): Promise<void>;
  exportSong(id: string, mix: Mix, options: ExportOptions, target: string): Promise<void>;
  pickSongs(): Promise<string[]>;
  pickTarget(name: string): Promise<string | null>;
  onJobs(listener: (jobs: Job[]) => void): Unsubscribe;
  onImported(listener: (song: Song) => void): Unsubscribe;
  onExportProgress(listener: (percent: number) => void): Unsubscribe;
  onModelsProgress(listener: (percent: number) => void): Unsubscribe;
  onUpdateProgress(listener: (percent: number) => void): Unsubscribe;
  onLyricsProgress(listener: (progress: Transcribing) => void): Unsubscribe;
  onLinkToolsProgress(listener: (percent: number) => void): Unsubscribe;
  onDrop(listener: (event: { over: boolean; paths?: string[] }) => void): Unsubscribe;
}
