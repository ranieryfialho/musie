import { useEffect, useRef } from "react";

function draw(canvas: HTMLCanvasElement, peaks: Uint8Array) {
  const { width, height } = canvas.getBoundingClientRect();
  const scale = window.devicePixelRatio || 1;
  canvas.width = Math.round(width * scale);
  canvas.height = Math.round(height * scale);
  // O desenho é fixo: sem esta opção, cada onda vira uma camada a mais para a placa de
  // vídeo juntar em todos os quadros.
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (!context || !peaks.length) return;
  context.fillStyle = getComputedStyle(canvas).color;
  // Uma coluna por pixel da tela, com uma linha fina onde há silêncio.
  for (let x = 0; x < canvas.width; x++) {
    const from = Math.floor((x / canvas.width) * peaks.length);
    const to = Math.max(from + 1, Math.floor(((x + 1) / canvas.width) * peaks.length));
    let peak = 0;
    for (let i = from; i < to; i++) peak = Math.max(peak, peaks[i] ?? 0);
    const size = Math.max(scale, (peak / 255) * canvas.height * 0.84);
    context.fillRect(x, (canvas.height - size) / 2, 1, size);
  }
}

export function Waveform({ peaks }: { peaks: Uint8Array }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const target = canvas.current;
    if (!target) return;
    const observer = new ResizeObserver(() => draw(target, peaks));
    observer.observe(target);
    return () => observer.disconnect();
  }, [peaks]);
  return <canvas ref={canvas} className="wave" />;
}
