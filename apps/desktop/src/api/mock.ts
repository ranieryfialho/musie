import { type Analysis, type Api, type Job, type Lyrics, type Mix, type ModelInfo, type Playlist, type Song, NO_EFFECTS, STEMS } from "./types";

/** Dados fictícios para trabalhar na tela pelo navegador, sem o aplicativo. */
export function createMock(): Api {
  const song = (id: string, title: string, artist: string | null, duration: number): Song => ({
    id,
    title,
    artist,
    duration,
    model: id === "2" ? "scnet-xl" : "htdemucs",
    split: id === "1",
  });
  let songs = [
    song("1", "Maré de setembro", "Os Faróis", 214),
    song("2", "Ensaio de sábado", null, 187),
    song("3", "Volta pra casa", "Banda de Garagem", 305),
  ];
  const mixes = new Map<string, Mix>();
  const stems = (id: string) => STEMS.filter((stem) => id === "1" || (stem !== "guitar" && stem !== "piano"));
  const emptyMix = (id: string): Mix => ({
    tracks: stems(id).map((stem) => ({ stem, gain: 1, pan: 0, muted: false, solo: false, effects: NO_EFFECTS })),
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
      const passing = position % 16 === 15 ? ({ root: 0, quality: "dominant7" } as const) : chord;
      return { time: 0.6 + index * interval, downbeat: position >= 0 && position % 4 === 0, chord, offbeat: passing };
    });
    return { bpm: 112, key: { tonic: 5, minor: false }, beats };
  };
  let mix = emptyMix("1");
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
    { name: "htdemucs", bytes: 84_141_911, disk: null, installed, optional: false, card: null },
    { name: "beats", bytes: 8_451_101, disk: null, installed, optional: false, card: null },
    { name: "chords-cnn", bytes: 28_730_939, disk: null, installed, optional: false, card: null },
    { name: "whisper-small", bytes: 251_516_681, disk: null, installed, optional: false, card: null },
    { name: "graphics", bytes: 18_122_790, disk: null, installed: installed && !location.search.includes("placa-nova"), optional: false, card: "NVIDIA GeForce RTX 3060" },
    { name: "htdemucs-6s", bytes: 54_996_327, disk: null, installed, optional: true, card: null },
    { name: "scnet-xl", bytes: 214_000_000, disk: null, installed: false, optional: true, card: null },
    { name: "whisper-turbo", bytes: 1_087_361_337, disk: null, installed: false, optional: true, card: null },
    { name: "links", bytes: 84_500_000, disk: null, installed, optional: true, card: null },
  ];
  models = models.map((model) => ({ ...model, disk: model.installed ? model.bytes : null }));
  let cancelled = false;
  const setInstalled = (name: string, installed: boolean) => {
    models = models.map((model) => (model.name === name ? { ...model, installed, disk: installed ? model.bytes : null } : model));
  };
  const lyrics = new Map<string, Lyrics>();
  let transcribing = 0;
  const example = (): Lyrics => ({
    language: "pt",
    model: "whisper-small",
    lines: Array.from({ length: 30 }, (_, index) => ({
      start: 8 + index * 6,
      end: 13 + index * 6,
      text: [
        "Deixei a janela aberta",
        "Pra maré de setembro entrar",
        "O rádio toca baixinho uma canção que eu ainda não sei cantar",
        "E a rua inteira dança",
        "Quando o farol vem chamar",
      ][index % 5] ?? "",
    })),
  });
  if (!location.search.includes("sem-letra")) lyrics.set("1", example());
  if (location.search.includes("sem-musicas")) songs = [];
  let toolsReady = false;
  const item = (id: number, title: string, artist: string, duration: number, song: string | null = null) => ({ id, title, artist, duration, song });
  let playlists: Playlist[] = [
    {
      id: 2,
      name: "Repertório de sábado",
      items: [
        item(11, "Maré de setembro", "Os Faróis", 214, "1"),
        item(12, "Volta pra casa", "Banda de Garagem", 305, "3"),
        item(13, "Última estação", "Os Faróis", 241),
        item(14, "Céu de chumbo", "Clara e os Ventos", 198),
        item(15, "Trem das onze e meia", "Banda de Garagem", 187),
        item(16, "Devagar", "Clara e os Ventos", 263),
      ],
    },
    { id: 1, name: "Aulas de baixo", items: [item(1, "Ensaio de sábado", "", 187, "2")] },
  ];
  const pause = (milliseconds: number) => new Promise((done) => setTimeout(done, milliseconds));
  const demoJobs: Job[] = [
    { id: 1, title: "Última estação", status: "running", stage: "Separando as faixas", progress: 0.42, remaining: 380, model: "scnet-xl", split: false, song: null, error: null, item: { playlist: 2, id: 13 } },
    { id: 2, title: "Céu de chumbo", status: "queued", stage: "Na fila", progress: 0, remaining: null, model: "scnet-xl", split: false, song: null, error: null, item: { playlist: 2, id: 14 } },
    { id: 3, title: "Trem das onze e meia", status: "failed", stage: "Falhou", progress: 0, remaining: null, model: "scnet-xl", split: false, song: null, error: "esse vídeo não está disponível no seu país", item: { playlist: 2, id: 15 } },
  ];

  return {
    songs: async () => songs,
    openSong: async (id) => {
      const found = songs.find((item) => item.id === id);
      if (!found) throw "música não encontrada na biblioteca";
      mix = mixes.get(id) ?? emptyMix(id);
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
      return Uint8Array.from({ length: length * stems(id).length }, (_, i) => {
        const stem = STEMS.indexOf(stems(id)[Math.floor(i / length)] ?? "other");
        const t = (i % length) / 50;
        const noise = (seed: number) => Math.abs((Math.sin(seed * 127.1 + stem * 311.7) * 43758.5) % 1);
        // Partes de 17 s com intensidades diferentes, como verso e refrão.
        const section = [0.45, 0.6, 0.95, 0.55, 0.7, 1][Math.floor(t / 17) % 6] ?? 1;
        const beat = (t * 112) / 60;
        const shape = [
          t % 52 < 9 ? 0.03 : Math.sin(((t % 3.4) / 3.4) * Math.PI) * (0.4 + 0.6 * noise(Math.floor(t * 4))),
          Math.exp(-(beat % 1) * 4) * (Math.floor(beat) % 2 ? 1 : 0.7),
          (0.55 + 0.45 * noise(Math.floor(beat))) * Math.exp(-(beat % 1) * 0.9),
          t % 68 < 17 ? 0.02 : (0.5 + 0.5 * noise(Math.floor(beat * 2))) * Math.exp(-((beat * 2) % 1) * 1.4),
          t % 85 > 51 ? 0.02 : (0.4 + 0.5 * noise(Math.floor(beat / 4))) * Math.exp(-((beat / 4) % 1) * 1.1),
          0.45 + 0.4 * noise(Math.floor(beat / 2)),
        ][stem] ?? 0;
        return 240 * section * shape * (0.7 + 0.3 * noise(i));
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
      if (playing && position() >= duration) {
        rebase(duration);
        playing = false;
      }
      return { position: position(), duration, playing, underruns: 0, error: null };
    },
    jobs: async () => (location.search.includes("atualizar") ? [] : demoJobs),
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
      if (/list=|playlist|album/.test(link)) {
        const tracks = Array.from({ length: 24 }, (_, index) => ({
          source: `youtube:${index}`,
          title: `Música ${index + 1}`,
          artist: "Artista fictício",
          duration: 180 + index * 5,
        }));
        return { kind: "playlist" as const, name: "Playlist de exemplo", tracks, partial: false };
      }
      const searched = link.includes("spotify");
      const videos = [
        video("aaaaaaaaaaa", "Artista fictício - Canção de exemplo (Clipe oficial)", "Artista fictício", 214),
        video("bbbbbbbbbbb", "Canção de exemplo (letra) com um título muito comprido que não cabe", "Letras", 215),
        video("ccccccccccc", "Canção de exemplo (Ao vivo)", "Artista fictício", 262),
      ];
      return {
        kind: "song" as const,
        song: { title: "Canção de exemplo", artist: "Artista fictício", duration: searched ? 213 : null },
        videos: searched ? videos : videos.slice(0, 1),
        searched,
      };
    },
    importVideo: async () => {},
    playlists: async () => playlists,
    importPlaylist: async (name, tracks) => {
      const id = Date.now();
      playlists = [{ id, name, items: tracks.map((track, index) => ({ ...track, id: id + index + 1, song: null })) }, ...playlists];
      return id;
    },
    resumePlaylist: async () => {},
    pausePlaylist: async () => {},
    renamePlaylist: async (id, name) => {
      playlists = playlists.map((list) => (list.id === id ? { ...list, name } : list));
    },
    removePlaylist: async (id) => {
      playlists = playlists.filter((list) => list.id !== id);
    },
    removePlaylistItem: async (id) => {
      playlists = playlists.map((list) => ({ ...list, items: list.items.filter((item) => item.id !== id) }));
    },
    improveSong: async () => true,
    splitSong: async () => {},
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
    installModel: async (name) => {
      cancelled = false;
      await pause(3000);
      if (!cancelled) setInstalled(name, true);
      return !cancelled;
    },
    cancelModel: async () => {
      cancelled = true;
    },
    removeModel: async (name) => setInstalled(name, false),
    version: async () => ({ current: "0.3.0", updatable: true }),
    checkUpdate: async () => {
      await pause(300);
      return location.search.includes("atualizar") ? "0.4.0" : null;
    },
    installUpdate: async () => {
      await pause(4000);
      throw "não foi possível atualizar: sem resposta do servidor";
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
    onUpdateProgress: (listener) => {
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
