import {
  ArrowLeft,
  Download,
  Drum,
  Guitar,
  type LucideIcon,
  Mic,
  Minus,
  Music2,
  Pause,
  Play,
  Plus,
  Repeat,
  RotateCcw,
  SkipBack,
  Undo2,
  Volume2,
} from "lucide-react";
import { type CSSProperties, type PointerEvent, useCallback, useEffect, useRef, useState } from "react";
import { type Mix, type Region, type Song, type Stem, STEMS, type Track, api } from "./api";
import { ExportDialog } from "./ExportDialog";
import { STEM_NAMES, clamp, signed, speedLabel, time } from "./format";
import { Waveform } from "./Waveform";

const ICONS: Record<Stem, LucideIcon> = { vocals: Mic, drums: Drum, bass: Guitar, other: Music2 };
const MIN_REGION = 0.5;

interface Props {
  id: string;
  onBack(): void;
  onError(error: unknown): void;
}

export function Player({ id, onBack, onError }: Props) {
  const [song, setSong] = useState<Song | null>(null);
  const [mix, setMix] = useState<Mix | null>(null);
  const [peaks, setPeaks] = useState<Uint8Array | null>(null);
  const [playing, setPlaying] = useState(false);
  const [exporting, setExporting] = useState<Stem | "mix" | null>(null);

  useEffect(() => {
    let active = true;
    Promise.all([api.openSong(id), api.peaks(id)]).then(
      ([opened, data]) => {
        if (!active) return;
        setSong(opened.song);
        setMix(opened.mix);
        setPeaks(data);
      },
      (error) => {
        if (!active) return;
        onError(error);
        onBack();
      },
    );
    return () => {
      active = false;
    };
  }, [id, onBack, onError]);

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

  const timeline = useRef<HTMLDivElement>(null);
  const clock = useRef<HTMLSpanElement>(null);
  const position = useRef(0);
  const show = useCallback((seconds: number, duration: number) => {
    position.current = seconds;
    timeline.current?.style.setProperty("--played", String(duration ? seconds / duration : 0));
    const text = time(seconds);
    if (clock.current && clock.current.textContent !== text) clock.current.textContent = text;
  }, []);

  const duration = song?.duration ?? 0;
  const ready = song !== null;
  useEffect(() => {
    if (!ready) return;
    let stopped = false;
    let lastError: string | null = null;
    const tick = async () => {
      while (!stopped) {
        try {
          const state = await api.playerState();
          if (stopped) return;
          setPlaying(state.playing);
          show(state.position, duration);
          if (state.error !== lastError) {
            lastError = state.error;
            if (state.error) onError(state.error);
          }
        } catch (error) {
          onError(error);
          return;
        }
        await new Promise(requestAnimationFrame);
      }
    };
    void tick();
    return () => {
      stopped = true;
    };
  }, [ready, duration, show, onError]);

  const seek = useCallback(
    (seconds: number) => {
      const target = clamp(seconds, 0, duration);
      show(target, duration);
      api.seek(target).catch(onError);
    },
    [duration, show, onError],
  );
  const toggle = useCallback(() => {
    (playing ? api.pause() : api.play()).catch(onError);
  }, [playing, onError]);

  useEffect(() => {
    const keys = (event: KeyboardEvent) => {
      if (exporting || event.ctrlKey || event.metaKey || event.altKey) return;
      const slider = event.target instanceof HTMLInputElement;
      if (event.code === "Space") toggle();
      else if (event.code === "ArrowLeft" && !slider) seek(position.current - 5);
      else if (event.code === "ArrowRight" && !slider) seek(position.current + 5);
      else return;
      event.preventDefault();
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, [toggle, seek, exporting]);

  if (!song || !mix || !peaks) return <main className="player loading">Abrindo a música…</main>;

  const setTrack = (stem: Stem, values: Partial<Track>) =>
    change((current) => ({
      ...current,
      tracks: current.tracks.map((track) => (track.stem === stem ? { ...track, ...values } : track)),
    }));
  const setRegion = (region: Region | null) => change((current) => ({ ...current, region }));
  const setSpeed = (speed: number) =>
    change((current) => ({ ...current, speed: clamp(Math.round(speed * 100) / 100, 0.5, 1.5) }));
  const setTone = (semitones: number) =>
    change((current) => ({ ...current, semitones: clamp(semitones, -12, 12) }));
  const toggleRegion = () => {
    if (mix.region) return setRegion(null);
    const start = Math.min(position.current, Math.max(0, duration - 8));
    setRegion({ start, end: Math.min(duration, start + 8) });
  };

  const anySolo = mix.tracks.some((track) => track.solo);
  const slice = peaks.length / STEMS.length;

  return (
    <main className="player">
      <header className="player-header">
        <button type="button" className="icon-button" title="Voltar para a biblioteca" onClick={onBack}>
          <ArrowLeft size={20} />
        </button>
        <div className="player-title">
          <h1>{song.title}</h1>
          <p>{song.artist ?? "Artista desconhecido"}</p>
        </div>
        <button type="button" className="secondary" onClick={() => setExporting("mix")}>
          <Download size={16} aria-hidden /> Exportar
        </button>
      </header>

      <div className="tracks" ref={timeline}>
        <div className="corner">
          <button
            type="button"
            className="text-button"
            onClick={() =>
              change((current) => ({
                ...current,
                tracks: current.tracks.map((track) => ({
                  ...track,
                  gain: 1,
                  pan: 0,
                  muted: false,
                  solo: false,
                })),
              }))
            }
          >
            <Undo2 size={14} aria-hidden /> Restaurar mixer
          </button>
        </div>
        <Ruler duration={duration} region={mix.region} onRegion={setRegion} onSeek={seek} />
        {mix.tracks.map((track, order) => {
          const Icon = ICONS[track.stem];
          const index = STEMS.indexOf(track.stem);
          const silent = track.muted || (anySolo && !track.solo);
          return (
            <section
              key={track.stem}
              className={`track ${silent ? "silent" : ""}`}
              style={{ "--stem": `var(--${track.stem})`, "--row": order + 2 } as CSSProperties}
              aria-label={STEM_NAMES[track.stem]}
            >
              <div className="controls">
                <div className="controls-row">
                  <Icon size={18} className="stem-icon" aria-hidden />
                  <strong>{STEM_NAMES[track.stem]}</strong>
                  <button
                    type="button"
                    className="toggle mute"
                    aria-pressed={track.muted}
                    title="Mudo"
                    onClick={() => setTrack(track.stem, { muted: !track.muted })}
                  >
                    M
                  </button>
                  <button
                    type="button"
                    className="toggle solo"
                    aria-pressed={track.solo}
                    title="Solo"
                    onClick={() => setTrack(track.stem, { solo: !track.solo })}
                  >
                    S
                  </button>
                  <button
                    type="button"
                    className="icon-button small"
                    title={`Baixar ${STEM_NAMES[track.stem].toLowerCase()}`}
                    onClick={() => setExporting(track.stem)}
                  >
                    <Download size={15} />
                  </button>
                </div>
                <div className="controls-row">
                  <Slider
                    label={`Volume de ${STEM_NAMES[track.stem].toLowerCase()}`}
                    value={track.gain}
                    min={0}
                    max={2}
                    reset={1}
                    onChange={(gain) => setTrack(track.stem, { gain })}
                  />
                  <output>{Math.round(track.gain * 100)}%</output>
                  <span className="side" aria-hidden>E</span>
                  <Slider
                    className="pan"
                    label={`Lado de ${STEM_NAMES[track.stem].toLowerCase()}`}
                    value={track.pan}
                    min={-1}
                    max={1}
                    reset={0}
                    onChange={(pan) => setTrack(track.stem, { pan: Math.abs(pan) < 0.06 ? 0 : pan })}
                  />
                  <span className="side" aria-hidden>D</span>
                </div>
              </div>
              <Lane duration={duration} onSeek={seek}>
                <Waveform peaks={peaks.subarray(index * slice, (index + 1) * slice)} />
              </Lane>
            </section>
          );
        })}
        <div className="overlay" aria-hidden>
          {mix.region && (
            <div
              className="region"
              style={{
                left: `${(mix.region.start / duration) * 100}%`,
                width: `${((mix.region.end - mix.region.start) / duration) * 100}%`,
              }}
            />
          )}
          <div className="playhead" />
        </div>
      </div>

      <footer className="transport">
        <div className="transport-side">
          <Stepper
            label="Velocidade"
            value={speedLabel(mix.speed)}
            changed={mix.speed !== 1}
            onLess={() => setSpeed(mix.speed - 0.05)}
            onMore={() => setSpeed(mix.speed + 0.05)}
            onReset={() => setSpeed(1)}
          />
          <Stepper
            label="Tom"
            value={signed(mix.semitones)}
            changed={mix.semitones !== 0}
            onLess={() => setTone(mix.semitones - 1)}
            onMore={() => setTone(mix.semitones + 1)}
            onReset={() => setTone(0)}
          />
        </div>
        <div className="transport-center">
          <button
            type="button"
            className="icon-button"
            title="Voltar ao início"
            onClick={() => seek(mix.region?.start ?? 0)}
          >
            <SkipBack size={20} />
          </button>
          <button type="button" className="play" title={playing ? "Pausar" : "Tocar"} onClick={toggle}>
            {playing ? <Pause size={24} fill="currentColor" /> : <Play size={24} fill="currentColor" />}
          </button>
          <button
            type="button"
            className="icon-button"
            aria-pressed={mix.region !== null}
            title="Repetir um trecho"
            onClick={toggleRegion}
          >
            <Repeat size={20} />
          </button>
        </div>
        <div className="transport-side end">
          <span className="clock">
            <span ref={clock}>0:00</span> / {time(duration)}
          </span>
          <Volume2 size={18} aria-hidden />
          <Slider
            label="Volume geral"
            value={mix.master}
            min={0}
            max={1}
            reset={1}
            onChange={(master) => change((current) => ({ ...current, master }))}
          />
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

function Slider(props: {
  label: string;
  value: number;
  min: number;
  max: number;
  reset: number;
  className?: string;
  onChange(value: number): void;
}) {
  const { label, value, min, max } = props;
  return (
    <input
      type="range"
      className={props.className}
      aria-label={label}
      title={`${label} (duplo clique restaura)`}
      min={min}
      max={max}
      step={0.01}
      value={value}
      style={{ "--fill": `${((value - min) / (max - min)) * 100}%` } as CSSProperties}
      onChange={(event) => props.onChange(Number(event.target.value))}
      onDoubleClick={() => props.onChange(props.reset)}
    />
  );
}

function Stepper(props: {
  label: string;
  value: string;
  changed: boolean;
  onLess(): void;
  onMore(): void;
  onReset(): void;
}) {
  const name = props.label.toLowerCase();
  return (
    <div className="stepper" role="group" aria-label={props.label}>
      <span className="stepper-label">
        {props.label}
        {props.changed && (
          <button type="button" title={`Restaurar ${name}`} onClick={props.onReset}>
            <RotateCcw size={11} />
          </button>
        )}
      </span>
      <div>
        <button type="button" className="icon-button small" title={`Diminuir ${name}`} onClick={props.onLess}>
          <Minus size={15} />
        </button>
        <output className={props.changed ? "changed" : ""}>{props.value}</output>
        <button type="button" className="icon-button small" title={`Aumentar ${name}`} onClick={props.onMore}>
          <Plus size={15} />
        </button>
      </div>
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
  const step = [5, 10, 15, 30, 60, 120, 300].find((size) => duration / size <= 12) ?? 600;
  const marks = Array.from({ length: Math.ceil(duration / step) }, (_, i) => i * step);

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
      {marks.map((mark) => (
        <span key={mark} style={{ left: `${(mark / duration) * 100}%` }}>
          {time(mark)}
        </span>
      ))}
    </div>
  );
}
