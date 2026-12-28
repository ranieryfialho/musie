import { Languages, Pencil } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import {
  type Language,
  type Line,
  type Lyrics as Words,
  type ModelInfo,
  type Transcriber,
  type Transcribing,
  api,
} from "./api";
import { Menu } from "./controls";
import { megabytes, message, time } from "./format";

const LANGUAGES: Record<Language, string> = {
  pt: "Português",
  en: "Inglês",
  es: "Espanhol",
  fr: "Francês",
  it: "Italiano",
  de: "Alemão",
  ja: "Japonês",
  ko: "Coreano",
};
const QUALITIES: { model: Transcriber; name: string; hint: string }[] = [
  { model: "whisper-small", name: "Rápida", hint: "Boa para acompanhar. Pode trocar algumas palavras." },
  {
    model: "whisper-turbo",
    name: "Alta",
    hint: "Erra menos. Demora umas três vezes mais e usa 3 GB de memória.",
  },
];
/** Depois de rolar a letra com a mão, o tempo até ela voltar a acompanhar a música. */
const HANDS_OFF = 4000;

interface Props {
  id: string;
  /** Outro painel está no lugar; o reconhecimento continua. */
  hidden: boolean;
  lyrics: Words | null;
  onLyrics(lyrics: Words): void;
  /** Recebe a função que acompanha a posição, chamada a cada quadro da tela. */
  follow: { current: ((seconds: number) => void) | null };
  position: { current: number };
  onSeek(seconds: number): void;
}

/** Letra ao lado das faixas. Clicar em uma linha leva até ela. */
export function Lyrics({ id, hidden, lyrics, onLyrics, follow, position, onSeek }: Props) {
  const [work, setWork] = useState<Transcribing | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [draft, setDraft] = useState<Line[] | null>(null);

  useEffect(() => {
    const stop = api.onLyricsProgress((progress) => setWork((current) => current && progress));
    return () => {
      stop();
      void api.cancelTranscription();
    };
  }, []);

  const recognize = async (model: Transcriber, language: Language | null) => {
    setError(null);
    setDraft(null);
    setWork({ installing: false, percent: 0 });
    try {
      const result = await api.transcribeSong(id, model, language);
      if (result) onLyrics(result);
    } catch (error) {
      setError(message(error));
    }
    setWork(null);
  };

  const save = async (lines: Line[]) => {
    if (!lyrics) return;
    try {
      onLyrics(await api.saveLyrics(id, { ...lyrics, lines }));
      setDraft(null);
    } catch (error) {
      setError(message(error));
    }
  };

  return (
    <aside className="side lyrics" aria-label="Letra" hidden={hidden}>
      <header>
        <h2>Letra</h2>
        {lyrics && !work && !draft && (
          <>
            {lyrics.lines.length > 0 && (
              <button
                type="button"
                className="icon-button"
                title="Corrigir a letra"
                onClick={() => setDraft(lyrics.lines)}
              >
                <Pencil size={17} />
              </button>
            )}
            <Menu
              title="Reconhecer de novo"
              className="icon-button"
              label={<Languages size={18} />}
            >
              <h2>Reconhecer de novo</h2>
              <p className="replaces">Substitui a letra atual, com as suas correções.</p>
              <Choices initial={lyrics} onStart={recognize} />
            </Menu>
          </>
        )}
      </header>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      {work ? (
        <div className="lyrics-work" role="status">
          <p>{work.installing ? "Baixando o modelo de letra, só na primeira vez" : "Reconhecendo a letra na faixa de voz"}</p>
          <progress value={work.percent} max={100} aria-label="Reconhecendo a letra" />
          <small>
            {work.percent}% · Pode continuar tocando. Se sair da música ou fechar a letra, o reconhecimento é cancelado.
          </small>
          <button type="button" className="text-button" onClick={() => void api.cancelTranscription()}>
            Cancelar
          </button>
        </div>
      ) : draft ? (
        <Editor lines={draft} onSave={save} onCancel={() => setDraft(null)} />
      ) : !lyrics ? (
        <div className="lyrics-start">
          <p>O musie ouve a faixa de voz e escreve a letra, sem enviar nada para a internet.</p>
          <Choices initial={null} onStart={recognize} />
        </div>
      ) : lyrics.lines.length ? (
        <Lines lines={lyrics.lines} follow={follow} position={position} onSeek={onSeek} />
      ) : (
        <p className="lyrics-empty">Nenhuma letra reconhecida nesta música.</p>
      )}
    </aside>
  );
}

