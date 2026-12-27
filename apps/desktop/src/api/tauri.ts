import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open, save } from "@tauri-apps/plugin-dialog";
import type { Api } from "./types";

const AUDIO = ["mp3", "wav", "flac", "m4a", "ogg"];

/** Permite cancelar mesmo antes de a inscrição assíncrona terminar. */
const until = (subscription: Promise<() => void>) => () => {
  void subscription.then((stop) => stop());
};
const on = <T>(event: string, listener: (payload: T) => void) =>
  until(listen<T>(event, ({ payload }) => listener(payload)));

export const tauriApi: Api = {
  songs: () => invoke("library_songs"),
  openSong: (id) => invoke("open_song", { id }),
  closeSong: () => invoke("close_song"),
  peaks: async (id) => new Uint8Array(await invoke<ArrayBuffer>("song_peaks", { id })),
  removeSong: (id) => invoke("remove_song", { id }),
  play: () => invoke("play"),
  pause: () => invoke("pause"),
  seek: (position) => invoke("seek", { position }),
  setMix: (mix) => invoke("set_mix", { mix }),
  saveMix: (id, mix) => invoke("save_mix", { id, mix }),
  playerState: () => invoke("player_state"),
  jobs: () => invoke("jobs"),
  importSongs: (paths) => invoke("import_songs", { paths }),
  cancelJob: (id) => invoke("cancel_job", { id }),
  modelReady: () => invoke("model_ready"),
  installModel: (path) => invoke("install_model", { path }),
  exportSong: (id, mix, options, target) => invoke("export_song", { id, mix, options, target }),
  pickSongs: async () =>
    (await open({ multiple: true, filters: [{ name: "Áudio", extensions: AUDIO }] })) ?? [],
  pickModel: () => open({ filters: [{ name: "Modelo", extensions: ["onnx"] }] }),
  pickTarget: (name) =>
    save({
      defaultPath: name,
      filters: [
        { name: "MP3", extensions: ["mp3"] },
        { name: "WAV", extensions: ["wav"] },
      ],
    }),
  onJobs: (listener) => on("jobs", listener),
  onImported: (listener) => on("imported", listener),
  onExportProgress: (listener) => on("export-progress", listener),
  onDrop: (listener) =>
    until(
      getCurrentWebview().onDragDropEvent(({ payload }) => {
        if (payload.type === "drop") {
          const paths = payload.paths.filter((path) =>
            AUDIO.includes(path.split(".").pop()?.toLowerCase() ?? ""),
          );
          listener({ over: false, paths });
        } else {
          listener({ over: payload.type !== "leave" });
        }
      }),
    ),
};
