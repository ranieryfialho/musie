import type { Stem } from "./api";

export const STEM_NAMES: Record<Stem, string> = {
  vocals: "Voz",
  drums: "Bateria",
  bass: "Baixo",
  other: "Outros",
};

export function time(seconds: number): string {
  const whole = Math.max(0, Math.floor(seconds));
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

export const signed = (value: number) => (value > 0 ? `+${value}` : String(value).replace("-", "−"));
export const speedLabel = (value: number) => `${value.toFixed(2).replace(".", ",")}×`;
export const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value));
export const message = (error: unknown) => (error instanceof Error ? error.message : String(error));
