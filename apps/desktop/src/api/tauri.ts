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
  analyzeSong: (id) => invoke("analyze_song", { id }),
  transcribeSong: (id, model, language) => invoke("transcribe_song", { id, model, language }),
  cancelTranscription: () => invoke("cancel_transcription"),
  saveLyrics: (id, lyrics) => invoke("save_lyrics", { id, lyrics }),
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
  importSongs: (paths, plan) => invoke("import_songs", { paths, plan }),
  linkToolsReady: () => invoke("link_tools_ready"),
  installLinkTools: () => invoke("install_link_tools"),
  resolveLink: (link) => invoke("resolve_link", { link }),
  importVideo: (id, title, artist, plan) => invoke("import_video", { id, title, artist, plan }),
  playlists: () => invoke("playlists"),
  importPlaylist: (name, tracks, plan) => invoke("import_playlist", { name, tracks, plan }),
  resumePlaylist: (id, plan) => invoke("resume_playlist", { id, plan }),
  pausePlaylist: (id) => invoke("pause_playlist", { id }),
  renamePlaylist: (id, name) => invoke("rename_playlist", { id, name }),
  removePlaylist: (id, songs) => invoke("remove_playlist", { id, songs }),
  removePlaylistItem: (id) => invoke("remove_playlist_item", { id }),
  improveSong: (id) => invoke("improve_song", { id }),
  splitSong: (id) => invoke("split_song", { id }),
  cancelJob: (id) => invoke("cancel_job", { id }),
  models: () => invoke("models"),
  installModels: (optional) => invoke("install_models", { optional }),
  installModel: (name) => invoke("install_model", { name }),
  cancelModel: () => invoke("cancel_model"),
  removeModel: (name) => invoke("remove_model", { name }),
  version: () => invoke("version"),
  checkUpdate: () => invoke("check_update"),
  installUpdate: () => invoke("install_update"),
  exportSong: (id, mix, options, target) => invoke("export_song", { id, mix, options, target }),
  pickSongs: async () =>
    (await open({ multiple: true, filters: [{ name: "Áudio", extensions: AUDIO }] })) ?? [],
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
  onModelsProgress: (listener) => on("models-progress", listener),
  onUpdateProgress: (listener) => on("update-progress", listener),
  onLyricsProgress: (listener) => on("lyrics-progress", listener),
  onLinkToolsProgress: (listener) => on("link-tools-progress", listener),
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
