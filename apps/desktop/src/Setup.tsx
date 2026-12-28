import { Check, Download } from "lucide-react";
import { useEffect, useState } from "react";
import { type ModelInfo, api } from "./api";
import { megabytes, message } from "./format";

const NAMES: Record<ModelInfo["name"], string> = {
  htdemucs: "Separação das faixas",
  beats: "Batidas e compassos",
  chords: "Acordes e tom",
  graphics: "Uso da placa de vídeo",
  "whisper-small": "Letra",
  "scnet-xl": "Separação em alta qualidade",
  "whisper-turbo": "Letra em alta qualidade",
};
const HINTS: Partial<Record<ModelInfo["name"], string>> = {
  "scnet-xl": "Voz e bateria mais limpas, mas bem mais lenta.",
  "whisper-turbo": "Erra menos palavras, mas bem mais lenta.",
};

const size = (models: ModelInfo[]) => models.reduce((total, { bytes }) => total + bytes, 0);

interface Props {
  models: ModelInfo[];
  /** Confere de novo o que já está instalado. */
  onChange(): Promise<void>;
  /** Ausente se não há nada para usar sem os modelos. */
  onSkip?: () => void;
}

/** Baixa de uma vez tudo o que o aplicativo precisa para funcionar sem internet. */
export function Setup({ models, onChange, onSkip }: Props) {
  const [optional, setOptional] = useState<ModelInfo["name"][]>([]);
  const [percent, setPercent] = useState(0);
  const [working, setWorking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => api.onModelsProgress(setPercent), []);

  const essential = models.filter((model) => !model.optional);
  const extra = models.filter((model) => model.optional && !model.installed);
  const pending = models.filter((model) => !model.installed && (!model.optional || optional.includes(model.name)));

  const install = async () => {
    setPercent(0);
    setWorking(true);
    setError(null);
    try {
      await api.installModels(optional);
    } catch (error) {
      setError(message(error));
    }
    await onChange();
    setWorking(false);
  };

  return (
    <main className="setup">
      <div className="setup-box">
        <h1>Preparar o musie</h1>
        <p>
          O musie funciona no seu computador, com modelos que ele baixa uma única vez. Depois disso, só os links do
          YouTube e do Spotify precisam de internet.
        </p>
        <ul>
          {essential.map(({ name, bytes, installed, card }) => (
            <li key={name}>
              <span>
                {NAMES[name]}
                {card && <small>{card}</small>}
              </span>
              {installed ? (
                <span className="installed">
                  <Check size={15} aria-hidden /> Instalado
                </span>
              ) : (
                <span className="muted">{megabytes(bytes)}</span>
              )}
            </li>
          ))}
        </ul>
        {extra.length > 0 && <p className="setup-optional">Opcionais, que também podem ser baixados depois:</p>}
        {extra.map(({ name, bytes }) => (
          <label key={name} className="setup-extra">
            <input
              type="checkbox"
              checked={optional.includes(name)}
              disabled={working}
              onChange={(event) =>
                setOptional(event.target.checked ? [...optional, name] : optional.filter((other) => other !== name))
              }
            />
            <span>
              <strong>
                {NAMES[name]} ({megabytes(bytes)})
              </strong>
              <small>{HINTS[name]}</small>
            </span>
          </label>
        ))}
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}
        {working ? (
          <div className="setup-progress">
            <progress value={percent} max={100} aria-label="Baixando os modelos" />
            <span className="muted">{percent}%</span>
          </div>
        ) : (
          <div className="setup-actions">
            {onSkip && (
              <button type="button" className="text-button" onClick={onSkip}>
                Agora não
              </button>
            )}
            <button type="button" className="primary" onClick={install}>
              <Download size={17} aria-hidden /> {error ? "Tentar de novo" : "Baixar"} ({megabytes(size(pending))})
            </button>
          </div>
        )}
      </div>
    </main>
  );
}
