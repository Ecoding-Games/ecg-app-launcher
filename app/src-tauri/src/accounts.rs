//! Cuenta de jugador: une la interfaz, el navegador y los juegos con el servicio de cuentas.

use account::{Account, Entry, Profile};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_opener::OpenerExt;

/// Sin esta dirección, el launcher no ofrece cuentas.
const ACCOUNTS_URL: Option<&str> = option_env!("ACCOUNTS_URL");

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    profile: Option<Profile>,
}

/// Las cuentas son opcionales: si algo falla aquí, el launcher sigue sin ellas.
pub fn setup(app: &AppHandle) {
    let Some(base) = ACCOUNTS_URL else { return };
    let entry = Entry::new(&app.config().identifier, "cuenta").map_err(|e| e.to_string());
    match entry.and_then(|entry| Account::new(base, entry).map_err(|e| e.to_string())) {
        Ok(account) => app.manage(account),
        Err(e) => {
            eprintln!("Sin cuentas: {e}");
            return;
        }
    };
    // El instalador ya registra egames://; esto lo repara y sirve para builds sin instalar.
    if let Err(e) = app.deep_link().register_all() {
        eprintln!("No se pudo registrar egames://: {e}");
    }
    let handle = app.clone();
    app.deep_link().on_open_url(move |event| {
        for link in event.urls() {
            tauri::async_runtime::spawn(finish(handle.clone(), link.to_string()));
        }
    });
    tauri::async_runtime::spawn(refresh(app.clone()));
}

async fn finish(app: AppHandle, link: String) {
    match app.state::<Account>().finish_sign_in(&link).await {
        Ok(profile) => changed(&app, Some(profile)),
        Err(e) => drop(app.emit("account-error", e.to_string())),
    }
}

/// Al abrir: por si el apodo cambió en otra PC o la cuenta ya no existe. Sin internet no hace nada.
async fn refresh(app: AppHandle) {
    if let Ok(profile) = app.state::<Account>().refresh().await {
        changed(&app, profile);
    }
}

fn changed(app: &AppHandle, profile: Option<Profile>) {
    let _ = app.emit("account", View { profile });
}

/// Variables con las que el juego sabe a quién pertenece la partida.
pub async fn identity(app: &AppHandle, game: &str) -> Vec<(&'static str, String)> {
    let Some(account) = app.try_state::<Account>() else { return Vec::new() };
    match account.ticket(game).await {
        Some(ticket) => vec![("EGAMES_CUENTAS", account.base().to_owned()), ("EGAMES_BOLETO", ticket)],
        // Sin cuenta lista, el juego debe olvidar la que recordaba. Si solo falló la red, no.
        None if account.profile().is_none_or(|p| p.nickname.is_none()) => vec![("EGAMES_BOLETO", "ninguno".to_owned())],
        None => Vec::new(),
    }
}

/// Nada si este build no ofrece cuentas.
#[tauri::command]
pub fn account(app: AppHandle) -> Option<View> {
    app.try_state::<Account>().map(|a| View { profile: a.profile() })
}

#[tauri::command]
pub fn sign_in(app: AppHandle, account: State<'_, Account>) -> Result<(), String> {
    let page = account.start_sign_in();
    app.opener().open_url(page, None::<&str>).map_err(|e| format!("No se pudo abrir el navegador: {e}"))
}

#[tauri::command]
pub async fn set_profile(account: State<'_, Account>, nickname: String, avatar: String) -> Result<Profile, String> {
    account.set_profile(&nickname, &avatar).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn sign_out(account: State<'_, Account>) -> Result<(), String> {
    account.sign_out().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_account(account: State<'_, Account>) -> Result<(), String> {
    account.delete().await.map_err(|e| e.to_string())
}
