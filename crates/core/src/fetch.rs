//! Descargas por HTTP con verificación y reanudación.

use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_util::StreamExt;
use reqwest::{header::RANGE, StatusCode};
use sha2::{Digest, Sha256};
use tokio::fs::{self, OpenOptions};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::catalog::{hex, Blob};
use crate::{Error, Result};

const ATTEMPTS: u32 = 4;
/// Límite para lo que se lee completo en memoria: catálogo, manifiestos y portadas.
const MAX_SMALL: u64 = 16 * 1024 * 1024;

#[derive(Clone)]
pub struct Remote {
    base: String,
    http: reqwest::Client,
}

impl Remote {
    pub fn new(base: &str) -> Result<Self> {
        let local = ["http://127.0.0.1", "http://localhost"].iter().any(|p| base.starts_with(p));
        let http = reqwest::Client::builder()
            .https_only(!local)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(30));
        #[cfg(target_os = "android")]
        let http = http.tls_certs_only(
            webpki_root_certs::TLS_SERVER_ROOT_CERTS
                .iter()
                .map(|der| reqwest::Certificate::from_der(der))
                .collect::<std::result::Result<Vec<_>, _>>()?,
        );
        let http = http.build()?;
        Ok(Self { base: base.trim_end_matches('/').to_owned(), http })
    }

    /// Lee un archivo pequeño completo.
    pub async fn small(&self, name: &str) -> Result<Vec<u8>> {
        let response = self.get(name).send().await?.error_for_status()?;
        let mut data = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            data.extend_from_slice(&chunk?);
            if data.len() as u64 > MAX_SMALL {
                return Err(Error::Corrupt);
            }
        }
        Ok(data)
    }

    pub async fn small_blob(&self, blob: &Blob) -> Result<Vec<u8>> {
        let data = self.small(&blob.sha256).await?;
        if Blob::of(&data) == *blob { Ok(data) } else { Err(Error::Corrupt) }
    }

    /// Descarga `blob` a `dest`. Lo parcial queda en `partial_dir` y se retoma después.
    pub async fn download(
        &self,
        blob: &Blob,
        partial_dir: &Path,
        dest: &Path,
        on_progress: &mut (dyn FnMut(u64) + Send),
    ) -> Result<()> {
        fs::create_dir_all(partial_dir).await?;
        let partial = partial_path(partial_dir, blob);
        let mut attempt = 0;
        loop {
            let error = match self.resume(blob, &partial, on_progress).await {
                Ok(()) => return Ok(fs::rename(&partial, dest).await?),
                Err(e) => e,
            };
            if matches!(error, Error::Corrupt) {
                let _ = fs::remove_file(&partial).await;
            }
            attempt += 1;
            let permanent = match &error {
                Error::Io(_) => true,
                Error::Network(e) => e.status().is_some_and(|s| s.is_client_error()),
                _ => false,
            };
            if permanent || attempt == ATTEMPTS {
                return Err(error);
            }
            tokio::time::sleep(Duration::from_millis(500 << attempt)).await;
        }
    }

    async fn resume(
        &self,
        blob: &Blob,
        partial: &PathBuf,
        on_progress: &mut (dyn FnMut(u64) + Send),
    ) -> Result<()> {
        let mut hasher = Sha256::new();
        let mut have = hash_into(partial, &mut hasher).await?;
        if have > blob.size {
            return Err(Error::Corrupt);
        }
        if have < blob.size {
            let mut request = self.get(&blob.sha256);
            if have > 0 {
                request = request.header(RANGE, format!("bytes={have}-"));
            }
            let response = request.send().await?.error_for_status()?;
            // Un servidor que ignora `Range` responde 200 con el archivo desde el inicio.
            let append = have > 0 && response.status() == StatusCode::PARTIAL_CONTENT;
            if !append {
                have = 0;
                hasher = Sha256::new();
            }
            let mut file = OpenOptions::new()
                .create(true)
                .write(true)
                .append(append)
                .truncate(!append)
                .open(partial)
                .await?;
            on_progress(have);
            let mut stream = response.bytes_stream();
            while let Some(chunk) = stream.next().await {
                let chunk = match chunk {
                    Ok(chunk) => chunk,
                    Err(e) => {
                        file.flush().await?;
                        return Err(e.into());
                    }
                };
                have += chunk.len() as u64;
                if have > blob.size {
                    return Err(Error::Corrupt);
                }
                hasher.update(&chunk);
                file.write_all(&chunk).await?;
                on_progress(have);
            }
            file.sync_all().await?;
        } else {
            // Los archivos vacíos no necesitan descarga.
            OpenOptions::new().create(true).append(true).open(partial).await?;
        }
        if hex(&hasher.finalize()) == blob.sha256 { Ok(()) } else { Err(Error::Corrupt) }
    }

    fn get(&self, name: &str) -> reqwest::RequestBuilder {
        self.http.get(format!("{}/{name}", self.base))
    }
}

pub(crate) fn partial_path(dir: &Path, blob: &Blob) -> PathBuf {
    dir.join(format!("{}.part", blob.sha256))
}

/// Añade un archivo al hash y devuelve su tamaño; un archivo ausente cuenta como vacío.
pub(crate) async fn hash_into(path: &Path, hasher: &mut Sha256) -> Result<u64> {
    let mut file = match fs::File::open(path).await {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e.into()),
    };
    let mut buffer = vec![0; 256 * 1024];
    let mut total = 0;
    loop {
        let read = file.read(&mut buffer).await?;
        if read == 0 {
            return Ok(total);
        }
        hasher.update(&buffer[..read]);
        total += read as u64;
    }
}