function Choices(props: {
  initial: Words | null;
  onStart(model: Transcriber, language: Language | null): void;
}) {
  const [model, setModel] = useState<Transcriber>(props.initial?.model ?? "whisper-small");
  const [language, setLanguage] = useState<Language | "">(props.initial?.language ?? "");
  const [models, setModels] = useState<ModelInfo[]>([]);
  useEffect(() => {
    api.models().then(setModels, () => {});
  }, []);
  return (
    <div className="choices">
      <div className="qualities" role="radiogroup" aria-label="Qualidade da letra">
        {QUALITIES.map((quality) => {
          const missing = models.find(({ name, installed }) => name === quality.model && !installed);
          return (
            <label key={quality.model}>
              <input
                type="radio"
                name="qualidade-letra"
                checked={model === quality.model}
                onChange={() => setModel(quality.model)}
              />
              <span>
                <strong>{quality.name}</strong>
                <small>
                  {quality.hint} {missing && `Baixa ${megabytes(missing.bytes)} na primeira vez.`}
                </small>
              </span>
            </label>
          );
        })}
      </div>
      <label className="language">
        Idioma
        <select value={language} onChange={(event) => setLanguage(event.target.value as Language | "")}>
          <option value="">Automático</option>
          {Object.entries(LANGUAGES).map(([code, name]) => (
            <option key={code} value={code}>
              {name}
            </option>
          ))}
        </select>
      </label>
      <button type="button" className="primary" onClick={() => props.onStart(model, language || null)}>
        Reconhecer a letra
      </button>
    </div>
  );
}

function Lines({ lines, follow, position, onSeek }: Pick<Props, "follow" | "position" | "onSeek"> & { lines: Line[] }) {
  const list = useRef<HTMLDivElement>(null);
  const touched = useRef(0);
  useEffect(() => {
    const box = list.current;
    const rows = box?.querySelectorAll("button");
    let current: HTMLElement | undefined;
    let centered = false;
    follow.current = (seconds) => {
      if (!box) return;
      let index = -1;
      while (index + 1 < lines.length && (lines[index + 1]?.start ?? 0) <= seconds + 0.05) index += 1;
      const next = rows?.[index];
      if (next === current && centered) return;
      current?.removeAttribute("aria-current");
      next?.setAttribute("aria-current", "true");
      current = next;
      centered = true;
      if (performance.now() - touched.current < HANDS_OFF) return;
      const top = next ? next.offsetTop - (box.clientHeight - next.offsetHeight) / 2 : 0;
      box.scrollTo({ top, behavior: "smooth" });
    };
    follow.current(position.current);
    // Ao mudar o tamanho da janela, a linha atual volta para o meio.
    const resized = new ResizeObserver(() => {
      centered = false;
    });
    if (box) resized.observe(box);
    return () => {
      resized.disconnect();
      follow.current = null;
      current?.removeAttribute("aria-current");
    };
  }, [lines, follow, position]);

  const touch = () => {
    touched.current = performance.now();
  };
  return (
    <div className="lines" ref={list} onWheel={touch} onPointerDown={touch}>
      {lines.map((line, index) => (
        <button
          key={index}
          type="button"
          title={`Ir para ${time(line.start)}`}
          onClick={() => {
            touched.current = 0;
            onSeek(line.start);
          }}
        >
          {line.text}
        </button>
      ))}
    </div>
  );
}

function Editor(props: { lines: Line[]; onSave(lines: Line[]): void; onCancel(): void }) {
  const [lines, setLines] = useState(props.lines);
  return (
    <form
      className="editor"
      onSubmit={(event) => {
        event.preventDefault();
        props.onSave(lines);
      }}
    >
      <div>
        {lines.map((line, index) => (
          <label key={index}>
            <span>{time(line.start)}</span>
            <textarea
              rows={1}
              value={line.text}
              aria-label={`Linha em ${time(line.start)}`}
              onChange={(event) =>
                setLines(lines.map((other, i) => (i === index ? { ...other, text: event.target.value.replace(/\n/g, " ") } : other)))
              }
            />
          </label>
        ))}
      </div>
      <footer>
        <small>Apague o texto para remover a linha.</small>
        <button type="button" className="text-button" onClick={props.onCancel}>
          Cancelar
        </button>
        <button type="submit" className="primary">
          Salvar
        </button>
      </footer>
    </form>
  );
}
