//! Instala, abre y quita aplicaciones de Android. En otros sistemas queda vacío.
#![cfg(target_os = "android")]

use serde::{Deserialize, Serialize};
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{Manager, Runtime};

pub struct Packages<R: Runtime>(PluginHandle<R>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Target<'a> {
    package_name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<&'a str>,
}

#[derive(Deserialize)]
struct Version {
    version: Option<String>,
}

impl<R: Runtime> Packages<R> {
    /// Pide al jugador el permiso para instalar aplicaciones, si todavía no lo dio.
    pub async fn allow_installs(&self) -> Result<(), String> {
        self.call("allowInstalls", "", None).await
    }

    /// Instala o actualiza. Termina cuando el sistema confirma o el jugador cancela.
    pub async fn install(&self, package: &str, apk: &str) -> Result<(), String> {
        self.call::<()>("install", package, Some(apk)).await
    }

    pub async fn uninstall(&self, package: &str) -> Result<(), String> {
        self.call::<()>("uninstall", package, None).await
    }

    pub async fn launch(&self, package: &str) -> Result<(), String> {
        self.call::<()>("launch", package, None).await
    }

    /// Versión instalada en el teléfono, sin importar quién la instaló.
    pub async fn version(&self, package: &str) -> Result<Option<String>, String> {
        Ok(self.call::<Version>("version", package, None).await?.version)
    }

    async fn call<T: serde::de::DeserializeOwned + Send + 'static>(
        &self,
        command: &str,
        package_name: &str,
        path: Option<&str>,
    ) -> Result<T, String> {
        use tauri::plugin::mobile::PluginInvokeError::InvokeRejected;
        self.0
            .run_mobile_plugin_async(command, Target { package_name, path })
            .await
            .map_err(|error| match error {
                InvokeRejected(reason) => reason.message.unwrap_or_default(),
                other => other.to_string(),
            })
    }
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("android-packages")
        .setup(|app, api| {
            let handle = api.register_android_plugin("pe.ecoding.packages", "PackagesPlugin")?;
            app.manage(Packages(handle));
            Ok(())
        })
        .build()
}
