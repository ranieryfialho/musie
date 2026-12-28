import { type Analysis, type Api, type Job, type Lyrics, type Mix, type ModelInfo, type Song, NO_EFFECTS, STEMS } from "./types";

/** Dados fictícios para trabalhar na tela pelo navegador, sem o aplicativo. */
export function createMock(): Api {
  const song = (id: string, title: string, artist: string | null, duration: number): Song => ({
    id,
    title,
    artist,
    duration,
    model: id === "2" ? "scnet-xl" : "htdemucs",
  });
  let songs = [
    song("1", "Canção de exemplo", "Artista fictício", 214),
    song("2", "Ensaio de sábado", null, 187),
    song("3", "Um título bem comprido para conferir como a lista corta o texto", "Banda", 305),
  ];
  const mixes = new Map<string, Mix>();
  const emptyMix = (): Mix => ({
    tracks: STEMS.map((stem) => ({ stem, gain: 1, pan: 0, muted: false, solo: false, effects: NO_EFFECTS })),
    master: 1,
    speed: 1,
    semitones: 0,
    region: null,
    metronome: { gain: 1, pan: 0, muted: true, solo: false, rate: "normal" },
  });
  // Fá maior a 112 BPM, começando com dois tempos soltos antes do primeiro compasso.
  const analysis = (seconds: number): Analysis => {
    const progression = [
      { root: 5, quality: "maj" },
      { root: 0, quality: "maj" },
      { root: 2, quality: "min7" },
      { root: 10, quality: "maj7" },
    ] as const;
    const interval = 60 / 112;
    const beats = Array.from({ length: Math.floor((seconds - 1) / interval) }, (_, index) => {
      const position = index - 2;
      const chord = progression[Math.floor(position / 4) % 4] ?? null;
      const passing = position % 16 === 15 ? ({ root: 10, quality: "half_dim7" } as const) : chord;
      return { time: 0.6 + index * interval, downbeat: position >= 0 && position % 4 === 0, chord: passing };
    });
    return { bpm: 112, key: { tonic: 5, minor: false }, beats };
  };
  let mix = emptyMix();
  let duration = 0;
  let playing = false;
  let base = 0;
  let since = 0;
  const position = () => {
    let now = playing ? base + ((performance.now() - since) / 1000) * mix.speed : base;
    if (mix.region && now >= mix.region.end) {
      now = mix.region.start + ((now - mix.region.start) % (mix.region.end - mix.region.start));
    }
    return Math.min(now, duration);
  };
  const rebase = (to = position()) => {
    base = to;
    since = performance.now();
  };
  const installed = !location.search.includes("sem-modelo");
  let models: ModelInfo[] = [
    { name: "htdemucs", bytes: 84_141_911, installed, optional: false, card: null },
    { name: "beats", bytes: 8_451_101, installed, optional: false, card: null },
    { name: "chords", bytes: 12_229_576, installed, optional: false, card: null },
    { name: "whisper-small", bytes: 251_516_681, installed, optional: false, card: null },
    { name: "graphics", bytes: 18_122_790, installed: installed && !location.search.includes("placa-nova"), optional: false, card: "NVIDIA GeForce RTX 3060" },
    { name: "scnet-xl", bytes: 214_000_000, installed: false, optional: true, card: null },
    { name: "whisper-turbo", bytes: 1_087_361_337, installed: false, optional: true, card: null },
  ];
  const lyrics = new Map<string, Lyrics>();
  let transcribing = 0;
  const example = (): Lyrics => ({
    language: "pt",
    model: "whisper-small",
    lines: Array.from({ length: 30 }, (_, index) => ({
      start: 8 + index * 6,
      end: 13 + index * 6,
      text: ["Esta é uma linha de exemplo", "Outra linha, um pouco mais comprida, para ver onde o texto quebra", "E mais uma"][index % 3] ?? "",
    })),
  });
  if (!location.search.includes("sem-letra")) lyrics.set("1", example());
  if (location.search.includes("sem-musicas")) songs = [];
  let toolsReady = false;
  const pause = (milliseconds: number) => new Promise((done) => setTimeout(done, milliseconds));
  const demoJobs: Job[] = [
    { id: 1, title: "Música nova", status: "running", stage: "Separando as faixas", progress: 0.42, remaining: 380, model: "scnet-xl", error: null },
  ];

  return {
    songs: async () => songs,
    openSong: async (id) => {
      const found = songs.find((item) => item.id === id);
      if (!found) throw "música não encontrada na biblioteca";
      mix = mixes.get(id) ?? emptyMix();
      duration = found.duration;
      playing = false;
      base = 0;
      return { song: found, mix, analysis: id === "1" ? analysis(duration) : null, lyrics: lyrics.get(id) ?? null };
    },
    analyzeSong: async (id) => {
      await pause(2500);
      return id === "3" ? { bpm: null, key: null, beats: [] } : analysis(duration);
    },
    transcribeSong: async (id, model, language) => {
      const turn = ++transcribing;
      await pause(3000);
      if (turn !== transcribing) return null;
      const result = { ...example(), model, language: language ?? "pt" };
      lyrics.set(id, result);
      return result;
    },
    cancelTranscription: async () => {
      transcribing += 1;
    },
    saveLyrics: async (id, edited) => {
      const result = { ...edited, lines: edited.lines.filter((line) => line.text.trim()) };
      lyrics.set(id, result);
      return result;
    },
    closeSong: async () => {
      playing = false;
    },
    peaks: async (id) => {
      const length = Math.round((songs.find((item) => item.id === id)?.duration ?? 0) * 50);
      return Uint8Array.from({ length: length * 4 }, (_, i) => {
        const stem = Math.floor(i / length);
        const t = (i % length) / 50;
        const section = 0.55 + 0.45 * Math.sin(t / 14 + stem);
        const beat = stem === 1 ? Math.exp(-((t * 2) % 1) * 5) : 0.6 + 0.4 * Math.sin(t * (3 + stem));
        const rest = stem === 0 && t % 52 < 14 ? 0.03 : 1;
        return 230 * section * beat * rest * (0.7 + 0.3 * Math.abs(Math.sin(i * 12.9)));
      });
    },
    removeSong: async (id) => {
      songs = songs.filter((item) => item.id !== id);
    },
    play: async () => {
      if (position() >= duration) base = 0;
      rebase();
      playing = true;
    },
    pause: async () => {
      rebase();
      playing = false;
    },
    seek: async (to) => rebase(to),
    setMix: async (next) => {
      rebase();
      mix = next;
      if (mix.region && (base < mix.region.start || base >= mix.region.end)) rebase(mix.region.start);
    },
    saveMix: async (id, next) => void mixes.set(id, next),
    playerState: async () => {
      if (position() >= duration) playing = false;
      return { position: position(), duration, playing, underruns: 0, error: null };
    },
    jobs: async () => demoJobs,
    importSongs: async () => {},
    linkToolsReady: async () => toolsReady,
    installLinkTools: async () => {
      await pause(600);
      toolsReady = true;
    },
    resolveLink: async (link) => {
      await pause(400);
      if (!/youtu|spotify/.test(link)) throw "cole um link do YouTube ou do Spotify";
      const video = (id: string, title: string, channel: string, seconds: number) => ({
        id,
        title,
        channel,
        duration: seconds,
      });
      const searched = link.includes("spotify");
      const videos = [
        video("aaaaaaaaaaa", "Artista fictício - Canção de exemplo (Clipe oficial)", "Artista fictício", 214),
        video("bbbbbbbbbbb", "Canção de exemplo (letra) com um título muito comprido que não cabe", "Letras", 215),
        video("ccccccccccc", "Canção de exemplo (Ao vivo)", "Artista fictício", 262),
      ];
      return {
        song: { title: "Canção de exemplo", artist: "Artista fictício", duration: searched ? 213 : null },
        videos: searched ? videos : videos.slice(0, 1),
        searched,
      };
    },
    importVideo: async () => {},
    improveSong: async () => true,
    cancelJob: async () => {},
    models: async () => models,
    installModels: async (optional) => {
      await pause(3000);
      if (location.search.includes("sem-internet")) {
        models = models.map((model) => ({ ...model, installed: model.installed || model.name === "htdemucs" }));
        throw "não foi possível baixar o modelo: sem resposta do servidor, confira a internet";
      }
      models = models.map((model) => ({ ...model, installed: model.installed || !model.optional || optional.includes(model.name) }));
    },
    exportSong: async () => {},
    pickSongs: async () => [],
    pickTarget: async (name) => name,
    onJobs: () => () => {},
    onImported: () => () => {},
    onExportProgress: () => () => {},
    onModelsProgress: (listener) => {
      const timer = setInterval(() => listener(42), 1000);
      return () => clearInterval(timer);
    },
    onLyricsProgress: (listener) => {
      const timer = setInterval(() => listener({ installing: false, percent: 42 }), 1000);
      return () => clearInterval(timer);
    },
    onLinkToolsProgress: () => () => {},
    onDrop: () => () => {},
  };
}
