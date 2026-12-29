import {
  ArrowLeft,
  ArrowLeftToLine,
  ArrowRightToLine,
  Download,
  FastForward,
  Gauge,
  Guitar,
  KeyboardMusic,
  MessageSquareQuote,
  Music,
  Music2,
  Pause,
  Play,
  Repeat,
  Rewind,
  SlidersHorizontal,
  SkipBack,
  SkipForward,
  Volume2,
  X,
} from "lucide-react";
import { type CSSProperties, type PointerEvent, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  type Analysis,
  type ClickRate,
  type Job,
  type Lyrics as Words,
  type Metronome,
  type Mix,
  type Region,
  type Song,
  type Stem,
  type Track,
  api,
} from "./api";
import { Chords, type Follow } from "./Chords";
import { Lyrics } from "./Lyrics";
import { Menu, PanKnob, Slider, StepPanel } from "./controls";
import { Effects, usesEffects } from "./Effects";
import { ExportDialog } from "./ExportDialog";
import { STEM_NAMES, clamp, message, naming, signed, speedLabel, time } from "./format";
import { Waveform } from "./Waveform";

const SKIP = 5;
/** Intervalo entre as consultas ao player, em milissegundos. */
const ASK = 100;
const ASK_IN_BACKGROUND = 200;
/** Intervalo entre os passos do risco, em milissegundos: um a cada meio pixel, dentro destes limites. */
const STEP = [16, 50] as const;
const MIN_REGION = 0.5;
const RATES: [ClickRate, string][] = [
  ["half", "0,5×"],
  ["normal", "1×"],
  ["double", "2×"],
];
const SILENT_METRONOME: Metronome = { gain: 1, pan: 0, muted: true, solo: false, rate: "normal" };

interface Props {
  id: string;
  /** Só a barra de baixo, enquanto o usuário vê outra tela. */
  mini: boolean;
  /** Tarefa que está separando a guitarra e o teclado desta música. */
  splitting: Job | null;
  /** Começa a tocar assim que abrir. */
  autoplay: boolean;
  /** Vizinhas na playlist, se a música foi aberta por uma. */
  onPrevious?: () => void;
  onNext?: () => void;
  onBack(): void;
  onExpand(): void;
  onClose(): void;
  onError(error: unknown): void;
}

