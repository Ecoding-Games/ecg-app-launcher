//! Windows: el juego es una carpeta que administra el launcher.

use std::process::Command;

use launcher_core::catalog::Game;
use launcher_core::library::{Installed, Progress, DEFAULT_CHANNEL};
use tauri::{AppHandle, Builder, Context, Emitter, Manager, Wry};

use crate::{lock, Launcher};

pub fn plugins(builder: Builder<Wry>, context: &Context<Wry>) -> Builder<Wry> {
    let builder = builder
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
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

pub async fn launch(app: &AppHandle, launcher: &Launcher, id: &str) -> Result<(), String> {
    let path = launcher.library.executable(id).await.map_err(|e| e.to_string())?;
    let mut command = Command::new(&path);
    if let Some(dir) = path.parent() {
        command.current_dir(dir);
    }
    let mut child = command.spawn().map_err(|e| format!("No se pudo abrir el juego: {e}"))?;
    let (app, id) = (app.clone(), id.to_owned());
    lock(&launcher.running).insert(id.clone());
    std::thread::spawn(move || {
        let _ = child.wait();
        lock(&app.state::<Launcher>().running).remove(&id);
        let _ = app.emit("game-exited", id);
    });
    Ok(())
}
