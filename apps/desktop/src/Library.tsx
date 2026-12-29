import { Link, Music, Plus, Search, Sparkles, Trash2, X } from "lucide-react";
import { useState } from "react";
import type { Job, Model, Plan, Playlist, Song } from "./api";
import { Menu } from "./controls";
import { count, left, time } from "./format";
import { Playlists } from "./Playlists";

export type Tab = "songs" | "playlists";

interface Props {
  songs: Song[] | null;
  playlists: Playlist[];
  tab: Tab;
  onTab(tab: Tab): void;
  onPlaylist(id: number): void;
  jobs: Job[];
  /** Todos os modelos necessários estão instalados. */
  ready: boolean;
  onSetup(): void;
  onOpen(id: string): void;
  onImport(): void;
  onLink(): void;
  plan: Plan;
  onPlan(plan: Plan): void;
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
  const { songs, ready, tab } = props;
  // As músicas de playlists aparecem dentro delas; aqui, só a que está sendo separada.
  const jobs = props.jobs.filter((job) => !job.item || job.status === "running");
  const waiting = props.jobs.filter((job) => job.item && job.status === "queued").length;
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
            placeholder={tab === "songs" ? "Buscar música ou artista" : "Buscar playlist"}
            aria-label="Buscar"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
        </label>
        <Menu
          title="Opções da separação"
          className="pill quality"
          label={
            <>
              <Sparkles size={16} aria-hidden /> {QUALITIES.find(({ model }) => model === props.plan.model)?.name}
              {props.plan.split && " · 6 faixas"}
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
                  checked={props.plan.model === model}
                  onChange={() => props.onPlan({ ...props.plan, model })}
                />
                <span>
                  <strong>{name}</strong>
                  <small>{hint}</small>
                </span>
              </label>
            ))}
          </div>
          <div className="qualities extra">
            <label>
              <input
                type="checkbox"
                checked={props.plan.split}
                onChange={(event) => props.onPlan({ ...props.plan, split: event.target.checked })}
              />
              <span>
                <strong>6 faixas, com guitarra e teclado</strong>
                <small>
                  Voz, bateria e baixo saem iguais. Guitarra (com violão) e teclado (com piano) são bem menos
                  limpos, e em algumas músicas o teclado continua quase todo em “outros”. Demora mais e baixa
                  55 MB na primeira vez.
                </small>
              </span>
            </label>
          </div>
        </Menu>
        <button type="button" className="secondary" onClick={props.onLink} disabled={!ready}>
          <Link size={16} aria-hidden /> Colar link
        </button>
        <button type="button" className="primary" onClick={props.onImport} disabled={!ready}>
          <Plus size={18} aria-hidden /> Adicionar
        </button>
      </header>

      {!ready && (
        <section className="missing">
          <p>Faltam modelos para adicionar músicas e reconhecer batidas e acordes.</p>
          <button type="button" className="secondary" onClick={props.onSetup}>
            Ver e baixar
          </button>
        </section>
      )}

      <div className="tabs" role="group" aria-label="Mostrar">
        <button type="button" aria-pressed={tab === "songs"} onClick={() => props.onTab("songs")}>
          Músicas {!!songs?.length && <span className="muted">{songs.length}</span>}
        </button>
        <button type="button" aria-pressed={tab === "playlists"} onClick={() => props.onTab("playlists")}>
          Playlists {props.playlists.length > 0 && <span className="muted">{props.playlists.length}</span>}
        </button>
      </div>

      {tab === "playlists" && (
        <Playlists
          playlists={props.playlists.filter((list) => plain(list.name).includes(plain(query)))}
          empty={props.playlists.length === 0}
          jobs={props.jobs}
          onOpen={props.onPlaylist}
        />
      )}

      <ul className="songs" hidden={tab !== "songs"}>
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
        {waiting > 0 && <li className="waiting muted">Mais {count(waiting)} de playlists na fila</li>}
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
              {song.split && <span className="badge">6 faixas</span>}
              {song.model === "scnet-xl" && <span className="badge">Alta qualidade</span>}
              <span className="muted">{time(song.duration)}</span>
            </button>
            {song.model !== "scnet-xl" && removing !== song.id && (
              <button
                type="button"
                className="icon-button"
                title="Refazer em alta qualidade"
                disabled={!ready}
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

      {tab === "songs" && songs?.length === 0 && jobs.length === 0 && ready && (
        <div className="empty">
          <h2>Nenhuma música ainda</h2>
          <p>Arraste um arquivo, use “Adicionar” ou cole um link do YouTube ou do Spotify. A separação leva alguns minutos.</p>
        </div>
      )}
      {tab === "songs" && !!songs?.length && shown?.length === 0 && <p className="empty">Nada encontrado para “{query}”.</p>}
    </main>
  );
}
