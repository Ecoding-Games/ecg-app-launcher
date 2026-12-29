//! Juegos instalados en esta PC.
//!
//! ```text
//! <raíz>/catalog.json                    último catálogo aceptado
//! <raíz>/downloads/<hash>.part           descargas a medias
//! <raíz>/games/<id>/installed.json       carpeta activa
//! <raíz>/games/<id>/<versión>-<marca>/   archivos del juego
//! ```
//!
//! Cada instalación se prepara en una carpeta nueva. El cambio de versión es
//! reemplazar `installed.json`, así que un corte a medias deja la versión anterior.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::fs;

use crate::catalog::{hex, Blob, Catalog, Game, Manifest, SignedCatalog, CATALOG_FILE};
use crate::fetch::{hash_into, partial_path, Remote};
use crate::{current_platform, Error, Result};

pub const DEFAULT_CHANNEL: &str = "stable";
const INSTALLED_FILE: &str = "installed.json";
const PENDING_FILE: &str = "pending.json";

pub struct Library {
    root: PathBuf,
    remote: Remote,
    public_key: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Installed {
    pub version: String,
    /// Hash del manifiesto instalado.
    pub build: String,
    pub dir: String,
    pub executable: String,
    /// Paquete de Android; en los demás sistemas no existe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
}

/// Versión descargada y verificada que todavía no es la activa.
pub struct Staged {
    pub installed: Installed,
    files: Vec<(PathBuf, Blob)>,
}

/// Versión entregada al instalador de Android, a la espera de que termine.
#[derive(Serialize, Deserialize)]
struct Pending {
    installed: Installed,
    blobs: Vec<Blob>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

pub struct Refreshed {
    pub catalog: Catalog,
    /// Verdadero si no hubo conexión y se usa la copia guardada.
    pub offline: bool,
}

impl Library {
    pub fn new(root: impl Into<PathBuf>, base_url: &str, public_key: &str) -> Result<Self> {
        Ok(Self {
            root: root.into(),
            remote: Remote::new(base_url)?,
            public_key: public_key.to_owned(),
        })
    }

    /// Trae el catálogo publicado; sin conexión, devuelve el último guardado.
    pub async fn refresh(&self) -> Result<Refreshed> {
        let path = self.root.join(CATALOG_FILE);
        let cached = match fs::read(&path).await {
            Ok(data) => self.open_catalog(&data).ok(),
            Err(_) => None,
        };
        let data = match self.remote.small(CATALOG_FILE).await {
            Ok(data) => data,
            Err(error) => {
                return cached.map(|catalog| Refreshed { catalog, offline: true }).ok_or(error)
            }
        };
        let catalog = self.open_catalog(&data)?;
        if cached.is_some_and(|c| c.sequence > catalog.sequence) {
            return Err(Error::StaleCatalog);
        }
        fs::create_dir_all(&self.root).await?;
        write_atomic(&path, &data).await?;
        Ok(Refreshed { catalog, offline: false })
    }

    fn open_catalog(&self, data: &[u8]) -> Result<Catalog> {
        serde_json::from_slice::<SignedCatalog>(data)
            .map_err(|e| Error::Invalid(e.to_string()))?
            .verify(&self.public_key)
    }

    pub async fn cover(&self, blob: &Blob) -> Result<Vec<u8>> {
        let path = self.root.join("covers").join(&blob.sha256);
        if let Ok(data) = fs::read(&path).await {
            if Blob::of(&data) == *blob {
                return Ok(data);
            }
        }
        let data = self.remote.small_blob(blob).await?;
        fs::create_dir_all(self.root.join("covers")).await?;
        write_atomic(&path, &data).await?;
        Ok(data)
    }

    pub async fn installed(&self, id: &str) -> Option<Installed> {
        let game_dir = self.game_dir(id);
        let data = fs::read(game_dir.join(INSTALLED_FILE)).await.ok()?;
        let installed: Installed = serde_json::from_slice(&data).ok()?;
        fs::try_exists(game_dir.join(&installed.dir)).await.ok()?.then_some(installed)
    }

