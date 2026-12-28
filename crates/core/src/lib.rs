//! Lógica del launcher sin interfaz: catálogo firmado, descargas e instalación.

pub mod catalog;
pub mod fetch;
pub mod library;

use std::io;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("La firma del catálogo no es válida")]
    BadSignature,
    #[error("El catálogo recibido es más antiguo que el último conocido")]
    StaleCatalog,
    #[error("Los datos publicados no son válidos: {0}")]
    Invalid(String),
    #[error("La descarga llegó dañada")]
    Corrupt,
    #[error("Este juego no está disponible para tu sistema")]
    NotAvailable,
    #[error("El juego no está instalado")]
    NotInstalled,
    #[error("No se pudo descargar: {0}")]
    Network(#[from] reqwest::Error),
    #[error("No se pudo acceder a los archivos: {0}")]
    Io(#[from] io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Sistema actual con el formato que usa el catálogo, por ejemplo `windows-x86_64`.
pub fn current_platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}
