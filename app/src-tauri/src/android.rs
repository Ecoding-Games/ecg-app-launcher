//! Android: el juego es una aplicación más del teléfono. El launcher descarga el APK
//! verificado y el sistema lo instala, así que el sistema manda sobre lo que hay instalado.

use launcher_core::catalog::Game;
use launcher_core::library::{Installed, Library, Progress, DEFAULT_CHANNEL};
use launcher_core::{current_platform, Error};
use semver::Version;
use tauri::{AppHandle, Builder, Context, Manager, State, Wry};
use tauri_plugin_android_packages::Packages;

use crate::{Launcher, CATALOG_PUBLIC_KEY, CATALOG_URL};

/// eGames se publica en un catálogo propio, firmado con la misma clave que el de los juegos.
const SELF_ID: &str = "egames";

pub fn plugins(builder: Builder<Wry>, _context: &Context<Wry>) -> Builder<Wry> {
    builder.plugin(tauri_plugin_android_packages::init())
}

pub fn setup(_app: &AppHandle) -> tauri::Result<()> {
    Ok(())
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
    install_from(app, &launcher.library, game, on_progress).await
}

async fn install_from(
    app: &AppHandle,
    library: &Library,
    game: &Game,
    on_progress: &mut (dyn FnMut(Progress) + Send),
) -> Result<(), String> {
    packages(app).allow_installs().await?;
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

pub async fn launch(app: &AppHandle, launcher: &Launcher, game: &Game) -> Result<(), String> {
    packages(app).launch(&package(launcher, &game.id).await?).await
}

async fn package(launcher: &Launcher, id: &str) -> Result<String, String> {
    let installed = launcher.library.installed(id).await;
    installed.and_then(|i| i.package).ok_or_else(|| Error::NotInstalled.to_string())
}

fn own_library(app: &AppHandle) -> Result<Library, String> {
    let root = app.path().app_local_data_dir().map_err(|e| e.to_string())?.join(SELF_ID);
    let url = format!("{CATALOG_URL}/egames-android");
    Library::new(root, &url, CATALOG_PUBLIC_KEY).map_err(|e| e.to_string())
}

async fn newer_launcher(app: &AppHandle, library: &Library) -> Result<Option<(Game, String)>, String> {
    let catalog = library.refresh().await.map_err(|e| e.to_string())?.catalog;
    let game = catalog.game(SELF_ID).ok_or_else(|| Error::NotAvailable.to_string())?;
    let version = game.build(DEFAULT_CHANNEL, &current_platform()).map(|(version, ..)| version.to_owned());
    let current = &app.package_info().version;
    Ok(version.filter(|v| v.parse().is_ok_and(|v: Version| v > *current)).map(|v| (game.clone(), v)))
}

/// Versión nueva de eGames, si hay.
#[tauri::command]
pub async fn launcher_update(app: AppHandle, launcher: State<'_, Launcher>) -> Result<Option<String>, String> {
    let _guard = launcher.files.lock().await;
    let library = own_library(&app)?;
    let newer = newer_launcher(&app, &library).await?;
    if newer.is_none() {
        // Al actualizarse, Android cierra eGames y no da tiempo de borrar el APK.
        library.clear().await;
    }
    Ok(newer.map(|(_, version)| version))
}

/// Android cierra eGames al reemplazarlo: si sale bien, esta función no termina.
#[tauri::command]
pub async fn update_launcher(app: AppHandle, launcher: State<'_, Launcher>) -> Result<(), String> {
    let _guard = launcher.files.lock().await;
    let library = own_library(&app)?;
    let Some((game, _)) = newer_launcher(&app, &library).await? else { return Ok(()) };
    install_from(&app, &library, &game, &mut |_| ()).await
}
