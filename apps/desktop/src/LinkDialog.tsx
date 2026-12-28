import { type FormEvent, useEffect, useRef, useState } from "react";
import { type LinkTrack, type Plan, type Resolution, api } from "./api";
import { count, length, megabytes, message, time } from "./format";

type Phase =
  | { kind: "checking" }
  | { kind: "setup" }
  | { kind: "installing"; percent: number }
  | { kind: "link" }
  | { kind: "searching" }
  | { kind: "choose"; found: Resolution; video: string }
  | { kind: "playlist"; name: string; tracks: LinkTrack[]; partial: boolean; skipped: string[] };

/** Espaço médio que uma faixa de um minuto ocupa. */
const BYTES_PER_MINUTE = 10.5e6;

interface Props {
  initial: string;
  plan: Plan;
  onClose(): void;
  onPlaylist(id: number): void;
}

export function LinkDialog({ initial, plan, onClose, onPlaylist }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [phase, setPhase] = useState<Phase>({ kind: "checking" });
  const [link, setLink] = useState(initial);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => dialog.current?.showModal(), []);
  useEffect(() => {
    api.linkToolsReady().then(
      (ready) => setPhase({ kind: ready ? "link" : "setup" }),
      (failure) => setError(message(failure)),
    );
    return api.onLinkToolsProgress((percent) =>
      setPhase((current) => (current.kind === "installing" ? { kind: "installing", percent } : current)),
    );
  }, []);

  const install = async () => {
    setError(null);
    setPhase({ kind: "installing", percent: 0 });
    try {
      await api.installLinkTools();
      setPhase({ kind: "link" });
    } catch (failure) {
      setPhase({ kind: "setup" });
      setError(message(failure));
    }
  };

  const search = async (link: string) => {
    setError(null);
    setPhase({ kind: "searching" });
    try {
      const found = await api.resolveLink(link);
      if (found.kind === "playlist") return setPhase({ ...found, skipped: [] });
      const first = found.videos[0];
      if (!first) throw "não encontrei essa música no YouTube";
      setPhase({ kind: "choose", found, video: first.id });
    } catch (failure) {
      setPhase({ kind: "link" });
      setError(message(failure));
    }
  };

  const add = async (found: Resolution, video: string) => {
    try {
      await api.importVideo(video, found.song.title, found.song.artist, plan);
      dialog.current?.close();
    } catch (failure) {
      setError(message(failure));
    }
  };

  const addPlaylist = async (event: FormEvent) => {
    event.preventDefault();
    if (phase.kind !== "playlist") return;
    const tracks = phase.tracks.filter((track) => !phase.skipped.includes(track.source));
    try {
      onPlaylist(await api.importPlaylist(phase.name, tracks, plan));
      dialog.current?.close();
    } catch (failure) {
      setError(message(failure));
    }
  };

  // Um vídeo aberto a partir de uma playlist leva as duas informações no link.
  const list = /[?&]list=([\w-]+)/.exec(link)?.[1];

  const cancel = (
    <button type="button" className="text-button" onClick={() => dialog.current?.close()}>
      Cancelar
    </button>
  );

  return (
    <dialog ref={dialog} onClose={onClose} className="link-dialog">
      {(phase.kind === "setup" || phase.kind === "installing") && (
        <>
          <h2>Preparar a importação por link</h2>
          <p>
            Na primeira vez, o musie baixa dois programas livres das páginas oficiais: yt-dlp e Deno, cerca de 85
            MB. Depois disso, é só colar o link.
          </p>
          <p>
            Baixar vídeos contraria os termos de uso do YouTube. Use com músicas que você tem direito de copiar.
          </p>
          {phase.kind === "installing" && (
            <progress value={phase.percent} max={100} aria-label="Baixando componentes" />
          )}
          <ErrorText text={error} />
          <div className="dialog-actions">
            {phase.kind === "setup" && cancel}
            <button type="button" className="primary" disabled={phase.kind === "installing"} onClick={install}>
              {phase.kind === "installing" ? `Baixando ${phase.percent}%` : "Baixar e continuar"}
            </button>
          </div>
        </>
      )}

      {(phase.kind === "checking" || phase.kind === "link" || phase.kind === "searching") && (
        <form
          onSubmit={(event) => {
            event.preventDefault();
            void search(link);
          }}
        >
          <h2>Adicionar por link</h2>
          <p>Cole o link de uma música, playlist ou álbum do YouTube ou do Spotify.</p>
          <input
            className="field"
            type="text"
            inputMode="url"
            aria-label="Link"
            placeholder="https://"
            autoFocus
            spellCheck={false}
            value={link}
            disabled={phase.kind !== "link"}
            onChange={(event) => setLink(event.target.value)}
          />
          <ErrorText text={error} />
          <div className="dialog-actions">
            {cancel}
            <button type="submit" className="primary" disabled={phase.kind !== "link" || !link.trim()}>
              {phase.kind === "searching" ? "Procurando…" : "Continuar"}
            </button>
          </div>
        </form>
      )}

      {phase.kind === "choose" && (
        <>
          <h2>{phase.found.song.title}</h2>
          <p>
            {[phase.found.song.artist, phase.found.song.duration && time(phase.found.song.duration)]
              .filter(Boolean)
              .join(" · ")}
          </p>
          {phase.found.searched && (
            <>
              <p className="hint">
                O Spotify não libera o áudio, então ele vem do YouTube. Confira se a gravação é a certa:
              </p>
              <div className="videos" role="radiogroup" aria-label="Gravações encontradas">
                {phase.found.videos.map((video) => (
                  <label key={video.id} className="video">
                    <input
                      type="radio"
                      name="video"
                      checked={phase.video === video.id}
                      onChange={() => setPhase({ ...phase, video: video.id })}
                    />
                    <span className="song-text">
                      <strong title={video.title}>{video.title}</strong>
                      <small>{video.channel}</small>
                    </span>
                    {video.duration !== null && <span className="muted">{time(video.duration)}</span>}
                  </label>
                ))}
              </div>
            </>
          )}
          <ErrorText text={error} />
          <div className="dialog-actions">
            {cancel}
            {list && !phase.found.searched && (
              <button
                type="button"
                className="secondary"
                onClick={() => void search(`https://www.youtube.com/playlist?list=${list}`)}
              >
                Ver a playlist inteira
              </button>
            )}
            <button type="button" className="primary" onClick={() => add(phase.found, phase.video)}>
              Separar faixas
            </button>
          </div>
        </>
      )}

      {phase.kind === "playlist" && (
        <PlaylistForm phase={phase} stems={plan.split ? 6 : 4} error={error} cancel={cancel} onChange={setPhase} onSubmit={addPlaylist} />
      )}
    </dialog>
  );
}

