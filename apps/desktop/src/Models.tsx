import { Download, Trash2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { type ModelInfo, api } from "./api";
import { MODEL_HINTS, MODEL_NAMES, megabytes, message } from "./format";

type Name = ModelInfo["name"];

interface Props {
  models: ModelInfo[];
  download: { name: Name; percent: number } | null;
  onInstall(name: Name): void;
  onCancel(): void;
  onRemove(name: Name): void;
  /** Há uma versão nova do aplicativo. */
  onUpdate(version: string): void;
}

/** Mostra o espaço que cada item baixado ocupa e permite excluir e baixar de novo. */
export function Models({ models, download, onInstall, onCancel, onRemove, onUpdate }: Props) {
  const [removing, setRemoving] = useState<Name | null>(null);
  const installed = models.filter((model) => model.installed);
  const available = models.filter((model) => !model.installed);
  const total = installed.reduce((sum, { disk }) => sum + (disk ?? 0), 0);

  const action = ({ name, installed }: ModelInfo) => {
    if (download?.name === name) {
      return (
        <>
          <span className="muted">{download.percent}%</span>
          <button type="button" className="icon-button" title="Cancelar o download" onClick={onCancel}>
            <X size={18} />
          </button>
        </>
      );
    }
    if (!installed) {
      return (
        <button type="button" className="secondary" disabled={download !== null} onClick={() => onInstall(name)}>
          <Download size={16} aria-hidden /> Baixar
        </button>
      );
    }
    if (removing === name) {
      return (
        <span className="confirm">
          <button
            type="button"
            className="danger"
            onClick={() => {
              setRemoving(null);
              onRemove(name);
            }}
          >
            Excluir
          </button>
          <button type="button" className="text-button" onClick={() => setRemoving(null)}>
            Manter
          </button>
        </span>
      );
    }
    return (
      <button
        type="button"
        className="icon-button"
        title={`Excluir: ${MODEL_NAMES[name]}`}
        disabled={download !== null}
        onClick={() => setRemoving(name)}
      >
        <Trash2 size={17} />
      </button>
    );
  };

  const list = (items: ModelInfo[]) => (
    <ul>
      {items.map((model) => (
        <li key={model.name}>
          <span className="song-text">
            <strong>{MODEL_NAMES[model.name]}</strong>
            <small>{[MODEL_HINTS[model.name], model.name === "links" ? "yt-dlp e Deno" : (model.card ?? model.name)].join(" · ")}</small>
            {download?.name === model.name && (
              <progress value={download.percent} max={100} aria-label={`Baixando: ${MODEL_NAMES[model.name]}`} />
            )}
          </span>
          <span className="muted">{megabytes(model.disk ?? model.bytes)}</span>
          {action(model)}
        </li>
      ))}
    </ul>
  );

  return (
    <main className="library models">
      <h1>Downloads</h1>
      <p>Você pode excluir um item para liberar espaço. Se ele fizer falta depois, o musie baixa de novo.</p>
      <h2>
        Baixados <span className="muted">{megabytes(total)}</span>
      </h2>
      {installed.length > 0 ? list(installed) : <p>Nada baixado.</p>}
      {available.length > 0 && (
        <>
          <h2>Disponíveis para baixar</h2>
          {list(available)}
        </>
      )}
      <About onUpdate={onUpdate} />
    </main>
  );
}

/** Versão do aplicativo e busca por uma mais nova. */
function About({ onUpdate }: { onUpdate(version: string): void }) {
  const [version, setVersion] = useState<{ current: string; updatable: boolean } | null>(null);
  const [state, setState] = useState<string | null>(null);
  useEffect(() => void api.version().then(setVersion, () => {}), []);
  if (!version) return null;
  const check = async () => {
    setState("Procurando…");
    try {
      const found = await api.checkUpdate();
      if (found) onUpdate(found);
      setState(found ? null : "Você já tem a versão mais nova.");
    } catch (error) {
      setState(message(error));
    }
  };
  return (
    <footer className="about muted">
      <span>musie {version.current}</span>
      {version.updatable && (
        <button type="button" className="text-button" disabled={state === "Procurando…"} onClick={check}>
          Procurar atualização
        </button>
      )}
      <span role="status">{state}</span>
    </footer>
  );
}
