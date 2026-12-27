import { Music, Plus, Search, Trash2, X } from "lucide-react";
import { useState } from "react";
import type { Job, Song } from "./api";
import { time } from "./format";

interface Props {
  songs: Song[] | null;
  jobs: Job[];
  modelReady: boolean;
  onInstallModel(): void;
  onOpen(id: string): void;
  onImport(): void;
  onCancel(id: number): void;
  onRemove(id: string): void;
}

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
        <button type="button" className="primary" onClick={props.onImport} disabled={!modelReady}>
          <Plus size={18} aria-hidden /> Adicionar
        </button>
      </header>

      {!modelReady && (
        <section className="setup">
          <div>
            <h2>Falta o modelo de separação</h2>
            <p>
              Escolha o arquivo <code>htdemucs.onnx</code>. Ele é copiado para o aplicativo e só precisa ser
              escolhido uma vez.
            </p>
          </div>
          <button type="button" className="primary" onClick={props.onInstallModel}>
            Escolher modelo
          </button>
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
              <small>{job.error ?? job.stage}</small>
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
              <span className="muted">{time(song.duration)}</span>
            </button>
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
          <p>Arraste um arquivo para cá ou use “Adicionar”. A separação leva alguns minutos.</p>
        </div>
      )}
      {!!songs?.length && shown?.length === 0 && <p className="empty">Nada encontrado para “{query}”.</p>}
    </main>
  );
}
