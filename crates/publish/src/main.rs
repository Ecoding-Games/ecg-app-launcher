//! Herramienta del equipo para publicar juegos en el catálogo firmado.

use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use clap::{Args, Parser, Subcommand};
use launcher_core::catalog::{
    Blob, Catalog, FileEntry, Game, Manifest, SignedCatalog, Version, CATALOG_FILE, SCHEMA,
};
use minisign::{KeyAlgorithm, KeyPair, PublicKey, SecretKey, SecretKeyBox};
use serde::Deserialize;

#[derive(Parser)]
#[command(about = "Publica juegos en el catálogo del launcher")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Crea las claves que firman el catálogo (catalog.key) y el launcher (launcher.key)
    Keygen {
        /// Carpeta donde guardarlas
        #[arg(long, default_value = ".")]
        out: PathBuf,
    },
    /// Agrega una versión exportada de un juego
    Add(Add),
    /// Apunta un canal a una versión ya publicada (sirve para volver atrás)
    Channel {
        #[command(flatten)]
        target: Target,
        #[arg(long)]
        game: String,
        #[arg(long)]
        version: String,
        #[arg(long, default_value = "stable")]
        channel: String,
    },
}

#[derive(Args)]
struct Target {
    /// Carpeta con catalog.json; ahí se escriben los archivos por subir
    #[arg(long, default_value = "dist")]
    dist: PathBuf,
    /// Contenido de la clave privada
    #[arg(long, env = "CATALOG_PRIVATE_KEY", hide_env_values = true)]
    key: Option<String>,
    /// Archivo con la clave privada
    #[arg(long, conflicts_with = "key")]
    key_file: Option<PathBuf>,
}

#[derive(Args)]
struct Add {
    #[command(flatten)]
    target: Target,
    /// Ficha del juego (launcher.json)
    #[arg(long)]
    meta: PathBuf,
    #[arg(long)]
    version: String,
    #[arg(long, default_value = "windows-x86_64")]
    platform: String,
    /// Carpeta exportada desde Godot
    #[arg(long)]
    build: PathBuf,
    /// Ejecutable dentro de esa carpeta
    #[arg(long)]
    executable: String,
    /// Identificador del paquete, solo para Android (por ejemplo pe.ecoding.mijuego)
    #[arg(long, required_if_eq("platform", "android-aarch64"))]
    package: Option<String>,
    #[arg(long, default_value = "")]
    notes: String,
    #[arg(long, default_value = "stable")]
    channel: String,
}

#[derive(Deserialize)]
struct Meta {
    id: String,
    name: String,
    #[serde(default)]
    description: String,
    /// Imagen relativa a launcher.json
    cover: Option<PathBuf>,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Keygen { out } => keygen(&out),
        Command::Add(args) => add(args),
        Command::Channel { target, game, version, channel } => {
            let mut store = Store::open(&target)?;
            let entry = store.catalog.games.iter_mut().find(|g| g.id == game);
            let entry = entry.with_context(|| format!("No existe el juego {game}"))?;
            ensure!(entry.versions.contains_key(&version), "No existe la versión {version}");
            entry.channels.insert(channel.clone(), version.clone());
            store.save()?;
            println!("{game}: {channel} apunta a {version}");
            Ok(())
        }
    }
}

fn keygen(out: &Path) -> Result<()> {
    let (catalog, launcher) = (out.join("catalog.key"), out.join("launcher.key"));
    for path in [&catalog, &launcher] {
        ensure!(!path.exists(), "{} ya existe; no se sobrescribe", path.display());
    }
    let pair = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519)?;
    write_private(&catalog, &pair.sk.to_box(None)?.to_string())?;
    println!("CATALOG_PUBLIC_KEY = {}", pair.pk.to_base64());

    // Tauri espera la clave cifrada, aunque sea sin contraseña, y en base64.
    let pair = KeyPair::generate_encrypted_keypair(KeyAlgorithm::Ed25519, Some(String::new()))?;
    write_private(&launcher, &STANDARD.encode(pair.sk.to_box(None)?.to_string()))?;
    println!("UPDATER_PUBLIC_KEY = {}", STANDARD.encode(pair.pk.to_box()?.to_string()));

    println!("\nLas claves privadas quedaron en {} y {}.", catalog.display(), launcher.display());
    println!("Guarda una copia segura y no las compartas. Las públicas sí se pueden compartir.");
    Ok(())
}

