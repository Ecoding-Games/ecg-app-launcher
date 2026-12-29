//! Android: el juego es una aplicación más del teléfono. El launcher descarga el APK
//! verificado y el sistema lo instala, así que el sistema manda sobre lo que hay instalado.

use launcher_core::catalog::Game;
use launcher_core::library::{Installed, Progress, DEFAULT_CHANNEL};
use launcher_core::Error;
use tauri::{AppHandle, Builder, Context, Manager, State, Wry};
use tauri_plugin_android_packages::Packages;

use crate::Launcher;

pub fn plugins(builder: Builder<Wry>, _context: &Context<Wry>) -> Builder<Wry> {
    builder.plugin(tauri_plugin_android_packages::init())
}

fn packages(app: &AppHandle) -> State<'_, Packages<Wry>> {
    app.state()
}

/// `None` si el jugador lo desinstaló desde el teléfono, aunque quede nuestro registro.
pub async fn installed(app: &AppHandle, launcher: &Launcher, id: &str) -> Option<Installed> {
    let library = &launcher.library;
    let package = match library.installed(id).await {
        Some(installed) => installed.package,
        None => library.expected_package(id).await,
    };
    let version = packages(app).version(&package?).await.ok()??;
    let _ = library.confirm(id, &version).await;
    library.installed(id).await
}

pub async fn install(
    app: &AppHandle,
    launcher: &Launcher,
    game: &Game,
    on_progress: &mut (dyn FnMut(Progress) + Send),
) -> Result<(), String> {
    packages(app).allow_installs().await?;
    let library = &launcher.library;
    let staged = library.stage(game, DEFAULT_CHANNEL, on_progress).await.map_err(|e| e.to_string())?;
    let apk = library.staged_executable(&game.id, &staged);
    let result = match (&staged.installed.package, apk.to_str()) {
        (Some(package), Some(apk)) => {
            library.expect(&game.id, &staged).await.map_err(|e| e.to_string())?;
            packages(app).install(package, apk).await
        }
        _ => Err(Error::Invalid("falta el paquete de Android".into()).to_string()),
    };
    if let Err(error) = result {
        library.shelve(&staged).await;
        return Err(error);
    }
    library.discard_files(&staged).await;
    library.activate(&game.id, &staged).await.map_err(|e| e.to_string())
}

pub async fn uninstall(app: &AppHandle, launcher: &Launcher, id: &str) -> Result<(), String> {
    packages(app).uninstall(&package(launcher, id).await?).await?;
    launcher.library.uninstall(id).await.map_err(|e| e.to_string())
}

pub async fn launch(app: &AppHandle, launcher: &Launcher, id: &str) -> Result<(), String> {
    packages(app).launch(&package(launcher, id).await?).await
}

async fn package(launcher: &Launcher, id: &str) -> Result<String, String> {
    let installed = launcher.library.installed(id).await;
    installed.and_then(|i| i.package).ok_or_else(|| Error::NotInstalled.to_string())
}
