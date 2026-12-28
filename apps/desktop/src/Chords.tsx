import { type CSSProperties, useEffect, useMemo, useRef } from "react";
import type { Beat } from "./api";
import { time } from "./format";

/** Largura de uma batida, em pixels. */
const WIDTH = 64;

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

interface Props {
  beats: Beat[];
  /** Nomes dos acordes, já no tom atual: um na batida e um no meio dela, para cada batida. */
  names: string[];
  /** Recebe a função que acompanha a posição, chamada a cada quadro da tela. */
  follow: { current: ((seconds: number) => void) | null };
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
    const cells = strip.current?.querySelectorAll("button");
    let current: Element | undefined;
    follow.current = (seconds) => {
      if (!strip.current) return;
      const beat = beatAt(beats, seconds);
      strip.current.style.transform = `translateX(${-beat * WIDTH}px)`;
      const next = cells?.[Math.floor(beat + 0.001)];
      if (next === current) return;
      current?.removeAttribute("aria-current");
      next?.setAttribute("aria-current", "true");
      current = next;
    };
    follow.current(position.current);
    return () => {
      follow.current = null;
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
