//! Formato del catálogo y de los manifiestos.
//!
//! La firma cubre el catálogo; el catálogo contiene el hash de cada manifiesto
//! y cada manifiesto el hash de sus archivos. Así, una sola firma protege todo.

use std::collections::BTreeMap;

use minisign_verify::{PublicKey, Signature};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{Error, Result};

pub const SCHEMA: u32 = 1;
pub const CATALOG_FILE: &str = "catalog.json";

/// Catálogo y firma viajan en un solo archivo para que nunca queden desparejados.
#[derive(Serialize, Deserialize)]
pub struct SignedCatalog {
    pub content: String,
    pub signature: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Catalog {
    pub schema: u32,
    /// Sube con cada publicación. Impide que se reenvíe un catálogo antiguo.
    pub sequence: u64,
    pub games: Vec<Game>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Game {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub cover: Option<Blob>,
    /// Canal (`stable`, `beta`) a versión publicada.
    pub channels: BTreeMap<String, String>,
    pub versions: BTreeMap<String, Version>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Version {
    #[serde(default)]
    pub notes: String,
    /// Plataforma a manifiesto.
    pub builds: BTreeMap<String, Blob>,
}

/// Archivo remoto identificado por su contenido. Su nombre en el servidor es el hash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blob {
    pub sha256: String,
    pub size: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub executable: String,
    /// Identificador del paquete; solo en Android, donde `executable` es el APK.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    pub files: Vec<FileEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FileEntry {
    pub path: String,
    #[serde(flatten)]
    pub blob: Blob,
}

impl Blob {
    pub fn of(data: &[u8]) -> Self {
        Self { sha256: hex(&Sha256::digest(data)), size: data.len() as u64 }
    }

    pub fn validate(&self) -> Result<()> {
        let ok = self.sha256.len() == 64
            && self.sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if ok { Ok(()) } else { Err(invalid("hash", &self.sha256)) }
    }
}

impl SignedCatalog {
    pub fn verify(&self, public_key: &str) -> Result<Catalog> {
        let key = PublicKey::from_base64(public_key).map_err(|_| Error::BadSignature)?;
        let signature = Signature::decode(&self.signature).map_err(|_| Error::BadSignature)?;
        key.verify(self.content.as_bytes(), &signature, false)
            .map_err(|_| Error::BadSignature)?;
        let catalog: Catalog = parse(self.content.as_bytes())?;
        catalog.validate()?;
        Ok(catalog)
    }
}

impl Catalog {
    pub fn game(&self, id: &str) -> Option<&Game> {
        self.games.iter().find(|g| g.id == id)
    }

    pub fn validate(&self) -> Result<()> {
        if self.schema != SCHEMA {
            return Err(Error::Invalid("hace falta actualizar el launcher".into()));
        }
        for game in &self.games {
            check_name("id de juego", &game.id)?;
            if let Some(cover) = &game.cover {
                cover.validate()?;
            }
            for (version, data) in &game.versions {
                check_name("versión", version)?;
                data.builds.values().try_for_each(Blob::validate)?;
            }
        }
        Ok(())
    }
}

impl Game {
    /// Versión y build que corresponden a un canal en una plataforma.
    pub fn build(&self, channel: &str, platform: &str) -> Option<(&str, &Version, &Blob)> {
        let version = self.channels.get(channel)?;
        let data = self.versions.get(version)?;
        Some((version, data, data.builds.get(platform)?))
    }
}

impl Manifest {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let manifest: Self = parse(data)?;
        for file in &manifest.files {
            check_path(&file.path)?;
            file.blob.validate()?;
        }
        if !manifest.files.iter().any(|f| f.path == manifest.executable) {
            return Err(invalid("ejecutable", &manifest.executable));
        }
        Ok(manifest)
    }
}

/// Nombres que terminan siendo carpetas: solo caracteres seguros en cualquier sistema.
pub fn check_name(what: &str, name: &str) -> Result<()> {
    let ok = name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && !name.ends_with('.')
        && name.len() <= 64
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b));
    if ok { Ok(()) } else { Err(invalid(what, name)) }
}

/// Rechaza rutas que podrían escribir fuera de la carpeta del juego.
pub fn check_path(path: &str) -> Result<()> {
    let bad = |part: &str| {
        part.is_empty()
            || part.ends_with(['.', ' '])
            || part.chars().any(|c| c.is_control() || r#"\:*?"<>|"#.contains(c))
    };
    if path.split('/').any(bad) { Err(invalid("ruta", path)) } else { Ok(()) }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn parse<T: for<'a> Deserialize<'a>>(data: &[u8]) -> Result<T> {
    serde_json::from_slice(data).map_err(|e| Error::Invalid(e.to_string()))
}

fn invalid(what: &str, value: &str) -> Error {
    Error::Invalid(format!("{what} «{value}»"))
}