    /// Ruta absoluta del ejecutable instalado.
    pub async fn executable(&self, id: &str) -> Result<PathBuf> {
        let installed = self.installed(id).await.ok_or(Error::NotInstalled)?;
        Ok(self.game_dir(id).join(installed.dir).join(installed.executable))
    }

    /// Instala, actualiza o repara.
    pub async fn install(
        &self,
        game: &Game,
        channel: &str,
        on_progress: &mut (dyn FnMut(Progress) + Send),
    ) -> Result<Installed> {
        let staged = self.stage(game, channel, on_progress).await?;
        self.activate(&game.id, &staged).await?;
        Ok(staged.installed)
    }

    /// Prepara la versión publicada: solo descarga los archivos que faltan o cambiaron.
    pub async fn stage(
        &self,
        game: &Game,
        channel: &str,
        on_progress: &mut (dyn FnMut(Progress) + Send),
    ) -> Result<Staged> {
        let platform = current_platform();
        let (version, _, build) = game.build(channel, &platform).ok_or(Error::NotAvailable)?;
        let manifest = Manifest::parse(&self.remote.small_blob(build).await?)?;

        let game_dir = self.game_dir(&game.id);
        let previous = self.installed(&game.id).await;
        // Restos de una instalación interrumpida.
        self.clean(&game.id, previous.as_ref()).await;

        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
        let dir = format!("{version}-{stamp}");
        let target = game_dir.join(&dir);
        fs::create_dir_all(&target).await?;

        let mut missing = Vec::new();
        for file in &manifest.files {
            let dest = target.join(&file.path);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).await?;
            }
            let reused = match &previous {
                Some(old) => {
                    copy_if_match(&game_dir.join(&old.dir).join(&file.path), &dest, &file.blob)
                        .await?
                }
                None => false,
            };
            if !reused {
                missing.push((file, dest));
            }
        }

        let total = missing.iter().map(|(file, _)| file.blob.size).sum();
        let downloads = self.root.join("downloads");
        let mut before = 0;
        on_progress(Progress { done: 0, total });
        for (file, dest) in &missing {
            self.remote
                .download(&file.blob, &downloads, dest, &mut |bytes| {
                    on_progress(Progress { done: before + bytes, total })
                })
                .await?;
            before += file.blob.size;
        }
        make_executable(&target.join(&manifest.executable)).await?;

        let installed = Installed {
            version: version.to_owned(),
            build: build.sha256.clone(),
            dir,
            executable: manifest.executable,
            package: manifest.package,
        };
        let files = manifest.files.into_iter().map(|f| (target.join(f.path), f.blob)).collect();
        Ok(Staged { installed, files })
    }

    /// Ruta absoluta del ejecutable (o APK) de una versión preparada.
    pub fn staged_executable(&self, id: &str, staged: &Staged) -> PathBuf {
        self.game_dir(id).join(&staged.installed.dir).join(&staged.installed.executable)
    }

    /// Convierte la versión preparada en la activa.
    pub async fn activate(&self, id: &str, staged: &Staged) -> Result<()> {
        let record = serde_json::to_vec_pretty(&staged.installed).map_err(std::io::Error::from)?;
        write_atomic(&self.game_dir(id).join(INSTALLED_FILE), &record).await?;
        let _ = fs::remove_file(self.game_dir(id).join(PENDING_FILE)).await;
        self.clean(id, Some(&staged.installed)).await;
        Ok(())
    }

    /// Anota la versión que se entrega al instalador de Android. Algunos teléfonos terminan de
    /// instalar después de avisar que se canceló, o cuando el launcher ya se cerró.
    pub async fn expect(&self, id: &str, staged: &Staged) -> Result<()> {
        let blobs = staged.files.iter().map(|(_, blob)| blob.clone()).collect();
        let pending = Pending { installed: staged.installed.clone(), blobs };
        let record = serde_json::to_vec_pretty(&pending).map_err(std::io::Error::from)?;
        write_atomic(&self.game_dir(id).join(PENDING_FILE), &record).await
    }