type PlaylistPhase = Extract<Phase, { kind: "playlist" }>;

function PlaylistForm(props: {
  phase: PlaylistPhase;
  /** Faixas de cada música. */
  stems: number;
  error: string | null;
  cancel: React.ReactNode;
  onChange(phase: PlaylistPhase): void;
  onSubmit(event: FormEvent): void;
}) {
  const { phase, onChange } = props;
  const { tracks, skipped } = phase;
  const chosen = tracks.filter((track) => !skipped.includes(track.source));
  const seconds = chosen.reduce((sum, track) => sum + (track.duration ?? 210), 0);
  const all = skipped.length === 0;
  return (
    <form onSubmit={props.onSubmit}>
      <h2>Importar playlist</h2>
      <label className="name-field">
        Nome da playlist
        <input
          className="field"
          type="text"
          maxLength={100}
          value={phase.name}
          onChange={(event) => onChange({ ...phase, name: event.target.value })}
        />
      </label>
      <div className="tracks-header">
        <label>
          <input
            type="checkbox"
            checked={all}
            ref={(box) => {
              if (box) box.indeterminate = !all && chosen.length > 0;
            }}
            onChange={() => onChange({ ...phase, skipped: all ? tracks.map((track) => track.source) : [] })}
          />
          {chosen.length} de {count(tracks.length)}
        </label>
        <span className="muted">
          {length(seconds)} · ocupa cerca de {megabytes((seconds / 60) * BYTES_PER_MINUTE * props.stems)}
        </span>
      </div>
      <div className="videos track-choices">
        {tracks.map((track) => (
          <label key={track.source} className="video">
            <input
              type="checkbox"
              checked={!skipped.includes(track.source)}
              onChange={(event) =>
                onChange({
                  ...phase,
                  skipped: event.target.checked
                    ? skipped.filter((source) => source !== track.source)
                    : [...skipped, track.source],
                })
              }
            />
            <span className="song-text">
              <strong title={track.title}>{track.title}</strong>
              <small>{track.artist}</small>
            </span>
            {track.duration !== null && <span className="muted">{time(track.duration)}</span>}
          </label>
        ))}
      </div>
      {phase.partial && <p className="hint">A lista mostra só as primeiras {tracks.length} músicas.</p>}
      {tracks[0]?.source.startsWith("spotify:") && (
        <p className="hint">
          O áudio vem do YouTube, e o musie escolhe a gravação mais parecida. Alguma pode sair ao vivo ou em outra versão.
        </p>
      )}
      <ErrorText text={props.error} />
      <div className="dialog-actions">
        {props.cancel}
        <button type="submit" className="primary" disabled={!chosen.length || !phase.name.trim()}>
          Separar {count(chosen.length)}
        </button>
      </div>
    </form>
  );
}

function ErrorText({ text }: { text: string | null }) {
  return text ? (
    <p className="error" role="alert">
      {text}
    </p>
  ) : null;
}
