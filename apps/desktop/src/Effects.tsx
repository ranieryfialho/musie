import { X } from "lucide-react";
import type { ReactNode } from "react";
import { type Effects as Values, NO_EFFECTS, STEMS, type Stem, type Track } from "./api";
import { Slider } from "./controls";
import { STEM_NAMES } from "./format";

const BANDS = [
  ["low", "Grave"],
  ["mid", "Médio"],
  ["high", "Agudo"],
] as const;

const percent = (value: number) => `${Math.round(value * 100)}%`;
const decibels = (value: number) => `${value > 0 ? "+" : ""}${value.toFixed(1).replace(".", ",").replace(",0", "")} dB`;

export const usesEffects = ({ effects }: Track) => Object.values(effects).some((effect) => effect.on);

interface Props {
  tracks: Track[];
  stem: Stem;
  onStem(stem: Stem): void;
  onChange(stem: Stem, effects: Values): void;
  onClose(): void;
}

/** Efeitos de uma faixa. Mexer em um controle já liga o efeito. */
export function Effects({ tracks, stem, onStem, onChange, onClose }: Props) {
  const effects = tracks.find((track) => track.stem === stem)?.effects ?? NO_EFFECTS;
  const set = <Name extends keyof Values>(name: Name, values: Partial<Values[Name]>) =>
    onChange(stem, { ...effects, [name]: { ...effects[name], on: true, ...values } });
  const section = (name: keyof Values, title: string, children: ReactNode) => (
    <section className={effects[name].on ? "" : "off"} aria-label={title}>
      <label className="switch">
        <strong>{title}</strong>
        <input
          type="checkbox"
          role="switch"
          checked={effects[name].on}
          onChange={(event) => set(name, { on: event.target.checked })}
        />
      </label>
      {children}
    </section>
  );
  const row = (label: string, title: string, text: string, slider: ReactNode) => (
    <div className="effect-row" key={title}>
      <span>{label}</span>
      {slider}
      <output>{text}</output>
    </div>
  );
  const amount = (name: "compressor" | "reverb" | "echo", title: string) =>
    row(
      "Intensidade",
      title,
      percent(effects[name].amount),
      <Slider
        label={`Intensidade do ${title}`}
        text={percent(effects[name].amount)}
        value={effects[name].amount}
        min={0}
        max={1}
        reset={NO_EFFECTS[name].amount}
        onChange={(amount) => set(name, { amount })}
      />,
    );

  return (
    <aside className="side effects" aria-label="Efeitos">
      <header>
        <h2>Efeitos</h2>
        <button type="button" className="icon-button" title="Fechar os efeitos" onClick={onClose}>
          <X size={18} />
        </button>
      </header>
      <div className="effect-tracks" role="group" aria-label="Faixa">
        {STEMS.map((other) => {
          const track = tracks.find((track) => track.stem === other);
          return (
            <button key={other} type="button" aria-pressed={other === stem} onClick={() => onStem(other)}>
              {STEM_NAMES[other]}
              {track && usesEffects(track) && <i title="Com efeitos ligados" />}
            </button>
          );
        })}
      </div>
      <div className="effect-list">
        {section(
          "equalizer",
          "Equalizador",
          BANDS.map(([band, label]) =>
            row(
              label,
              label,
              decibels(effects.equalizer[band]),
              <Slider
                label={label}
                text={decibels(effects.equalizer[band])}
                value={effects.equalizer[band]}
                min={-12}
                max={12}
                step={0.5}
                reset={0}
                onChange={(value) => set("equalizer", { [band]: value })}
              />,
            ),
          ),
        )}
        {section("compressor", "Compressor", amount("compressor", "compressor"))}
        {section(
          "echo",
          "Eco",
          <>
            {amount("echo", "eco")}
            {row(
              "Intervalo",
              "intervalo",
              `${Math.round(effects.echo.time * 1000)} ms`,
              <Slider
                label="Intervalo do eco"
                text={`${Math.round(effects.echo.time * 1000)} ms`}
                value={effects.echo.time}
                min={0.08}
                max={0.8}
                reset={NO_EFFECTS.echo.time}
                onChange={(time) => set("echo", { time })}
              />,
            )}
          </>,
        )}
        {section("reverb", "Reverb", amount("reverb", "reverb"))}
        <button
          type="button"
          className="text-button"
          disabled={JSON.stringify(effects) === JSON.stringify(NO_EFFECTS)}
          onClick={() => onChange(stem, NO_EFFECTS)}
        >
          Restaurar os efeitos
        </button>
      </div>
    </aside>
  );
}
