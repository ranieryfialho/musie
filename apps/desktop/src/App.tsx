import { useCallback, useEffect, useRef, useState } from "react";
import { api, type Job, type Model, type ModelInfo, type Song } from "./api";
import { message } from "./format";
import { Library } from "./Library";
import { LinkDialog } from "./LinkDialog";
import { Models } from "./Models";
import { Player } from "./Player";
import { Setup } from "./Setup";
import { Sidebar } from "./Sidebar";

export function App() {
  const [songs, setSongs] = useState<Song[] | null>(null);
  const [jobs, setJobs] = useState<Job[]>([]);
  const [current, setCurrent] = useState<string | null>(null);
  const [models, setModels] = useState<ModelInfo[] | null>(null);
  const [managing, setManaging] = useState(false);
  const [download, setDownload] = useState<{ name: ModelInfo["name"]; percent: number } | null>(null);
  // O que o usuário excluiu de propósito não traz de volta a tela de preparação.
  const [removed, setRemoved] = useState<string[]>(() =>
    (localStorage.getItem("modelos-excluidos") ?? "").split(",").filter(Boolean),
  );
  const [skipped, setSkipped] = useState(false);
  const [dropping, setDropping] = useState(false);
  const [model, setModel] = useState<Model>(() =>
    localStorage.getItem("modelo") === "scnet-xl" ? "scnet-xl" : "htdemucs",
  );
  const [version, setVersion] = useState(0);
  const [link, setLink] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const missing =
    models?.filter(({ name, optional, installed }) => !optional && !installed && !removed.includes(name)) ?? [];
  // Sem o componente da placa de vídeo, tudo funciona pelo processador.
  const ready = missing.every((model) => model.name === "graphics");

  const report = useCallback((error: unknown) => setNotice(message(error)), []);
  const refresh = useCallback(() => {
    api.songs().then(setSongs, report);
  }, [report]);

  const currentId = useRef(current);
  currentId.current = current;
  const chosen = useRef(model);
  chosen.current = model;
  useEffect(() => localStorage.setItem("modelo", model), [model]);
  useEffect(() => localStorage.setItem("modelos-excluidos", removed.join(",")), [removed]);

  useEffect(() => {
    refresh();
    api.jobs().then(setJobs, report);
    const stops = [
      api.onJobs(setJobs),
      api.onImported((song) => {
        refresh();
        // Se a música aberta foi refeita, reabre para tocar as faixas novas.
        if (song.id === currentId.current) setVersion((value) => value + 1);
      }),
      api.onDrop(({ over, paths }) => {
        setDropping(over);
        if (paths?.length) api.importSongs(paths, chosen.current).catch(report);
        else if (paths) setNotice("Solte arquivos MP3, WAV, FLAC, M4A ou OGG.");
      }),
    ];
    return () => stops.forEach((stop) => stop());
  }, [refresh, report]);

  // Colar um link em qualquer ponto da biblioteca já abre a importação.
  useEffect(() => {
    if (current || !ready || link !== null) return;
    const paste = (event: ClipboardEvent) => {
      if (event.target instanceof HTMLInputElement) return;
      const text = event.clipboardData?.getData("text").trim() ?? "";
      if (/youtu\.?be|spotify/i.test(text)) setLink(text);
    };
    window.addEventListener("paste", paste);
    return () => window.removeEventListener("paste", paste);
  }, [current, ready, link]);

  const checkModels = useCallback(() => api.models().then(setModels, (error) => {
    setModels([]);
    report(error);
  }), [report]);
  useEffect(() => void checkModels(), [checkModels, managing, link]);
  useEffect(
    () => api.onModelsProgress((percent) => setDownload((current) => current && { ...current, percent })),
    [],
  );

  const installModel = async (name: ModelInfo["name"]) => {
    setDownload({ name, percent: 0 });
    try {
      if (await api.installModel(name)) setRemoved((names) => names.filter((other) => other !== name));
    } catch (error) {
      report(error);
    }
    await checkModels();
    setDownload(null);
  };

  const removeModel = async (name: ModelInfo["name"]) => {
    try {
      await api.removeModel(name);
      setRemoved((names) => [...names.filter((other) => other !== name), name]);
    } catch (error) {
      report(error);
    }
    await checkModels();
  };

  const improve = async (song: Song) => {
    try {
      if (await api.improveSong(song.id)) return;
      setNotice(`Escolha de novo o arquivo de “${song.title}” para refazer as faixas.`);
      const paths = await api.pickSongs();
      setNotice(null);
      if (paths.length) await api.importSongs(paths, "scnet-xl");
    } catch (error) {
      report(error);
    }
  };

  const close = useCallback(() => {
    setCurrent(null);
    api.closeSong().catch(report);
  }, [report]);

  const importFiles = () => {
    api
      .pickSongs()
      .then((paths) => (paths.length ? api.importSongs(paths, model) : undefined))
      .catch(report);
  };

  return (
    <div className="app">
      <Sidebar
        page={current ? null : managing ? "models" : "library"}
        canImport={ready}
        onLibrary={() => {
          setManaging(false);
          if (current) close();
        }}
        onModels={() => {
          setManaging(true);
          if (current) close();
        }}
        onImport={importFiles}
        onLink={() => setLink("")}
      />
      {current ? (
        <Player key={`${current}-${version}`} id={current} onBack={close} onError={report} />
      ) : !models ? (
        <main />
      ) : managing ? (
        <Models
          models={models}
          download={download}
          onInstall={installModel}
          onCancel={() => void api.cancelModel().catch(report)}
          onRemove={removeModel}
        />
      ) : missing.length > 0 && !skipped ? (
        <Setup models={models} onChange={checkModels} onSkip={ready || songs?.length ? () => setSkipped(true) : undefined} />
      ) : (
        <Library
          songs={songs}
          jobs={jobs}
          ready={ready}
          onSetup={() => setSkipped(false)}
          onOpen={setCurrent}
          onImport={importFiles}
          onLink={() => setLink("")}
          model={model}
          onModel={setModel}
          onImprove={improve}
          onCancel={(id) => void api.cancelJob(id).catch(report)}
          onRemove={(id) => void api.removeSong(id).then(refresh, report)}
        />
      )}
      {link !== null && <LinkDialog initial={link} model={model} onClose={() => setLink(null)} />}
      {dropping && <div className="drop">Solte para separar as faixas</div>}
      {notice && (
        <div className="notice" role="alert">
          <span>{notice}</span>
          <button type="button" className="text-button" onClick={() => setNotice(null)}>
            Fechar
          </button>
        </div>
      )}
    </div>
  );
}
