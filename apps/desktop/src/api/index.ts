import { isTauri } from "@tauri-apps/api/core";
import { createMock } from "./mock";
import { tauriApi } from "./tauri";
import type { Api } from "./types";

export * from "./types";
export const api: Api = isTauri() ? tauriApi : createMock();