export function Player({ id, mini, splitting, autoplay, onPrevious, onNext, onBack, onExpand, onClose, onError }: Props) {
  const [song, setSong] = useState<Song | null>(null);
  const [mix, setMix] = useState<Mix | null>(null);
  const [peaks, setPeaks] = useState<Uint8Array | null>(null);
  const [analysis, setAnalysis] = useState<Analysis | null>(null);
  const [analysisError, setAnalysisError] = useState<string | null>(null);
  const [showChords, setShowChords] = useState(() => localStorage.getItem("acordes") === "sim");
  const [lyrics, setLyrics] = useState<Words | null>(null);
  const [showLyrics, setShowLyrics] = useState(false);
  /** Faixa com o painel de efeitos aberto. */
  const [effectsOf, setEffectsOf] = useState<Stem | null>(null);
  const [playing, setPlaying] = useState(false);
  const [exporting, setExporting] = useState<Stem | "mix" | null>(null);

  const startsPlaying = useRef(autoplay);
  useEffect(() => {
    let active = true;
    Promise.all([api.openSong(id), api.peaks(id)]).then(
      ([opened, data]) => {
        if (!active) return;
        setSong(opened.song);
        setMix(opened.mix);
        setPeaks(data);
        if (startsPlaying.current) api.play().catch(onError);
        setLyrics(opened.lyrics);
        setShowLyrics(opened.lyrics !== null && localStorage.getItem("letra") === "sim");
        if (opened.analysis) return setAnalysis(opened.analysis);
        api.analyzeSong(id).then(
          (result) => active && setAnalysis(result),
          (error) => active && setAnalysisError(message(error)),
        );
      },
      (error) => {
        if (!active) return;
        onError(error);
        onClose();
      },
    );
    return () => {
      active = false;
    };
  }, [id, onClose, onError]);

  const saved = useRef<Mix | null>(null);
  const change = useCallback(
    (update: (mix: Mix) => Mix) =>
      setMix((current) => {
        if (!current) return current;
        return update(current);
      }),
    [],
  );
  useEffect(() => {
    if (!mix) return;
    if (!saved.current) {
      saved.current = mix;
      return;
    }
    if (saved.current === mix) return;
    api.setMix(mix).catch(onError);
    const store = () => {
      saved.current = mix;
      api.saveMix(id, mix).catch(onError);
    };
    const timer = setTimeout(store, 400);
    return () => clearTimeout(timer);
  }, [id, mix, onError]);

  // Ao sair logo após um ajuste, salva o que ainda estava aguardando.
  const latest = useRef(mix);
  latest.current = mix;
  useEffect(
    () => () => {
      if (latest.current && saved.current && latest.current !== saved.current) {
        api.saveMix(id, latest.current).catch(onError);
      }
    },
    [id, onError],
  );

  const clock = useRef<HTMLSpanElement>(null);
  const progress = useRef<HTMLInputElement>(null);
  const playhead = useRef<HTMLDivElement>(null);
  const position = useRef(0);
  const followChords = useRef<Follow | null>(null);
  const followLyrics = useRef<((seconds: number) => void) | null>(null);
  /** `speed` é a velocidade em que a música toca, ou zero se está parada. */
  const show = useCallback((seconds: number, duration: number, speed = 0) => {
    position.current = seconds;
    followChords.current?.(seconds, speed);
    followLyrics.current?.(seconds);
    // Só mexe no que mudou de lugar na tela: redesenhar as faixas a cada quadro pesa muito.
    if (playhead.current) {
      const width = playhead.current.parentElement?.clientWidth ?? 0;
      const moved = `translateX(${Math.round((duration ? seconds / duration : 0) * width * 2) / 2}px)`;
      if (playhead.current.style.transform !== moved) playhead.current.style.transform = moved;
    }
    if (progress.current) {
      const shown = Math.round(seconds * 4) / 4;
      const fill = `${duration ? (shown / duration) * 100 : 0}%`;
      if (progress.current.style.getPropertyValue("--fill") !== fill) {
        progress.current.value = String(seconds);
        progress.current.style.setProperty("--fill", fill);
      }
    }
    const text = time(seconds);
    if (clock.current && clock.current.textContent !== text) clock.current.textContent = text;
  }, []);

  const duration = song?.duration ?? 0;
  const ready = song !== null;
  const next = useRef(onNext);
  next.current = onNext;
  const small = useRef(mini);
  small.current = mini;
  /** Última posição confirmada pelo player. Entre uma consulta e outra, a tela a estima. */
  const anchor = useRef({ position: 0, at: 0 });
  const seeks = useRef(0);
  const estimate = useCallback(() => {
    const { position: from, at } = anchor.current;
    const { speed = 1, region = null } = latest.current ?? {};
    let seconds = from + ((performance.now() - at) / 1000) * speed;
    if (region && from < region.end && seconds >= region.end) seconds += region.start - region.end;
    return Math.min(seconds, duration);
  }, [duration]);
  useEffect(() => {
    if (!ready) return;
    let stopped = false;
    let lastError: string | null = null;
    let wasPlaying = false;
    const ask = async () => {
      while (!stopped) {
        try {
          const before = seeks.current;
          const state = await api.playerState();
          if (stopped) return;
          setPlaying(state.playing);
          // Uma resposta pedida antes de um salto traria a posição antiga de volta.
          if (before === seeks.current) {
            const drift = state.position - estimate();
            // Diferenças pequenas entram aos poucos, para o movimento não tremer.
            const smooth = state.playing && wasPlaying && Math.abs(drift) < 0.06;
            anchor.current = { position: smooth ? state.position - drift * 0.8 : state.position, at: performance.now() };
            if (!state.playing || small.current) show(state.position, duration, 0);
          }
          const ended = wasPlaying && !state.playing && state.position >= duration - 0.5;
          wasPlaying = state.playing;
          if (ended && next.current) return next.current();
          if (state.error !== lastError) {
            lastError = state.error;
            if (state.error) onError(state.error);
          }
        } catch (error) {
          onError(error);
          return;
        }
        const wait = small.current || document.hidden ? ASK_IN_BACKGROUND : ASK;
        await new Promise((done) => setTimeout(done, wait));
      }
    };
    void ask();
    return () => {
      stopped = true;
    };
  }, [ready, duration, show, estimate, onError]);
  useEffect(() => {
    if (!playing || mini) return;
    let timer = 0;
    const move = () => {
      const speed = latest.current?.speed ?? 1;
      show(estimate(), duration, speed);
      const width = playhead.current?.parentElement?.clientWidth ?? 0;
      timer = window.setTimeout(move, clamp((500 * duration) / (width * speed || 1), ...STEP));
    };
    move();
    return () => clearTimeout(timer);
  }, [playing, mini, duration, show, estimate]);

  const seek = useCallback(
    (seconds: number) => {
      const target = clamp(seconds, 0, duration);
      seeks.current += 1;
      anchor.current = { position: target, at: performance.now() };
      show(target, duration);
      api
        .seek(target)
        .catch(onError)
        .finally(() => {
          seeks.current += 1;
        });
    },
    [duration, show, onError],
  );
  const toggle = useCallback(() => {
    (playing ? api.pause() : api.play()).catch(onError);
  }, [playing, onError]);

  const looping = Boolean(mix?.region);
  useEffect(() => {
    if (mini) return;
    const keys = (event: KeyboardEvent) => {
      if (document.querySelector("dialog[open]") || event.ctrlKey || event.metaKey || event.altKey) return;
      if (event.target instanceof Element && event.target.matches("textarea, select, input:not([type=range])")) return;
      const slider = event.target instanceof Element && event.target.matches("input, [role=slider]");
      if (event.code === "Space") toggle();
      else if (event.code === "ArrowLeft" && !slider) seek(position.current - SKIP);
      else if (event.code === "ArrowRight" && !slider) seek(position.current + SKIP);
      else if (event.code === "Home" && !slider) seek(0);
      else if (event.code === "End" && !slider && !looping) seek(duration);
      else return;
      event.preventDefault();
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, [mini, toggle, seek, duration, looping]);

  useEffect(() => localStorage.setItem("acordes", showChords ? "sim" : "não"), [showChords]);
  const semitones = mix?.semitones ?? 0;
  const names = useMemo(() => naming(analysis?.key ?? null, semitones), [analysis, semitones]);
  const chords = useMemo(
    () => analysis?.beats.flatMap((beat) => [names.chord(beat.chord), names.chord(beat.offbeat)]) ?? [],
    [analysis, names],
  );

  const elapsed = (
    <div className="progress-row">
      <span ref={clock} className="clock">
        {time(position.current)}
      </span>
      <input
        ref={progress}
        type="range"
        aria-label="Posição na música"
        min={0}
        max={duration}
        step={0.1}
        defaultValue={position.current}
        onChange={(event) => seek(Number(event.target.value))}
      />
      <span>{time(duration)}</span>
    </div>
  );
  const step = (direction: "previous" | "next") => {
    const action = direction === "next" ? onNext : onPrevious;
    const Icon = direction === "next" ? SkipForward : SkipBack;
    return (
      (onPrevious || onNext) && (
        <button
          type="button"
          className="icon-button bright"
          title={direction === "next" ? "Próxima da playlist" : "Anterior da playlist"}
          disabled={!action}
          onClick={action}
        >
          <Icon size={18} fill="currentColor" />
        </button>
      )
    );
  };

  if (mini) {
    return (
      <section className="mini" aria-label="Tocando agora">
        <button type="button" className="mini-song" title="Abrir o player" onClick={onExpand}>
          <span className="cover">
            <Music size={18} aria-hidden />
          </span>
          <span className="song-text">
            <strong>{song?.title ?? "Abrindo a música…"}</strong>
            <small>{song?.artist}</small>
          </span>
        </button>
        <div className="mini-buttons">
          {step("previous")}
          <button type="button" className="play" title={playing ? "Pausar" : "Tocar"} disabled={!ready} onClick={toggle}>
            {playing ? <Pause size={22} fill="currentColor" /> : <Play size={22} fill="currentColor" />}
          </button>
          {step("next")}
        </div>
        {elapsed}
        <button type="button" className="icon-button" title="Parar e fechar" onClick={onClose}>
          <X size={18} />
        </button>
      </section>
    );
  }
  if (!song || !mix || !peaks) return <main className="player loading">Abrindo a música…</main>;

  const setTrack = (stem: Stem, values: Partial<Track>) =>
    change((current) => ({
      ...current,
      tracks: current.tracks.map((track) => (track.stem === stem ? { ...track, ...values } : track)),
    }));
  const setRegion = (region: Region | null) => change((current) => ({ ...current, region }));
  const setMetronome = (values: Partial<Metronome>) =>
    change((current) => ({ ...current, metronome: { ...current.metronome, ...values } }));
  const setSpeed = (speed: number) => change((current) => ({ ...current, speed: clamp(speed, 0.5, 1.5) }));
  const bpm = analysis?.bpm ?? null;
  const percent = (seconds: number) => `${(seconds / duration) * 100}%`;
  const currentBpm = bpm && Math.round(bpm * mix.speed);
  /** Anda 1 BPM ou, sem o andamento, 0,05×. */
  const stepSpeed = (direction: number) => {
    if (!bpm || !currentBpm) return setSpeed(Math.round((mix.speed + direction * 0.05) * 100) / 100);
    const speed = (currentBpm + direction) / bpm;
    // De volta ao andamento original, toca sem nenhum processamento.
    setSpeed(Math.abs(speed - 1) * bpm < 0.5 ? 1 : speed);
  };
  const setTone = (semitones: number) =>
    change((current) => ({ ...current, semitones: clamp(semitones, -12, 12) }));
  const toggleRegion = () => {
    if (mix.region) return setRegion(null);
    const start = Math.min(position.current, Math.max(0, duration - 8));
    setRegion({ start, end: Math.min(duration, start + 8) });
  };

  const anySolo = mix.metronome.solo || mix.tracks.some((track) => track.solo);
  const slice = peaks.length / mix.tracks.length;

  const mixerChanged =
    mix.tracks.some((track) => track.gain !== 1 || track.pan !== 0 || track.muted || track.solo) ||
    mix.metronome.gain !== 1 ||
    mix.metronome.pan !== 0 ||
    !mix.metronome.muted ||
    mix.metronome.solo;
  const resetMixer = () =>
    change((current) => ({
      ...current,
      tracks: current.tracks.map((track) => ({ ...track, gain: 1, pan: 0, muted: false, solo: false })),
      metronome: { ...SILENT_METRONOME, rate: current.metronome.rate },
    }));
  const beats = analysis?.beats ?? [];
  const hasChords = beats.length > 1;
  /** Sem andamento reconhecido, as batidas são só divisões da faixa de acordes. */
  const hasBeats = hasChords && bpm !== null;

  return (
    <main className="player">
      <header className="player-header">
        <button type="button" className="icon-button" title="Voltar para a biblioteca sem parar a música" onClick={onBack}>
          <ArrowLeft size={20} />
        </button>
        <span className="cover">
          <Music size={18} aria-hidden />
        </span>
        <h1>{song.artist ? `${song.title} - ${song.artist}` : song.title}</h1>
        <Menu title="Baixar uma faixa" label={`${mix.tracks.length} faixas`}>
          <h2>Baixar uma faixa</h2>
          <ul className="download-list">
            {mix.tracks.map(({ stem }) => (
              <li key={stem}>
                <button
                  type="button"
                  title={`Baixar ${STEM_NAMES[stem].toLowerCase()}`}
                  onClick={() => setExporting(stem)}
                >
                  {STEM_NAMES[stem]} <Download size={16} aria-hidden />
                </button>
              </li>
            ))}
          </ul>
          {!song.split && (
            <div className="split">
              <button
                type="button"
                className="secondary"
                disabled={splitting !== null}
                onClick={() => api.splitSong(id).catch(onError)}
              >
                <Guitar size={16} aria-hidden />
                {splitting ? `Separando… ${Math.round(splitting.progress * 100)}%` : "Separar guitarra e teclado"}
              </button>
              <p>Guitarra e violão ficam em uma faixa; piano e teclado, em outra. Em algumas músicas o teclado continua quase todo em “outros”. A música para quando elas ficarem prontas.</p>
            </div>
          )}
        </Menu>
        <Menu
          title="Velocidade"
          changed={mix.speed !== 1}
          label={
            <>
              <Gauge size={18} aria-hidden /> {currentBpm ? `${currentBpm} BPM` : speedLabel(mix.speed)}
            </>
          }
        >
          <StepPanel
            title="Velocidade"
            hint={bpm ? `${speedLabel(mix.speed)} · original ${Math.round(bpm)} BPM` : "O tom não muda"}
            name="velocidade"
            value={currentBpm ? `${currentBpm} BPM` : speedLabel(mix.speed)}
            changed={mix.speed !== 1}
            onLess={() => stepSpeed(-1)}
            onMore={() => stepSpeed(1)}
            onReset={() => setSpeed(1)}
          >
            <div className="step-slider">
              <Slider label="Velocidade" value={mix.speed} min={0.5} max={1.5} reset={1} onChange={setSpeed} />
            </div>
          </StepPanel>
        </Menu>
        <Menu
          title="Tom"
          changed={mix.semitones !== 0}
          label={
            <>
              <Music2 size={17} aria-hidden /> {names.key ?? signed(mix.semitones)}
            </>
          }
        >
          <StepPanel
            title="Tom da música"
            hint={names.key ? `${signed(mix.semitones)} semitons · original ${naming(analysis?.key ?? null, 0).key}` : "Em semitons, sem mudar a bateria"}
            name="tom"
            value={names.key ?? signed(mix.semitones)}
            changed={mix.semitones !== 0}
            onLess={() => setTone(mix.semitones - 1)}
            onMore={() => setTone(mix.semitones + 1)}
            onReset={() => setTone(0)}
          />
        </Menu>
        <button type="button" className="outlined" onClick={() => setExporting("mix")}>
          <Download size={17} aria-hidden /> Exportar
        </button>
      </header>

      <div className="stage">
        <div className="tracks" style={{ "--lanes": mix.tracks.length + 1 } as CSSProperties}>
          <Ruler duration={duration} region={mix.region} onRegion={setRegion} onSeek={seek} />
          {mix.tracks.map((track, order) => {
            const name = STEM_NAMES[track.stem];
            const silent = track.muted || (anySolo && !track.solo);
            return (
              <section
                key={track.stem}
                className={`track ${silent ? "silent" : ""}`}
                style={{ "--stem": `var(--lane-${track.stem})`, "--row": order + 2 } as CSSProperties}
                aria-label={name}
              >
                <Strip name={name} track={track} onChange={(values) => setTrack(track.stem, values)}>
                  <button
                    type="button"
                    className={`effects-button ${usesEffects(track) ? "changed" : ""}`}
                    title={`Efeitos de ${name.toLowerCase()}`}
                    aria-pressed={effectsOf === track.stem}
                    onClick={() => setEffectsOf(effectsOf === track.stem ? null : track.stem)}
                  >
                    <SlidersHorizontal size={14} />
                  </button>
                </Strip>
                <Lane duration={duration} onSeek={seek}>
                  <Waveform peaks={peaks.subarray(order * slice, (order + 1) * slice)} />
                </Lane>
              </section>
            );
          })}
          <section
            className={`track ${mix.metronome.muted || (anySolo && !mix.metronome.solo) ? "silent" : ""}`}
            style={{ "--stem": "#a9a9a9", "--row": mix.tracks.length + 2 } as CSSProperties}
            aria-label="Metrônomo"
          >
            <Strip name="Metrônomo" track={mix.metronome} onChange={setMetronome} />
            <Lane duration={duration} onSeek={seek}>
              {hasBeats ? (
                <>
                  <svg className="beats" viewBox={`0 0 ${duration} 1`} preserveAspectRatio="none" aria-hidden>
                    <path d={beats.map((beat) => (beat.downbeat ? `M${beat.time} .2V.8` : `M${beat.time} .38V.62`)).join("")} />
                  </svg>
                  <div
                    className="rates"
                    role="group"
                    aria-label="Cliques por batida"
                    onPointerDown={(event) => event.stopPropagation()}
                  >
                    {RATES.map(([rate, label]) => (
                      <button
                        key={rate}
                        type="button"
                        aria-pressed={mix.metronome.rate === rate}
                        onClick={() => setMetronome({ rate })}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                </>
              ) : (
                <p className="lane-note" role="status">
                  {analysisError
                    ? `Não foi possível reconhecer as batidas: ${analysisError}`
                    : analysis
                      ? "Nenhuma batida regular nesta música"
                      : "Reconhecendo batidas e acordes…"}
                </p>
              )}
            </Lane>
          </section>
          <button
            type="button"
            className="text-button reset-mixer"
            title="Restaurar volumes, lados, mudos e solos"
            disabled={!mixerChanged}
            onClick={resetMixer}
          >
            Restaurar
          </button>
          <div className="overlay" aria-hidden>
            {mix.region && (
              <>
                <i className="shade" style={{ left: 0, width: percent(mix.region.start) }} />
                <i className="shade" style={{ left: percent(mix.region.end), right: 0 }} />
                <div
                  className="region"
                  style={{ left: percent(mix.region.start), width: percent(mix.region.end - mix.region.start) }}
                >
                  <span>
                    {time(mix.region.start)} – {time(mix.region.end)}
                  </span>
                </div>
              </>
            )}
            <div className="playhead" ref={playhead} />
          </div>
        </div>
        {showLyrics && (
          <Lyrics
            hidden={effectsOf !== null}
            id={id}
            lyrics={lyrics}
            onLyrics={setLyrics}
            follow={followLyrics}
            position={position}
            onSeek={seek}
          />
        )}
        {effectsOf && (
          <Effects
            tracks={mix.tracks}
            stem={effectsOf}
            onStem={setEffectsOf}
            onChange={(stem, effects) => setTrack(stem, { effects })}
            onClose={() => setEffectsOf(null)}
          />
        )}
      </div>

      {showChords && hasChords && (
        <Chords beats={beats} names={chords} follow={followChords} position={position} onSeek={seek} />
      )}

      <footer className="transport">
        <div className="transport-center">
          <div className="transport-buttons">
            {step("previous")}
            <Menu
              up
              className="icon-button"
              title="Volume geral"
              changed={mix.master !== 1}
              label={<Volume2 size={20} />}
            >
              <Slider
                label="Volume geral"
                value={mix.master}
                min={0}
                max={1}
                reset={1}
                onChange={(master) => change((current) => ({ ...current, master }))}
              />
            </Menu>
            <button type="button" className="icon-button bright" title="Ir para o começo" onClick={() => seek(0)}>
              <ArrowLeftToLine size={20} />
            </button>
            <button
              type="button"
              className="icon-button bright"
              title={`Voltar ${SKIP} segundos`}
              onClick={() => seek(position.current - SKIP)}
            >
              <Rewind size={21} fill="currentColor" />
            </button>
            <button type="button" className="play" title={playing ? "Pausar" : "Tocar"} onClick={toggle}>
              {playing ? <Pause size={26} fill="currentColor" /> : <Play size={26} fill="currentColor" />}
            </button>
            <button
              type="button"
              className="icon-button bright"
              title={`Avançar ${SKIP} segundos`}
              onClick={() => seek(position.current + SKIP)}
            >
              <FastForward size={21} fill="currentColor" />
            </button>
            <button
              type="button"
              className="icon-button bright"
              title={looping ? "Desligue a repetição para ir ao fim" : "Ir para o fim"}
              disabled={looping}
              onClick={() => seek(duration)}
            >
              <ArrowRightToLine size={20} />
            </button>
            <button
              type="button"
              className="icon-button"
              aria-pressed={mix.region !== null}
              title="Repetir um trecho"
              onClick={toggleRegion}
            >
              <Repeat size={19} />
            </button>
            {step("next")}
          </div>
          {elapsed}
        </div>
        <div className="transport-end">
          <button
            type="button"
            className={`pill ${effectsOf || mix.tracks.some(usesEffects) ? "changed" : ""}`}
            aria-pressed={effectsOf !== null}
            title="Mostrar os efeitos"
            onClick={() => setEffectsOf(effectsOf ? null : "vocals")}
          >
            <SlidersHorizontal size={16} aria-hidden /> Efeitos
          </button>
          <button
            type="button"
            className={`pill ${showLyrics ? "changed" : ""}`}
            aria-pressed={showLyrics}
            title="Mostrar a letra"
            onClick={() => {
              // Com os efeitos na frente, o botão traz a letra de volta.
              const show = !showLyrics || effectsOf !== null;
              setEffectsOf(null);
              setShowLyrics(show);
              localStorage.setItem("letra", show ? "sim" : "não");
            }}
          >
            <MessageSquareQuote size={17} aria-hidden /> Letra
          </button>
          <button
            type="button"
            className={`pill ${showChords && hasChords ? "changed" : ""}`}
            disabled={!hasChords}
            aria-pressed={showChords && hasChords}
            title={hasChords ? "Mostrar os acordes" : analysis ? "Acordes não reconhecidos" : "Reconhecendo os acordes"}
            onClick={() => setShowChords(!showChords)}
          >
            <KeyboardMusic size={18} aria-hidden /> Acordes
          </button>
        </div>
      </footer>

      {exporting && (
        <ExportDialog
          song={song}
          mix={mix}
          stem={exporting === "mix" ? null : exporting}
          onClose={() => setExporting(null)}
        />
      )}
    </main>
  );
}

type Levels = Pick<Track, "gain" | "pan" | "muted" | "solo">;

/** Mudo, solo, volume e lado de uma faixa. */
function Strip(props: {
  name: string;
  track: Levels;
  onChange(values: Partial<Levels>): void;
  children?: React.ReactNode;
}) {
  const { name, track, onChange } = props;
  return (
    <div className="controls">
      <div className="track-name">
        <button
          type="button"
          className="toggle mute"
          aria-pressed={track.muted}
          title="Mudo"
          onClick={() => onChange({ muted: !track.muted })}
        >
          M
        </button>
        <button
          type="button"
          className="toggle solo"
          aria-pressed={track.solo}
          title="Solo"
          onClick={() => onChange({ solo: !track.solo })}
        >
          S
        </button>
        <strong>{name}</strong>
        {props.children}
      </div>
      <Slider
        label={`Volume de ${name.toLowerCase()}`}
        value={track.gain}
        min={0}
        max={2}
        reset={1}
        onChange={(gain) => onChange({ gain })}
      />
      <PanKnob label={`Lado de ${name.toLowerCase()}`} value={track.pan} onChange={(pan) => onChange({ pan })} />
    </div>
  );
}

const secondsAt = (event: PointerEvent<HTMLElement>, duration: number) => {
  const box = event.currentTarget.getBoundingClientRect();
  return clamp((event.clientX - box.left) / box.width, 0, 1) * duration;
};

function Lane(props: { duration: number; onSeek(seconds: number): void; children: React.ReactNode }) {
  return (
    <div
      className="lane"
      onPointerDown={(event) => {
        if (event.button === 0) props.onSeek(secondsAt(event, props.duration));
      }}
    >
      {props.children}
    </div>
  );
}

/** Clicar reposiciona; arrastar marca o trecho repetido. */
function Ruler(props: {
  duration: number;
  region: Region | null;
  onRegion(region: Region | null): void;
  onSeek(seconds: number): void;
}) {
  const { duration, region } = props;
  const drag = useRef<{ x: number; anchor: number; moved: boolean } | null>(null);
  // Um traço por segundo; em músicas longas, mais espaçados.
  const step = [1, 2, 5, 10, 30].find((size) => duration / size <= 240) ?? 60;
  const ticks = Array.from({ length: Math.ceil(duration / step) }, (_, index) => index);
  const lines = (major: boolean) =>
    ticks
      .filter((index) => (index % 5 === 0) === major)
      .map((index) => `M${index * step} 0V1`)
      .join("");

  const down = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    const at = secondsAt(event, duration);
    const reach = (8 / event.currentTarget.clientWidth) * duration;
    // Perto de uma borda, ajusta o trecho existente em vez de criar outro.
    let anchor = at;
    if (region && Math.abs(at - region.start) < reach) anchor = region.end;
    else if (region && Math.abs(at - region.end) < reach) anchor = region.start;
    drag.current = { x: event.clientX, anchor, moved: false };
  };
  const move = (event: PointerEvent<HTMLDivElement>) => {
    const current = drag.current;
    if (!current) return;
    if (!current.moved && Math.abs(event.clientX - current.x) < 4) return;
    current.moved = true;
    const at = secondsAt(event, duration);
    const start = Math.min(at, current.anchor);
    const end = Math.max(at, current.anchor);
    if (end - start >= MIN_REGION) props.onRegion({ start, end });
  };
  const up = (event: PointerEvent<HTMLDivElement>) => {
    if (drag.current && !drag.current.moved) props.onSeek(secondsAt(event, duration));
    drag.current = null;
  };

  return (
    <div
      className="ruler"
      title="Arraste para marcar o trecho a repetir"
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={() => {
        drag.current = null;
      }}
    >
      <svg viewBox={`0 0 ${duration} 1`} preserveAspectRatio="none" aria-hidden>
        <path d={lines(false)} />
      </svg>
      <svg className="major" viewBox={`0 0 ${duration} 1`} preserveAspectRatio="none" aria-hidden>
        <path d={lines(true)} />
      </svg>
    </div>
  );
}
