import { type CSSProperties, useEffect, useMemo, useRef } from "react";
import type { Beat } from "./api";
import { time } from "./format";

/** Largura de uma batida, em pixels. */
const WIDTH = 64;
/** Diferença tolerada entre a faixa e a música, em segundos. Corrigir menos que isso faria tremer. */
const TOLERANCE = 0.04;

/** Recebe a posição na música e a velocidade em que ela toca, ou zero se está parada. */
export type Follow = (seconds: number, speed: number) => void;

/** Posição na música medida em batidas, com fração. */
function beatAt(beats: Beat[], seconds: number): number {
  const at = (index: number) => beats[index]?.time ?? 0;
  let low = 0;
  let high = beats.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (at(middle) <= seconds) low = middle + 1;
    else high = middle;
  }
  // Antes da primeira e depois da última, segue o intervalo vizinho.
  const index = Math.min(Math.max(low - 1, 0), beats.length - 2);
  const start = at(index);
  return index + (seconds - start) / (at(index + 1) - start);
}

/** O movimento da música inteira. O navegador o anima sozinho, na velocidade do monitor. */
function motion(strip: HTMLElement, beats: Beat[]): Animation {
  // Sobra no fim, para a faixa seguir andando depois da última batida.
  const end = (beats.at(-1)?.time ?? 0) + 60;
  const times = [0, ...beats.map((beat) => beat.time).filter((time) => time > 0), end];
  const frames = times.map((time) => ({
    offset: time / end,
    transform: `translateX(${-beatAt(beats, time) * WIDTH}px)`,
  }));
  const animation = strip.animate(frames, { duration: end * 1000, fill: "both" });
  animation.pause();
  return animation;
}

interface Props {
  beats: Beat[];
  /** Nomes dos acordes, já no tom atual: um na batida e um no meio dela, para cada batida. */
  names: string[];
  /** Recebe a função que acompanha a posição. */
  follow: { current: Follow | null };
  position: { current: number };
  onSeek(seconds: number): void;
}

/** Faixa de acordes que corre sob uma marca fixa. Clicar em um tempo leva até ele. */
export function Chords({ beats, names, follow, position, onSeek }: Props) {
  const strip = useRef<HTMLDivElement>(null);
  const bars = useMemo(() => {
    const starts = beats.flatMap((beat, index) => (index === 0 || beat.downbeat ? [index] : []));
    return starts.map((start, bar) => ({ start, end: starts[bar + 1] ?? beats.length }));
  }, [beats]);

  useEffect(() => {
    if (!strip.current) return;
    const cells = strip.current.querySelectorAll("button");
    const animation = motion(strip.current, beats);
    let current: Element | undefined;
    follow.current = (seconds, speed) => {
      const drift = seconds - Number(animation.currentTime) / 1000;
      if (speed ? Math.abs(drift) > TOLERANCE : drift) animation.currentTime = seconds * 1000;
      if (speed && animation.playbackRate !== speed) animation.playbackRate = speed;
      if (speed && animation.playState !== "running") animation.play();
      if (!speed && animation.playState === "running") animation.pause();
      // O destaque segue o que se vê na faixa, não a posição exata.
      const next = cells[Math.floor(beatAt(beats, Number(animation.currentTime) / 1000) + 0.001)];
      if (next === current) return;
      current?.removeAttribute("aria-current");
      next?.setAttribute("aria-current", "true");
      current = next;
    };
    follow.current(position.current, 0);
    return () => {
      follow.current = null;
      animation.cancel();
      current?.removeAttribute("aria-current");
    };
  }, [beats, follow, position]);

  return (
    <section className="chords" aria-label="Acordes" style={{ "--beat": `${WIDTH}px` } as CSSProperties}>
      <div className="chord-strip" ref={strip}>
        {bars.map(({ start, end }) => (
          <div className="bar" key={start}>
            {beats.slice(start, end).map((beat, offset) => {
              const index = start + offset;
              const name = names[index * 2];
              const offbeat = names[index * 2 + 1];
              const repeated = index > 0 && names[index * 2 - 1] === name;
              return (
                <button
                  key={index}
                  type="button"
                  tabIndex={-1}
                  title={`${name || "Sem acorde"}${offbeat === name ? "" : `, depois ${offbeat || "nenhum"},`} em ${time(beat.time)}`}
                  onClick={() => onSeek(beat.time)}
                >
                  {repeated ? <i /> : name || "–"}
                  {offbeat !== name && <span>{offbeat || "–"}</span>}
                </button>
              );
            })}
          </div>
        ))}
      </div>
      <div className="chord-marker" aria-hidden />
    </section>
  );
}
