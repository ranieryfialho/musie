import { useEffect, useRef, useState } from "react";
import { type Mix, type Song, type Stem, api } from "./api";
import { usesEffects } from "./Effects";
import { STEM_NAMES, message, signed, speedLabel } from "./format";

interface Props {
  song: Song;
  mix: Mix;
  stem: Stem | null;
  onClose(): void;
}

type Phase = { kind: "ready" } | { kind: "working"; percent: number } | { kind: "done"; path: string };

export function ExportDialog({ song, mix, stem, onClose }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [phase, setPhase] = useState<Phase>({ kind: "ready" });
  const [error, setError] = useState<string | null>(null);
  const [apply, setApply] = useState(false);
  const [effects, setEffects] = useState(true);
  const hasEffects = mix.tracks.some((track) => track.stem === stem && usesEffects(track));
  const changed = mix.speed !== 1 || mix.semitones !== 0;
  const what = stem ? STEM_NAMES[stem].toLowerCase() : "mix";

  useEffect(() => dialog.current?.showModal(), []);
  useEffect(
    () =>
      api.onExportProgress((percent) =>
        setPhase((current) => (current.kind === "working" ? { kind: "working", percent } : current)),
      ),
    [],
  );

  const start = async () => {
    setError(null);
    try {
      const name = `${song.title} - ${what}`.replace(/[/\\:*?"<>|]/g, "_");
      const target = await api.pickTarget(`${name}.mp3`);
      if (!target) return;
      const path = /\.(mp3|wav)$/i.test(target) ? target : `${target}.mp3`;
      setPhase({ kind: "working", percent: 0 });
      await api.exportSong(song.id, mix, { stem, apply_changes: apply, apply_effects: effects }, path);
      setPhase({ kind: "done", path });
    } catch (failure) {
      setPhase({ kind: "ready" });
      setError(message(failure));
    }
  };

  return (
    <dialog
      ref={dialog}
      onClose={onClose}
      onCancel={(event) => {
        if (phase.kind === "working") event.preventDefault();
      }}
    >
      <h2>{stem ? `Baixar ${what}` : "Exportar a mixagem"}</h2>
      {phase.kind === "done" ? (
        <p>
          Salvo em <code>{phase.path}</code>
        </p>
      ) : (
        <>
          <p>
            {stem
              ? "Salva só esta faixa, em MP3 ou WAV."
              : "Salva a música como você está ouvindo: volumes, mudos, efeitos, velocidade e tom."}
          </p>
          {hasEffects && (
            <label className="check">
              <input type="checkbox" checked={effects} onChange={(event) => setEffects(event.target.checked)} />
              Manter os efeitos desta faixa
            </label>
          )}
          {stem && changed && (
            <label className="check">
              <input type="checkbox" checked={apply} onChange={(event) => setApply(event.target.checked)} />
              Aplicar velocidade {speedLabel(mix.speed)} e tom {signed(mix.semitones)}
            </label>
          )}
        </>
      )}
      {phase.kind === "working" && <progress value={phase.percent} max={100} aria-label="Exportando" />}
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      <div className="dialog-actions">
        {phase.kind === "done" ? (
          <button type="button" className="primary" onClick={() => dialog.current?.close()}>
            Concluir
          </button>
        ) : (
          <>
            <button
              type="button"
              className="text-button"
              disabled={phase.kind === "working"}
              onClick={() => dialog.current?.close()}
            >
              Cancelar
            </button>
            <button type="button" className="primary" disabled={phase.kind === "working"} onClick={start}>
              {phase.kind === "working" ? `Salvando ${phase.percent}%` : "Escolher onde salvar"}
            </button>
          </>
        )}
      </div>
    </dialog>
  );
}
