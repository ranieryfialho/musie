import { ArrowLeft, ListMusic, Pause, Pencil, Play, RefreshCw, Trash2, X } from "lucide-react";
import { type CSSProperties, useState } from "react";
import type { Job, Playlist, PlaylistItem } from "./api";
import { count, left, length, time } from "./format";

const done = (list: Playlist) => list.items.filter((item) => item.song).length;
const working = (list: Playlist, jobs: Job[]) =>
  jobs.some((job) => job.item?.playlist === list.id && job.status !== "failed");

/** Cada playlist tem sempre a mesma cor. */
function Cover({ id, size }: { id: number; size: number }) {
  return (
    <span className="list-cover" style={{ "--hue": (id * 67 + 118) % 360 } as CSSProperties}>
      <ListMusic size={size} strokeWidth={1.5} aria-hidden />
    </span>
  );
}

function summary(list: Playlist) {
  const ready = done(list);
  return ready < list.items.length ? `${ready} de ${count(list.items.length)}` : count(ready);
}

export function Playlists(props: { playlists: Playlist[]; empty: boolean; jobs: Job[]; onOpen(id: number): void }) {
  if (props.empty) {
    return (
      <div className="empty">
        <h2>Nenhuma playlist ainda</h2>
        <p>Use “Colar link” com o endereço de uma playlist ou álbum do YouTube ou do Spotify.</p>
      </div>
    );
  }
  if (!props.playlists.length) return <p className="empty">Nenhuma playlist com esse nome.</p>;
  return (
    <ul className="lists">
      {props.playlists.map((list) => (
        <li key={list.id}>
          <button type="button" onClick={() => props.onOpen(list.id)}>
            <Cover id={list.id} size={44} />
            <strong title={list.name}>{list.name}</strong>
            <small>
              {summary(list)}
              {working(list, props.jobs) && " · separando"}
            </small>
          </button>
        </li>
      ))}
    </ul>
  );
}

interface Props {
  playlist: Playlist;
  jobs: Job[];
  /** Música aberta no player. */
  current: string | null;
  onBack(): void;
  onOpen(song: string): void;
  onPlay(): void;
  onResume(): void;
  onPause(): void;
  onRename(name: string): void;
  onRemove(songs: boolean): void;
  onRemoveItem(id: number): void;
}

export function PlaylistPage(props: Props) {
  const { playlist, jobs } = props;
  const [name, setName] = useState<string | null>(null);
  const [removing, setRemoving] = useState(false);
  const ready = done(playlist);
  const total = playlist.items.length;
  const seconds = playlist.items.reduce((sum, item) => sum + (item.duration ?? 0), 0);

  const rename = () => {
    if (name?.trim() && name.trim() !== playlist.name) props.onRename(name.trim());
    setName(null);
  };

  return (
    <main className="library playlist">
      <button type="button" className="text-button back" onClick={props.onBack}>
        <ArrowLeft size={17} aria-hidden /> Playlists
      </button>
      <header className="playlist-header">
        <Cover id={playlist.id} size={64} />
        <div>
          {name === null ? (
            <h1>
              {playlist.name}
              <button type="button" className="icon-button small" title="Mudar o nome" onClick={() => setName(playlist.name)}>
                <Pencil size={15} />
              </button>
            </h1>
          ) : (
            <form
              onSubmit={(event) => {
                event.preventDefault();
                rename();
              }}
            >
              <input
                className="field"
                aria-label="Nome da playlist"
                autoFocus
                maxLength={100}
                value={name}
                onChange={(event) => setName(event.target.value)}
                onBlur={rename}
                onKeyDown={(event) => event.key === "Escape" && setName(null)}
              />
            </form>
          )}
          <p className="muted">
            {[count(total), seconds > 0 && length(seconds), ready < total && `${ready} separadas`].filter(Boolean).join(" · ")}
          </p>
          {ready < total && <progress value={ready} max={total} aria-label="Músicas separadas" />}
          <div className="playlist-actions">
            <button type="button" className="primary" disabled={!ready} onClick={props.onPlay}>
              <Play size={16} fill="currentColor" aria-hidden /> Tocar
            </button>
            {working(playlist, jobs) ? (
              <button type="button" className="secondary" onClick={props.onPause}>
                <Pause size={16} aria-hidden /> Pausar a separação
              </button>
            ) : (
              ready < total && (
                <button type="button" className="secondary" onClick={props.onResume}>
                  <RefreshCw size={16} aria-hidden /> Separar as que faltam
                </button>
              )
            )}
            {removing ? (
              <span className="confirm">
                <button type="button" className="danger" onClick={() => props.onRemove(false)}>
                  Só a playlist
                </button>
                {ready > 0 && (
                  <button
                    type="button"
                    className="danger"
                    title="Apaga também as músicas que não estão em outra playlist"
                    onClick={() => props.onRemove(true)}
                  >
                    Playlist e músicas
                  </button>
                )}
                <button type="button" className="text-button" onClick={() => setRemoving(false)}>
                  Manter
                </button>
              </span>
            ) : (
              <button type="button" className="icon-button" title="Excluir a playlist" onClick={() => setRemoving(true)}>
                <Trash2 size={17} />
              </button>
            )}
          </div>
        </div>
      </header>
      <ol className="songs numbered">
        {playlist.items.map((item, index) => (
          <Row
            key={item.id}
            number={index + 1}
            item={item}
            job={jobs.find((job) => job.item?.id === item.id)}
            current={item.song !== null && item.song === props.current}
            onOpen={props.onOpen}
            onRemove={() => props.onRemoveItem(item.id)}
          />
        ))}
      </ol>
    </main>
  );
}

function Row(props: {
  number: number;
  item: PlaylistItem;
  job: Job | undefined;
  current: boolean;
  onOpen(song: string): void;
  onRemove(): void;
}) {
  const { item, job } = props;
  const { song } = item;
  let state = song || job ? null : "Falta separar";
  if (job?.status === "queued") state = "Na fila";
  if (job?.status === "running") state = [job.stage, job.remaining !== null && left(job.remaining)].filter(Boolean).join(" · ");
  if (job?.status === "failed") state = job.error;
  return (
    <li className={`song ${song ? "" : "pending"} ${job?.status ?? ""}`} aria-current={props.current || undefined}>
      <button type="button" className="song-open" disabled={!song} onClick={() => song && props.onOpen(song)}>
        <span className="number muted">{props.number}</span>
        <span className="song-text">
          <strong>{item.title}</strong>
          <small>{[item.artist, state].filter(Boolean).join(" · ")}</small>
          {job?.status === "running" && <progress value={job.progress} aria-label={job.stage} />}
        </span>
        {job?.status === "running" && <span className="muted">{Math.round(job.progress * 100)}%</span>}
        {item.duration !== null && <span className="muted">{time(item.duration)}</span>}
      </button>
      <button type="button" className="icon-button" title="Tirar da playlist" onClick={props.onRemove}>
        <X size={17} />
      </button>
    </li>
  );
}
