import { useCallback, useEffect, useState } from "react";
import { api, type Job, type Song } from "./api";
import { message } from "./format";
import { Library } from "./Library";
import { Player } from "./Player";

export function App() {
  const [songs, setSongs] = useState<Song[] | null>(null);
  const [jobs, setJobs] = useState<Job[]>([]);
  const [current, setCurrent] = useState<string | null>(null);
  const [modelReady, setModelReady] = useState(true);
  const [dropping, setDropping] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);

  const report = useCallback((error: unknown) => setNotice(message(error)), []);
  const refresh = useCallback(() => {
    api.songs().then(setSongs, report);
  }, [report]);

  useEffect(() => {
    refresh();
    api.jobs().then(setJobs, report);
    api.modelReady().then(setModelReady, report);
    const stops = [
      api.onJobs(setJobs),
      api.onImported(refresh),
      api.onDrop(({ over, paths }) => {
        setDropping(over);
        if (paths?.length) api.importSongs(paths).catch(report);
        else if (paths) setNotice("Solte arquivos MP3, WAV, FLAC, M4A ou OGG.");
      }),
    ];
    return () => stops.forEach((stop) => stop());
  }, [refresh, report]);

  const installModel = async () => {
    try {
      const path = await api.pickModel();
      if (!path) return;
      setNotice("Copiando o modelo…");
      await api.installModel(path);
      setModelReady(true);
      setNotice(null);
    } catch (error) {
      report(error);
    }
  };

  const close = useCallback(() => {
    setCurrent(null);
    api.closeSong().catch(report);
  }, [report]);

  return (
    <div className="app">
      {current ? (
        <Player key={current} id={current} onBack={close} onError={report} />
      ) : (
        <Library
          songs={songs}
          jobs={jobs}
          modelReady={modelReady}
          onInstallModel={installModel}
          onOpen={setCurrent}
          onImport={() => {
            api
              .pickSongs()
              .then((paths) => (paths.length ? api.importSongs(paths) : undefined))
              .catch(report);
          }}
          onCancel={(id) => void api.cancelJob(id).catch(report)}
          onRemove={(id) => void api.removeSong(id).then(refresh, report)}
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
