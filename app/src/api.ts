import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { relaunch } from "@tauri-apps/plugin-process";
import { check } from "@tauri-apps/plugin-updater";

/** En Android no hay ventana que mover y cada juego es una aplicación del teléfono. */
export const android = import.meta.env.TAURI_ENV_PLATFORM === "android";

export interface Game {
  id: string;
  name: string;
  description: string;
  cover: string | null;
  /** Versión publicada; null si no existe para este sistema. */
  version: string | null;
  notes: string;
  installed: string | null;
  updateAvailable: boolean;
  running: boolean;
}

export interface Library {
  games: Game[];
  offline: boolean;
}

export interface Progress {
  id: string;
  done: number;
  total: number;
}

export const library = () => invoke<Library>("library");
export const install = (id: string) => invoke<void>("install", { id });
export const uninstall = (id: string) => invoke<void>("uninstall", { id });
export const launch = (id: string) => invoke<void>("launch", { id });

/** Si Discord muestra a qué se juega; null si aquí no se puede. */
export const discordVisible = async () => (android ? null : invoke<boolean | null>("discord_visible"));
export const setDiscordVisible = (visible: boolean) => invoke<void>("set_discord_visible", { visible });

export const onProgress = (run: (p: Progress) => void) =>
  listen<Progress>("progress", (e) => run(e.payload));
export const onExit = (run: () => void) => listen("game-exited", run);

/** La ventana no usa el marco de Windows: estos controles los dibuja la interfaz. */
export const appWindow = getCurrentWindow();

/** Versión nueva del launcher y cómo aplicarla. En Windows ya queda descargada. */
export async function launcherUpdate(): Promise<{ version: string; apply(): Promise<void> } | null> {
  if (android) {
    const version = await invoke<string | null>("launcher_update");
    return version ? { version, apply: () => invoke<void>("update_launcher") } : null;
  }
  if (!(await invoke<boolean>("updater_enabled"))) return null;
  const update = await check();
  if (!update) return null;
  await update.download();
  return {
    version: update.version,
    async apply() {
      await update.install();
      await relaunch();
    },
  };
}
