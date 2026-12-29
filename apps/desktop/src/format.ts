import type { Chord, Key, ModelInfo, Quality, Stem } from "./api";

export const STEM_NAMES: Record<Stem, string> = {
  vocals: "Voz",
  drums: "Bateria",
  bass: "Baixo",
  guitar: "Guitarra",
  piano: "Teclado",
  other: "Outros",
};

export const MODEL_NAMES: Record<ModelInfo["name"], string> = {
  htdemucs: "Separação das faixas",
  beats: "Batidas e compassos",
  "chords-cnn": "Acordes e tom",
  graphics: "Uso da placa de vídeo",
  "whisper-small": "Reconhecimento de letra",
  "htdemucs-6s": "Guitarra e teclado à parte",
  "scnet-xl": "Separação em alta qualidade",
  "whisper-turbo": "Reconhecimento de letra em alta qualidade",
  links: "Links do YouTube e do Spotify",
};
export const MODEL_HINTS: Record<ModelInfo["name"], string> = {
  htdemucs: "Separa voz, bateria, baixo e outros.",
  beats: "Marca o metrônomo e o BPM.",
  "chords-cnn": "Reconhece os acordes de cada música.",
  graphics: "Acelera a separação.",
  "whisper-small": "Reconhece o que é cantado.",
  "htdemucs-6s": "Separa em 6 faixas. As duas a mais são menos limpas.",
  "scnet-xl": "Voz e bateria mais limpas, mas bem mais lenta.",
  "whisper-turbo": "Erra menos palavras, mas bem mais lento.",
  links: "Baixa o áudio do YouTube.",
};

export function time(seconds: number): string {
  const whole = Math.max(0, Math.floor(seconds));
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

/** Duração longa, como “1 h 12 min”. */
export const length = (seconds: number) => {
  const minutes = Math.max(1, Math.round(seconds / 60));
  const hours = Math.floor(minutes / 60);
  return hours ? `${hours} h ${minutes % 60} min` : `${minutes} min`;
};
export const count = (songs: number) => (songs === 1 ? "1 música" : `${songs} músicas`);

/** Tempo que falta, arredondado para cima. */
export const left = (seconds: number) =>
  seconds < 60 ? "falta menos de 1 min" : `faltam cerca de ${Math.ceil(seconds / 60)} min`;
export const signed = (value: number) => (value > 0 ? `+${value}` : String(value).replace("-", "−"));
export const speedLabel = (value: number) => `${value.toFixed(2).replace(".", ",")}×`;
export const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value));
export const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

const SHARPS = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const FLATS = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];
const QUALITIES: Record<Quality, string> = {
  min: "m",
  maj: "",
  dim: "°",
  aug: "+",
  min6: "m6",
  maj6: "6",
  min7: "m7",
  min_maj7: "m7M",
  maj7: "7M",
  dominant7: "7",
  dim7: "°7",
  half_dim7: "m7(b5)",
  sus2: "sus2",
  sus4: "sus4",
};

/** Nomes das notas e dos acordes depois de mudar o tom, com sustenidos ou bemóis conforme o tom final. */
export function naming(key: Key | null, semitones: number) {
  const move = (note: number) => (((note + Math.round(semitones)) % 12) + 12) % 12;
  // Um tom menor usa a mesma armadura do maior três semitons acima.
  const signature = key ? (move(key.tonic) + (key.minor ? 3 : 0)) % 12 : 0;
  const names = [1, 3, 5, 8, 10].includes(signature) ? FLATS : SHARPS;
  return {
    key: key ? names[move(key.tonic)] + (key.minor ? "m" : "") : null,
    chord: (chord: Chord | null) => (chord ? names[move(chord.root)] + QUALITIES[chord.quality] : ""),
  };
}

export const megabytes = (bytes: number) =>
  bytes < 1e9 ? `${Math.round(bytes / 1e6)} MB` : `${(bytes / 1e9).toFixed(1).replace(".", ",")} GB`;
