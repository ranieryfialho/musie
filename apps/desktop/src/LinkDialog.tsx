import { type FormEvent, useEffect, useRef, useState } from "react";
import { type Model, type Resolution, api } from "./api";
import { message, time } from "./format";

type Phase =
  | { kind: "checking" }
  | { kind: "setup" }
  | { kind: "installing"; percent: number }
  | { kind: "link" }
  | { kind: "searching" }
  | { kind: "choose"; found: Resolution; video: string };

export function LinkDialog({ initial, model, onClose }: { initial: string; model: Model; onClose(): void }) {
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

  const search = async (event: FormEvent) => {
    event.preventDefault();
    setError(null);
    setPhase({ kind: "searching" });
    try {
      const found = await api.resolveLink(link);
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
      await api.importVideo(video, found.song.title, found.song.artist, model);
      dialog.current?.close();
    } catch (failure) {
      setError(message(failure));
    }
  };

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
        <form onSubmit={search}>
          <h2>Adicionar por link</h2>
          <p>Cole o link de uma música do YouTube ou do Spotify.</p>
          <input
            className="field"
            type="text"
            inputMode="url"
            aria-label="Link da música"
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
            <button type="button" className="primary" onClick={() => add(phase.found, phase.video)}>
              Separar faixas
            </button>
          </div>
        </>
      )}
    </dialog>
  );
}

function ErrorText({ text }: { text: string | null }) {
  return text ? (
    <p className="error" role="alert">
      {text}
    </p>
  ) : null;
}
