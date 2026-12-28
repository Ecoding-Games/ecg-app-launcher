#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::HashSet;
use std::process::Command;
use std::sync::{Mutex, MutexGuard, PoisonError};

use base64::{engine::general_purpose::STANDARD, Engine};
use launcher_core::catalog::{Catalog, Game};
use launcher_core::library::{Library, DEFAULT_CHANNEL};
use launcher_core::{current_platform, Error};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

/// Se fijan al compilar; los valores por defecto sirven para desarrollo local.
const CATALOG_URL: &str = match option_env!("CATALOG_URL") {
    Some(url) => url,
    None => "http://127.0.0.1:8800",
};
const CATALOG_PUBLIC_KEY: &str = match option_env!("CATALOG_PUBLIC_KEY") {
    Some(key) => key,
    None => "",
};

struct Launcher {
    library: Library,
    catalog: Mutex<Catalog>,
    running: Mutex<HashSet<String>>,
    /// Una sola operación de archivos a la vez.
    files: tokio::sync::Mutex<()>,
}

impl Launcher {
    fn game(&self, id: &str) -> Result<Game, String> {
        lock(&self.catalog).game(id).cloned().ok_or_else(|| Error::NotAvailable.to_string())
    }

    fn ensure_closed(&self, id: &str) -> Result<(), String> {
        if lock(&self.running).contains(id) {
            return Err("Cierra el juego antes de continuar".into());
        }
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LibraryView {
    games: Vec<GameView>,
    offline: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GameView {
    id: String,
    name: String,
    description: String,
    cover: Option<String>,
    version: Option<String>,
    notes: String,
    installed: Option<String>,
    update_available: bool,
    running: bool,
}

#[derive(Clone, Serialize)]
struct ProgressEvent<'a> {
    id: &'a str,
    done: u64,
    total: u64,
}

#[tauri::command]
async fn library(launcher: State<'_, Launcher>) -> Result<LibraryView, String> {
    let refreshed = launcher.library.refresh().await.map_err(|e| e.to_string())?;
    let platform = current_platform();
    let mut games = Vec::new();
    for game in &refreshed.catalog.games {
        let published = game.build(DEFAULT_CHANNEL, &platform);
        let installed = launcher.library.installed(&game.id).await;
        // Una portada que no carga no debe ocultar el juego.
        let cover = match &game.cover {
            Some(blob) => launcher.library.cover(blob).await.ok().map(|data| data_url(&data)),
            None => None,
        };
        games.push(GameView {
            id: game.id.clone(),
            name: game.name.clone(),
            description: game.description.clone(),
            cover,
            version: published.map(|(version, ..)| version.to_owned()),
            notes: published.map(|(_, data, _)| data.notes.clone()).unwrap_or_default(),
            // Cualquier diferencia cuenta, también volver a una versión anterior.
            update_available: match (&installed, published) {
                (Some(installed), Some((.., build))) => installed.build != build.sha256,
                _ => false,
            },
            installed: installed.map(|i| i.version),
            running: lock(&launcher.running).contains(&game.id),
        });
    }
    *lock(&launcher.catalog) = refreshed.catalog;
    Ok(LibraryView { games, offline: refreshed.offline })
}

#[tauri::command]
async fn install(app: AppHandle, launcher: State<'_, Launcher>, id: String) -> Result<(), String> {
    let _guard = launcher.files.lock().await;
    launcher.ensure_closed(&id)?;
    let game = launcher.game(&id)?;
    let mut last_percent = None;
    let mut report = |p: launcher_core::library::Progress| {
        let percent = (p.done * 200).checked_div(p.total);
        if percent != last_percent {
            last_percent = percent;
            let _ = app.emit("progress", ProgressEvent { id: &id, done: p.done, total: p.total });
        }
    };
    let result = launcher.library.install(&game, DEFAULT_CHANNEL, &mut report).await;
    result.map(drop).map_err(|e| e.to_string())
}

#[tauri::command]
async fn uninstall(launcher: State<'_, Launcher>, id: String) -> Result<(), String> {
    let _guard = launcher.files.lock().await;
    launcher.ensure_closed(&id)?;
    launcher.game(&id)?;
    launcher.library.uninstall(&id).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn launch(app: AppHandle, launcher: State<'_, Launcher>, id: String) -> Result<(), String> {
    let _guard = launcher.files.lock().await;
    launcher.ensure_closed(&id)?;
    launcher.game(&id)?;
    let path = launcher.library.executable(&id).await.map_err(|e| e.to_string())?;
    let mut command = Command::new(&path);
    if let Some(dir) = path.parent() {
        command.current_dir(dir);
    }
    let mut child = command.spawn().map_err(|e| format!("No se pudo abrir el juego: {e}"))?;
    lock(&launcher.running).insert(id.clone());
    std::thread::spawn(move || {
        let _ = child.wait();
        lock(&app.state::<Launcher>().running).remove(&id);
        let _ = app.emit("game-exited", id);
    });
    Ok(())
}

/// El actualizador solo existe en los builds oficiales, que incluyen su configuración.
#[tauri::command]
fn updater_enabled(app: AppHandle) -> bool {
    app.config().plugins.0.contains_key("updater")
}

fn data_url(data: &[u8]) -> String {
    let mime = match data {
        [0x89, b'P', ..] => "image/png",
        [0xff, 0xd8, ..] => "image/jpeg",
        _ => "image/webp",
    };
    format!("data:{mime};base64,{}", STANDARD.encode(data))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn main() {
    let context = tauri::generate_context!();
    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_process::init());
    if context.config().plugins.0.contains_key("updater") {
        builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    }
    builder
        .setup(|app| {
            let root = app.path().app_local_data_dir()?;
            app.manage(Launcher {
                library: Library::new(root, CATALOG_URL, CATALOG_PUBLIC_KEY)?,
                catalog: Mutex::default(),
                running: Mutex::default(),
                files: tokio::sync::Mutex::default(),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            library, install, uninstall, launch, updater_enabled
        ])
        .run(context)
        .expect("no se pudo iniciar el launcher");
}
