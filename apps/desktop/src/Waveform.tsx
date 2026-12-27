import { useEffect, useRef } from "react";

const BAR = 2;
const GAP = 1;

function draw(canvas: HTMLCanvasElement, peaks: Uint8Array) {
  const { width, height } = canvas.getBoundingClientRect();
  const scale = window.devicePixelRatio || 1;
  canvas.width = Math.round(width * scale);
  canvas.height = Math.round(height * scale);
  const context = canvas.getContext("2d");
  if (!context || !peaks.length) return;
  context.scale(scale, scale);
  context.fillStyle = getComputedStyle(canvas).color;
  const bars = Math.floor(width / (BAR + GAP));
  for (let bar = 0; bar < bars; bar++) {
    const from = Math.floor((bar / bars) * peaks.length);
    const to = Math.max(from + 1, Math.floor(((bar + 1) / bars) * peaks.length));
    let peak = 0;
    for (let i = from; i < to; i++) peak = Math.max(peak, peaks[i] ?? 0);
    const size = Math.max(1.5, (peak / 255) * (height - 6));
    context.fillRect(bar * (BAR + GAP), (height - size) / 2, BAR, size);
  }
}

/** A parte já tocada é um segundo desenho, revelado pela variável CSS --played. */
export function Waveform({ peaks }: { peaks: Uint8Array }) {
  const rest = useRef<HTMLCanvasElement>(null);
  const played = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvases = [rest.current, played.current].filter((canvas) => canvas !== null);
    const observer = new ResizeObserver(() => canvases.forEach((canvas) => draw(canvas, peaks)));
    if (canvases[0]) observer.observe(canvases[0]);
    return () => observer.disconnect();
  }, [peaks]);
  return (
    <>
      <canvas ref={rest} className="wave wave-rest" />
      <canvas ref={played} className="wave wave-played" />
    </>
  );
}
