import { Link, Music, Plus, Search, Sparkles, Trash2, X } from "lucide-react";
import { useState } from "react";
import type { Job, Model, Song } from "./api";
import { Menu } from "./controls";
import { left, time } from "./format";

/** Andamento da instalação do modelo. */
export interface Setup {
  percent: number;
  error: string | null;
}

interface Props {
  songs: Song[] | null;
  jobs: Job[];
  modelReady: boolean;
  setup: Setup;
  onInstallModel(): void;
  onOpen(id: string): void;
  onImport(): void;
  onLink(): void;
  model: Model;
  onModel(model: Model): void;
  onImprove(song: Song): void;
  onCancel(id: number): void;
  onRemove(id: string): void;
}

const QUALITIES: { model: Model; name: string; hint: string }[] = [
  { model: "htdemucs", name: "Rápida", hint: "Leva menos que a duração da música na maioria dos computadores." },
  {
    model: "scnet-xl",
    name: "Alta",
    hint: "Voz e bateria bem mais limpas. Demora umas cinco vezes mais e usa 3 GB de memória. Baixa 214 MB na primeira vez.",
  },
];

const plain = (text: string) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

export function Library(props: Props) {
  const { songs, jobs, modelReady } = props;
  const [query, setQuery] = useState("");
  const [removing, setRemoving] = useState<string | null>(null);
  const shown = songs?.filter((song) => plain(`${song.title} ${song.artist ?? ""}`).includes(plain(query)));

  return (
    <main className="library">
      <header className="library-header">
        <h1>Biblioteca</h1>
        <label className="search">
          <Search size={16} aria-hidden />
          <input
            type="search"
            placeholder="Buscar música ou artista"
            aria-label="Buscar música ou artista"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
        </label>
        <Menu
          title="Qualidade da separação"
          className="pill quality"
          label={
            <>
              <Sparkles size={16} aria-hidden /> {QUALITIES.find(({ model }) => model === props.model)?.name}
            </>
          }
        >
          <h2>Qualidade da separação</h2>
          <div className="qualities" role="radiogroup" aria-label="Qualidade da separação">
            {QUALITIES.map(({ model, name, hint }) => (
              <label key={model}>
                <input
                  type="radio"
                  name="qualidade"
                  checked={props.model === model}
                  onChange={() => props.onModel(model)}
                />
                <span>
                  <strong>{name}</strong>
                  <small>{hint}</small>
                </span>
              </label>
            ))}
          </div>
        </Menu>
        <button type="button" className="secondary" onClick={props.onLink} disabled={!modelReady}>
          <Link size={16} aria-hidden /> Colar link
        </button>
        <button type="button" className="primary" onClick={props.onImport} disabled={!modelReady}>
          <Plus size={18} aria-hidden /> Adicionar
        </button>
      </header>

      {!modelReady && (
        <section className="setup">
          <div>
            <h2>{props.setup.error ? "O modelo não foi instalado" : "Preparando o musie"}</h2>
            {props.setup.error ? (
              <p className="error" role="alert">
                {props.setup.error}
              </p>
            ) : (
              <>
                <p>Baixando o modelo que separa as faixas (84 MB). Isso só acontece uma vez.</p>
                <progress value={props.setup.percent} max={100} aria-label="Baixando o modelo" />
              </>
            )}
          </div>
          {props.setup.error ? (
            <button type="button" className="primary" onClick={props.onInstallModel}>
              Tentar de novo
            </button>
          ) : (
            <span className="muted">{props.setup.percent}%</span>
          )}
        </section>
      )}

      <ul className="songs">
        {jobs.map((job) => (
          <li key={`job-${job.id}`} className={`song job ${job.status}`}>
            <span className="cover">
              <Music size={18} aria-hidden />
            </span>
            <span className="song-text">
              <strong>{job.title}</strong>
              <small>
                {job.error ?? [job.stage, job.remaining !== null && left(job.remaining)].filter(Boolean).join(" · ")}
              </small>
              {job.status === "running" && <progress value={job.progress} aria-label={job.stage} />}
            </span>
            {job.status === "running" && <span className="muted">{Math.round(job.progress * 100)}%</span>}
            <button
              type="button"
              className="icon-button"
              title={job.status === "failed" ? "Dispensar" : "Cancelar"}
              onClick={() => props.onCancel(job.id)}
            >
              <X size={18} />
            </button>
          </li>
        ))}
        {shown?.map((song) => (
          <li key={song.id} className="song">
            <button type="button" className="song-open" onClick={() => props.onOpen(song.id)}>
              <span className="cover">
                <Music size={18} aria-hidden />
              </span>
              <span className="song-text">
                <strong>{song.title}</strong>
                <small>{song.artist ?? "Artista desconhecido"}</small>
              </span>
              {song.model === "scnet-xl" && <span className="badge">Alta qualidade</span>}
              <span className="muted">{time(song.duration)}</span>
            </button>
            {song.model !== "scnet-xl" && removing !== song.id && (
              <button
                type="button"
                className="icon-button"
                title="Refazer em alta qualidade"
                disabled={!modelReady}
                onClick={() => props.onImprove(song)}
              >
                <Sparkles size={17} />
              </button>
            )}
            {removing === song.id ? (
              <span className="confirm">
                <button
                  type="button"
                  className="danger"
                  onClick={() => {
                    setRemoving(null);
                    props.onRemove(song.id);
                  }}
                >
                  Remover faixas
                </button>
                <button type="button" className="text-button" onClick={() => setRemoving(null)}>
                  Manter
                </button>
              </span>
            ) : (
              <button
                type="button"
                className="icon-button"
                title="Remover da biblioteca"
                onClick={() => setRemoving(song.id)}
              >
                <Trash2 size={17} />
              </button>
            )}
          </li>
        ))}
      </ul>

      {songs?.length === 0 && jobs.length === 0 && modelReady && (
        <div className="empty">
          <h2>Nenhuma música ainda</h2>
          <p>Arraste um arquivo, use “Adicionar” ou cole um link do YouTube ou do Spotify. A separação leva alguns minutos.</p>
        </div>
      )}
      {!!songs?.length && shown?.length === 0 && <p className="empty">Nada encontrado para “{query}”.</p>}
    </main>
  );
}
