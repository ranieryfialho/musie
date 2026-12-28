import { ChevronDown, Minus, Plus } from "lucide-react";
import { type CSSProperties, type ReactNode, useEffect, useRef, useState } from "react";
import { clamp } from "./format";

interface RangeProps {
  label: string;
  value: number;
  min: number;
  max: number;
  reset: number;
  step?: number;
  /** Valor por extenso; sem ele, em porcentagem. */
  text?: string;
  onChange(value: number): void;
}

export function Slider({ label, value, min, max, reset, step = 0.01, text, onChange }: RangeProps) {
  return (
    <input
      type="range"
      aria-label={label}
      aria-valuetext={text}
      title={`${label}: ${text ?? `${Math.round(value * 100)}%`} (duplo clique restaura)`}
      min={min}
      max={max}
      step={step}
      value={value}
      style={{ "--fill": `${((value - min) / (max - min)) * 100}%` } as CSSProperties}
      onChange={(event) => onChange(Number(event.target.value))}
      onDoubleClick={() => onChange(reset)}
    />
  );
}

/** Botão giratório: arraste para cima ou para a direita para aumentar. */
export function PanKnob({ label, value, onChange }: { label: string; value: number; onChange(value: number): void }) {
  const drag = useRef<{ x: number; y: number; from: number } | null>(null);
  const percent = Math.round(Math.abs(value) * 100);
  const text = percent === 0 ? "centro" : `${percent}% ${value < 0 ? "esquerda" : "direita"}`;
  const set = (next: number) => onChange(clamp(Math.round(next * 100) / 100, -1, 1));
  return (
    <div className="knob">
      <div
        role="slider"
        tabIndex={0}
        aria-label={label}
        aria-valuemin={-100}
        aria-valuemax={100}
        aria-valuenow={Math.round(value * 100)}
        aria-valuetext={text}
        title={`${label}: ${text} (duplo clique restaura)`}
        style={{ rotate: `${value * 135}deg` }}
        onPointerDown={(event) => {
          if (event.button !== 0) return;
          event.currentTarget.setPointerCapture(event.pointerId);
          drag.current = { x: event.clientX, y: event.clientY, from: value };
        }}
        onPointerMove={(event) => {
          const start = drag.current;
          if (!start) return;
          const next = start.from + (event.clientX - start.x + start.y - event.clientY) / 80;
          set(Math.abs(next) < 0.06 ? 0 : next);
        }}
        onPointerUp={() => {
          drag.current = null;
        }}
        onPointerCancel={() => {
          drag.current = null;
        }}
        onDoubleClick={() => onChange(0)}
        onKeyDown={(event) => {
          if (event.key === "ArrowLeft" || event.key === "ArrowDown") set(value - 0.05);
          else if (event.key === "ArrowRight" || event.key === "ArrowUp") set(value + 0.05);
          else if (event.key === "Home") set(-1);
          else if (event.key === "End") set(1);
          else return;
          event.preventDefault();
        }}
      />
      <span aria-hidden>E</span>
      <span aria-hidden>D</span>
    </div>
  );
}

/** Botão que abre um painel logo abaixo (ou acima, com `up`). */
export function Menu(props: {
  title: string;
  label: ReactNode;
  className?: string;
  changed?: boolean;
  up?: boolean;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!open) return;
    const outside = (event: PointerEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      setOpen(false);
      button.current?.focus();
    };
    window.addEventListener("pointerdown", outside);
    window.addEventListener("keydown", escape);
    return () => {
      window.removeEventListener("pointerdown", outside);
      window.removeEventListener("keydown", escape);
    };
  }, [open]);
  return (
    <div className="menu" ref={root}>
      <button
        ref={button}
        type="button"
        className={`${props.className ?? "pill"} ${props.changed ? "changed" : ""}`}
        title={props.title}
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {props.label}
        {!props.up && <ChevronDown size={15} className="chevron" aria-hidden />}
      </button>
      {open && (
        <div className={`panel ${props.up ? "up" : ""}`} role="group" aria-label={props.title}>
          {props.children}
        </div>
      )}
    </div>
  );
}

export function StepPanel(props: {
  title: string;
  hint: string;
  name: string;
  value: string;
  changed: boolean;
  children?: ReactNode;
  onLess(): void;
  onMore(): void;
  onReset(): void;
}) {
  return (
    <div className="step-panel">
      <h2>{props.title}</h2>
      <p>{props.hint}</p>
      <div className="step-row">
        <button type="button" title={`Diminuir ${props.name}`} onClick={props.onLess}>
          <Minus size={24} strokeWidth={1.25} />
        </button>
        <output>{props.value}</output>
        <button type="button" title={`Aumentar ${props.name}`} onClick={props.onMore}>
          <Plus size={24} strokeWidth={1.25} />
        </button>
      </div>
      {props.children}
      <button type="button" className="text-button" disabled={!props.changed} onClick={props.onReset}>
        Restaurar
      </button>
    </div>
  );
}
