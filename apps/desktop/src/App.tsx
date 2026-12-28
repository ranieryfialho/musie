import { useCallback, useEffect, useRef, useState } from "react";
import { api, type Job, type Model, type ModelInfo, type Playlist, type Song } from "./api";
import { message } from "./format";
import { Library, type Tab } from "./Library";
import { LinkDialog } from "./LinkDialog";
import { Models } from "./Models";
import { Player } from "./Player";
import { PlaylistPage } from "./Playlists";
import { Setup } from "./Setup";
import { Sidebar } from "./Sidebar";

export function App() {
  const [songs, setSongs] = useState<Song[] | null>(null);
  const [jobs, setJobs] = useState<Job[]>([]);
  const [playlists, setPlaylists] = useState<Playlist[]>([]);
  const [tab, setTab] = useState<Tab>("songs");
  /** Playlist aberta na tela. */
  const [opened, setOpened] = useState<number | null>(null);
  /** Música no player, que continua tocando em outras telas. */
  const [current, setCurrent] = useState<{ id: string; playlist: number | null; autoplay: boolean } | null>(null);
  const [expanded, setExpanded] = useState(false);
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
    api.playlists().then(setPlaylists, report);
  }, [report]);

  const latest = useRef({ current, songs });
  latest.current = { current, songs };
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
        const { current, songs } = latest.current;
        const before = songs?.find(({ id }) => id === song.id);
        if (song.id === current?.id && before?.model !== song.model) setVersion((value) => value + 1);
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
    if (expanded || !ready || link !== null) return;
    const paste = (event: ClipboardEvent) => {
      if (event.target instanceof HTMLInputElement) return;
      const text = event.clipboardData?.getData("text").trim() ?? "";
      if (/youtu\.?be|spotify/i.test(text)) setLink(text);
    };
    window.addEventListener("paste", paste);
    return () => window.removeEventListener("paste", paste);
  }, [expanded, ready, link]);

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
    setExpanded(false);
    return api.closeSong().catch(report);
  }, [report]);

  const open = (id: string, playlist: number | null) => {
    setExpanded(true);
    // A que já está aberta continua de onde está.
    setCurrent((now) => (now?.id === id ? { ...now, playlist } : { id, playlist, autoplay: false }));
  };
  const songsOf = (id: number | null) =>
    playlists.find((list) => list.id === id)?.items.flatMap((item) => item.song ?? []) ?? [];
  const order = songsOf(current?.playlist ?? null);
  const place = current ? order.indexOf(current.id) : -1;
  const goTo = (id: string | undefined) =>
    id && current && place >= 0 ? () => setCurrent({ ...current, id, autoplay: true }) : undefined;

  const playlist = playlists.find((list) => list.id === opened);
  const removePlaylist = async (id: number, withSongs: boolean) => {
    if (withSongs && current && songsOf(id).includes(current.id)) await close();
    setOpened(null);
    await api.removePlaylist(id, withSongs).catch(report);
    refresh();
  };
  const then = (action: Promise<void>) => void action.then(refresh, report);

  const importFiles = () => {
    api
      .pickSongs()
      .then((paths) => (paths.length ? api.importSongs(paths, model) : undefined))
      .catch(report);
  };

  return (
    <div className="app">
      <Sidebar
        page={expanded ? null : managing ? "models" : "library"}
        canImport={ready}
        onLibrary={() => {
          setManaging(false);
          // Fora do player, o botão volta da playlist para a lista.
          if (!expanded) setOpened(null);
          setExpanded(false);
        }}
        onModels={() => {
          setManaging(true);
          setExpanded(false);
        }}
        onImport={importFiles}
        onLink={() => setLink("")}
      />
      {current && (
        <Player
          key={`${current.id}-${version}`}
          id={current.id}
          mini={!expanded}
          autoplay={current.autoplay}
          onPrevious={goTo(order[place - 1])}
          onNext={goTo(order[place + 1])}
          onBack={() => setExpanded(false)}
          onExpand={() => setExpanded(true)}
          onClose={close}
          onError={report}
        />
      )}
      {expanded ? null : !models ? (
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
      ) : playlist ? (
        <PlaylistPage
          key={playlist.id}
          playlist={playlist}
          jobs={jobs}
          current={current?.id ?? null}
          onBack={() => setOpened(null)}
          onOpen={(song) => open(song, playlist.id)}
          onPlay={() => {
            const id = songsOf(playlist.id)[0];
            if (!id) return;
            setCurrent({ id, playlist: playlist.id, autoplay: true });
            // Se já era ela, recomeça.
            setVersion((value) => value + 1);
          }}
          onResume={() => then(api.resumePlaylist(playlist.id, model))}
          onPause={() => then(api.pausePlaylist(playlist.id))}
          onRename={(name) => then(api.renamePlaylist(playlist.id, name))}
          onRemove={(songs) => void removePlaylist(playlist.id, songs)}
          onRemoveItem={(id) => then(api.removePlaylistItem(id))}
        />
      ) : (
        <Library
          playlists={playlists}
          tab={tab}
          onTab={setTab}
          onPlaylist={setOpened}
          songs={songs}
          jobs={jobs}
          ready={ready}
          onSetup={() => setSkipped(false)}
          onOpen={(id) => open(id, null)}
          onImport={importFiles}
          onLink={() => setLink("")}
          model={model}
          onModel={setModel}
          onImprove={improve}
          onCancel={(id) => void api.cancelJob(id).catch(report)}
          onRemove={async (id) => {
            if (current?.id === id) await close();
            then(api.removeSong(id));
          }}
        />
      )}
      {link !== null && (
        <LinkDialog
          initial={link}
          model={model}
          onClose={() => setLink(null)}
          onPlaylist={(id) => {
            refresh();
            setManaging(false);
            setExpanded(false);
            setTab("playlists");
            setOpened(id);
          }}
        />
      )}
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
