//! Windows: el juego es una carpeta que administra el launcher.

use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;

use launcher_core::catalog::Game;
use launcher_core::library::{Installed, Progress, DEFAULT_CHANNEL};
use presence::Presence;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Builder, Context, Emitter, Manager, Wry};

use crate::{accounts, lock, Launcher};

/// Aplicación «eGames» en el portal de Discord. Es un dato público.
const DISCORD_APP_ID: Option<&str> = option_env!("DISCORD_APP_ID");
const SETTINGS_FILE: &str = "settings.json";

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    discord: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { discord: true }
    }
}

struct Discord {
    presence: Presence,
    settings: Mutex<Settings>,
    path: PathBuf,
}

pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    accounts::setup(app);
    let Some(app_id) = DISCORD_APP_ID else { return Ok(()) };
    let path = app.path().app_local_data_dir()?.join(SETTINGS_FILE);
    let settings: Settings = std::fs::read(&path)
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default();
    let presence = Presence::new(app_id, settings.discord);
    app.manage(Discord { presence, settings: Mutex::new(settings), path });
    Ok(())
}

/// Si se muestra en Discord a qué se juega; nada si este build no tiene aplicación de Discord.
#[tauri::command]
pub fn discord_visible(app: AppHandle) -> Option<bool> {
    app.try_state::<Discord>().map(|d| lock(&d.settings).discord)
}

#[tauri::command]
pub fn set_discord_visible(app: AppHandle, visible: bool) -> Result<(), String> {
    let Some(discord) = app.try_state::<Discord>() else { return Ok(()) };
    let mut settings = lock(&discord.settings);
    let changed = Settings { discord: visible };
    let save = || -> std::io::Result<()> {
        if let Some(dir) = discord.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&discord.path, serde_json::to_vec_pretty(&changed)?)
    };
    save().map_err(|e| format!("No se pudo guardar el ajuste: {e}"))?;
    *settings = changed;
    discord.presence.set_visible(visible);
    Ok(())
}

pub fn plugins(builder: Builder<Wry>, context: &Context<Wry>) -> Builder<Wry> {
    let builder = builder
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init());
    if context.config().plugins.0.contains_key("updater") {
        return builder.plugin(tauri_plugin_updater::Builder::new().build());
    }
    builder
}

pub async fn installed(_app: &AppHandle, launcher: &Launcher, id: &str) -> Option<Installed> {
    launcher.library.installed(id).await
}

pub async fn install(
    _app: &AppHandle,
    launcher: &Launcher,
    game: &Game,
    on_progress: &mut (dyn FnMut(Progress) + Send),
) -> Result<(), String> {
    let result = launcher.library.install(game, DEFAULT_CHANNEL, on_progress).await;
    result.map(drop).map_err(|e| e.to_string())
}

pub async fn uninstall(_app: &AppHandle, launcher: &Launcher, id: &str) -> Result<(), String> {
    launcher.library.uninstall(id).await.map_err(|e| e.to_string())
}

pub async fn launch(app: &AppHandle, launcher: &Launcher, game: &Game) -> Result<(), String> {
    let path = launcher.library.executable(&game.id).await.map_err(|e| e.to_string())?;
    let mut command = Command::new(&path);
    if let Some(dir) = path.parent() {
        command.current_dir(dir);
    }
    command.envs(accounts::identity(app, &game.id).await);
    let mut child = command.spawn().map_err(|e| format!("No se pudo abrir el juego: {e}"))?;
    let (app, id) = (app.clone(), game.id.clone());
    lock(&launcher.running).insert(id.clone());
    if let Some(discord) = app.try_state::<Discord>() {
        discord.presence.started(&id, &game.name);
    }
    std::thread::spawn(move || {
        let _ = child.wait();
        lock(&app.state::<Launcher>().running).remove(&id);
        if let Some(discord) = app.try_state::<Discord>() {
            discord.presence.stopped(&id);
        }
        let _ = app.emit("game-exited", id);
    });
    Ok(())
}