fn write_private(path: &Path, content: &str) -> Result<()> {
    use std::io::Write;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    Ok(options.open(path)?.write_all(content.as_bytes())?)
}

fn add(args: Add) -> Result<()> {
    let meta: Meta = serde_json::from_slice(&read(&args.meta)?)?;
    let mut store = Store::open(&args.target)?;

    let mut paths = Vec::new();
    collect(&args.build, &mut paths)?;
    paths.sort();
    let mut files = Vec::new();
    for path in paths {
        let relative = path.strip_prefix(&args.build)?;
        let parts: Option<Vec<_>> = relative.iter().map(|p| p.to_str()).collect();
        let name = parts.context("Hay un archivo con nombre no válido")?.join("/");
        files.push(FileEntry { path: name, blob: store.put(&read(&path)?)? });
    }
    let manifest = serde_json::to_vec(&Manifest { executable: args.executable, package: args.package, files })?;
    Manifest::parse(&manifest)?;
    let build = store.put(&manifest)?;
    let cover = match &meta.cover {
        Some(path) => {
            let folder = args.meta.parent().unwrap_or(Path::new("."));
            Some(store.put(&read(&folder.join(path))?)?)
        }
        None => None,
    };

    let games = &mut store.catalog.games;
    let index = games.iter().position(|g| g.id == meta.id).unwrap_or_else(|| {
        games.push(Game {
            id: meta.id.clone(),
            name: String::new(),
            description: String::new(),
            cover: None,
            channels: BTreeMap::new(),
            versions: BTreeMap::new(),
        });
        games.len() - 1
    });
    let game = &mut games[index];
    game.name = meta.name;
    game.description = meta.description;
    game.cover = cover;
    let version = game.versions.entry(args.version.clone()).or_insert_with(Version::default);
    if version.builds.get(&args.platform).is_some_and(|old| *old != build) {
        bail!("La versión {} ya se publicó con otro contenido; usa un número nuevo", args.version);
    }
    version.notes = args.notes;
    version.builds.insert(args.platform, build);
    game.channels.insert(args.channel, args.version.clone());

    store.save()?;
    println!("{} {} publicado", meta.id, args.version);
    Ok(())
}

struct Store {
    dist: PathBuf,
    catalog: Catalog,
    key: SecretKey,
    public: PublicKey,
}

impl Store {
    fn open(target: &Target) -> Result<Self> {
        let text = match (&target.key, &target.key_file) {
            (Some(key), _) => key.clone(),
            (None, Some(path)) => String::from_utf8(read(path)?)?,
            (None, None) => bail!("Falta la clave: usa --key-file o CATALOG_PRIVATE_KEY"),
        };
        let key = SecretKeyBox::from_string(&text)?.into_unencrypted_secret_key()?;
        let public = PublicKey::from_secret_key(&key)?;
        let path = target.dist.join(CATALOG_FILE);
        let catalog = if path.exists() {
            let signed: SignedCatalog = serde_json::from_slice(&read(&path)?)?;
            signed.verify(&public.to_base64())?
        } else {
            Catalog { schema: SCHEMA, ..Catalog::default() }
        };
        fs::create_dir_all(&target.dist)?;
        Ok(Self { dist: target.dist.clone(), catalog, key, public })
    }

    fn put(&self, data: &[u8]) -> Result<Blob> {
        let blob = Blob::of(data);
        let path = self.dist.join(&blob.sha256);
        if !path.exists() {
            fs::write(path, data)?;
        }
        Ok(blob)
    }

    fn save(&mut self) -> Result<()> {
        // La hora evita que el número retroceda si alguna vez se rehace el catálogo desde cero.
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        self.catalog.sequence = now.max(self.catalog.sequence + 1);
        self.catalog.validate()?;
        let content = serde_json::to_string(&self.catalog)?;
        let signature =
            minisign::sign(Some(&self.public), &self.key, Cursor::new(&content), None, None)?;
        let signed = SignedCatalog { content, signature: signature.to_string() };
        let path = self.dist.join(CATALOG_FILE);
        let temp = path.with_extension("tmp");
        fs::write(&temp, serde_json::to_vec(&signed)?)?;
        Ok(fs::rename(temp, path)?)
    }
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir).with_context(|| dir.display().to_string())? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            collect(&entry.path(), out)?;
        } else {
            out.push(entry.path());
        }
    }
    Ok(())
}

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).with_context(|| format!("No se pudo leer {}", path.display()))
}
