import { useEffect, useState } from "react";
import { api } from "./api";
import { message } from "./format";

interface Props {
  version: string;
  /** Há músicas na fila, que seriam interrompidas. */
  busy: boolean;
  onClose(): void;
}

/** Oferece a versão nova. Nada é baixado sem o usuário pedir. */
export function UpdateNotice({ version, busy, onClose }: Props) {
  const [percent, setPercent] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => api.onUpdateProgress((percent) => setPercent((current) => current && percent)), []);
  const install = async () => {
    setError(null);
    setPercent(1);
    try {
      await api.installUpdate();
    } catch (error) {
      setError(message(error));
      setPercent(null);
    }
  };
  if (percent !== null) {
    return (
      <div className="notice update" role="status">
        <span>
          {percent < 100 ? `Baixando o musie ${version}… ${percent}%` : `Instalando o musie ${version}. Ele abre de novo sozinho.`}
        </span>
        <progress value={percent} max={100} aria-label="Baixando a atualização" />
      </div>
    );
  }
  return (
    <div className="notice update" role="status">
      <span>
        {error ?? (busy ? `O musie ${version} está disponível. Atualize quando a separação terminar.` : `O musie ${version} está disponível.`)}
      </span>
      <button type="button" className="text-button" onClick={onClose}>
        Depois
      </button>
      <button type="button" className="primary" disabled={busy} onClick={install}>
        {error ? "Tentar de novo" : "Atualizar"}
      </button>
    </div>
  );
}