    pub async fn expected_package(&self, id: &str) -> Option<String> {
        self.pending(id).await?.installed.package
    }

    async fn pending(&self, id: &str) -> Option<Pending> {
        serde_json::from_slice(&fs::read(self.game_dir(id).join(PENDING_FILE)).await.ok()?).ok()
    }

    /// Da por activa la versión anotada si es la que el teléfono dice tener.
    pub async fn confirm(&self, id: &str, version: &str) -> Result<()> {
        let game_dir = self.game_dir(id);
        let Some(Pending { installed, blobs }) = self.pending(id).await else { return Ok(()) };
        if installed.version != version {
            return Ok(());
        }
        fs::create_dir_all(game_dir.join(&installed.dir)).await?;
        self.activate(id, &Staged { installed, files: Vec::new() }).await?;
        for blob in &blobs {
            let _ = fs::remove_file(partial_path(&self.root.join("downloads"), blob)).await;
        }
        Ok(())
    }

    /// Android guarda su propia copia del APK: borrar la nuestra evita ocupar el doble.
    pub async fn discard_files(&self, staged: &Staged) {
        for (path, _) in &staged.files {
            let _ = fs::remove_file(path).await;
        }
    }

    /// Devuelve los archivos a la carpeta de descargas, para no bajarlos otra vez
    /// si el jugador cancela la instalación y luego se arrepiente.
    pub async fn shelve(&self, staged: &Staged) {
        let downloads = self.root.join("downloads");
        for (path, blob) in &staged.files {
            let _ = fs::rename(path, partial_path(&downloads, blob)).await;
        }
    }

    /// Borra los archivos del juego. Las partidas viven en `user://` y no se tocan.
    pub async fn uninstall(&self, id: &str) -> Result<()> {
        let game_dir = self.game_dir(id);
        match fs::remove_file(game_dir.join(INSTALLED_FILE)).await {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Error::NotInstalled),
            other => other?,
        }
        Ok(fs::remove_dir_all(game_dir).await?)
    }

    /// Borra descargas y versiones preparadas; conserva el catálogo.
    pub async fn clear(&self) {
        for folder in ["games", "downloads"] {
            let _ = fs::remove_dir_all(self.root.join(folder)).await;
        }
    }

    /// Elimina versiones que ya no están activas. Si Windows tiene un archivo en uso,
    /// queda pendiente para la próxima vez.
    async fn clean(&self, id: &str, keep: Option<&Installed>) {
        let Ok(mut entries) = fs::read_dir(self.game_dir(id)).await else { return };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let is_dir = entry.file_type().await.is_ok_and(|t| t.is_dir());
            if is_dir && keep.is_none_or(|k| entry.file_name() != k.dir.as_str()) {
                let _ = fs::remove_dir_all(entry.path()).await;
            }
        }
    }

    fn game_dir(&self, id: &str) -> PathBuf {
        self.root.join("games").join(id)
    }
}

async fn copy_if_match(from: &Path, to: &Path, blob: &Blob) -> Result<bool> {
    if !fs::metadata(from).await.is_ok_and(|m| m.is_file() && m.len() == blob.size) {
        return Ok(false);
    }
    fs::copy(from, to).await?;
    // Se verifica la copia, no el original: es lo que se va a ejecutar.
    let mut hasher = Sha256::new();
    hash_into(to, &mut hasher).await?;
    if hex(&hasher.finalize()) == blob.sha256 {
        return Ok(true);
    }
    fs::remove_file(to).await?;
    Ok(false)
}

async fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let temp = path.with_extension("tmp");
    fs::write(&temp, data).await?;
    fs::File::options().write(true).open(&temp).await?.sync_all().await?;
    Ok(fs::rename(&temp, path).await?)
}

#[cfg(unix)]
async fn make_executable(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    Ok(fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).await?)
}

#[cfg(not(unix))]
async fn make_executable(_path: &Path) -> Result<()> {
    Ok(())
}
