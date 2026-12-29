//! Recorridos completos contra un servidor HTTP local.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use launcher_core::catalog::*;
use launcher_core::library::{Library, Progress, DEFAULT_CHANNEL};
use launcher_core::{current_platform, Error};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Default)]
struct State {
    files: HashMap<String, Vec<u8>>,
    /// Nombre de cada archivo pedido y desde qué byte.
    requests: Vec<(String, usize)>,
    /// Corta la próxima respuesta de este archivo tras N bytes.
    cut: Option<(String, usize)>,
}

struct Server {
    url: String,
    state: Arc<Mutex<State>>,
    keys: minisign::KeyPair,
    sequence: u64,
}

impl Server {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(Mutex::new(State::default()));
        let shared = state.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    if socket.read(&mut byte).await.unwrap_or(0) == 0 {
                        break;
                    }
                    request.push(byte[0]);
                }
                let (head, body) = respond(&shared, &String::from_utf8_lossy(&request));
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&body).await;
            }
        });
        let keys = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap();
        Self { url, state, keys, sequence: 0 }
    }

    fn library(&self, root: &std::path::Path) -> Library {
        Library::new(root, &self.url, &self.keys.pk.to_base64()).unwrap()
    }

    fn put(&self, data: &[u8]) -> Blob {
        let blob = Blob::of(data);
        self.state.lock().unwrap().files.insert(blob.sha256.clone(), data.to_vec());
        blob
    }

    fn publish(&mut self, version: &str, files: &[(&str, &[u8])]) {
        let files = files
            .iter()
            .map(|(path, data)| FileEntry { path: path.to_string(), blob: self.put(data) })
            .collect();
        let manifest = Manifest { executable: "game.exe".into(), package: None, files };
        let build = self.put(&serde_json::to_vec(&manifest).unwrap());
        let builds = BTreeMap::from([(current_platform(), build)]);
        self.sequence += 1;
        let catalog = Catalog {
            schema: SCHEMA,
            sequence: self.sequence,
            games: vec![Game {
                id: "demo".into(),
                name: "Demo".into(),
                description: String::new(),
                cover: None,
                channels: BTreeMap::from([(DEFAULT_CHANNEL.into(), version.into())]),
                versions: BTreeMap::from([(version.into(), Version { notes: String::new(), builds })]),
            }],
        };
        let data = self.sign(&catalog);
        self.state.lock().unwrap().files.insert(CATALOG_FILE.into(), data);
    }

    fn sign(&self, catalog: &Catalog) -> Vec<u8> {
        let content = serde_json::to_string(catalog).unwrap();
        let signature = minisign::sign(
            Some(&self.keys.pk), &self.keys.sk, content.as_bytes(), None, None,
        ).unwrap().to_string();
        serde_json::to_vec(&SignedCatalog { content, signature }).unwrap()
    }

    fn requests(&self) -> Vec<(String, usize)> {
        std::mem::take(&mut self.state.lock().unwrap().requests)
    }
}

fn respond(state: &Mutex<State>, request: &str) -> (String, Vec<u8>) {
    let mut state = state.lock().unwrap();
    let name = request.split(' ').nth(1).unwrap_or("/").trim_start_matches('/').to_owned();
    let start = request
        .lines()
        .find_map(|l| l.to_ascii_lowercase().strip_prefix("range: bytes=").map(str::to_owned))
        .and_then(|r| r.trim_end_matches('-').parse().ok())
        .unwrap_or(0);
    state.requests.push((name.clone(), start));
    let Some(data) = state.files.get(&name) else {
        return ("HTTP/1.1 404 X\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".into(), vec![]);
    };
    let mut body = data[start..].to_vec();
    let status = if start > 0 { "206 Partial Content" } else { "200 OK" };
    let head = format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
    if state.cut.as_ref().is_some_and(|(n, _)| *n == name) {
        body.truncate(state.cut.take().unwrap().1);
    }
    (head, body)
}

async fn install(library: &Library) -> launcher_core::Result<(String, Progress)> {
    let catalog = library.refresh().await?.catalog;
    let mut last = Progress { done: 0, total: 0 };
    let game = catalog.game("demo").unwrap();
    let installed = library.install(game, DEFAULT_CHANNEL, &mut |p| last = p).await?;
    Ok((installed.version, last))
}

fn read_game(root: &std::path::Path, file: &str) -> Vec<u8> {
    let game = root.join("games/demo");
    let record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(game.join("installed.json")).unwrap()).unwrap();
    std::fs::read(game.join(record["dir"].as_str().unwrap()).join(file)).unwrap()
}

fn version_dirs(root: &std::path::Path) -> usize {
    std::fs::read_dir(root.join("games/demo")).unwrap()
        .filter(|e| e.as_ref().unwrap().path().is_dir()).count()
}

#[tokio::test]
async fn update_downloads_only_changed_files() {
    let (mut server, root) = (Server::start().await, tempfile::tempdir().unwrap());
    let library = server.library(root.path());
    let engine = vec![7; 300_000];
    server.publish("1.0.0", &[("game.exe", &engine), ("game.pck", b"uno"), ("data/a.txt", b"x")]);
    install(&library).await.unwrap();
    assert_eq!(read_game(root.path(), "data/a.txt"), b"x");

    server.requests();
    server.publish("1.1.0", &[("game.exe", &engine), ("game.pck", b"dos!")]);
    let (version, progress) = install(&library).await.unwrap();
    assert_eq!(version, "1.1.0");
    assert_eq!(progress, Progress { done: 4, total: 4 });
    let engine_name = Blob::of(&engine).sha256;
    assert!(server.requests().iter().all(|(name, _)| *name != engine_name));
    assert_eq!(read_game(root.path(), "game.pck"), b"dos!");
    assert_eq!(version_dirs(root.path()), 1);
}

#[tokio::test]
async fn interrupted_download_resumes() {
    let (mut server, root) = (Server::start().await, tempfile::tempdir().unwrap());
    let library = server.library(root.path());
    let data: Vec<u8> = (0..200_000u32).map(|i| i as u8).collect();
    server.publish("1.0.0", &[("game.exe", &data)]);
    let name = Blob::of(&data).sha256;
    server.state.lock().unwrap().cut = Some((name.clone(), 50_000));
    install(&library).await.unwrap();
    let starts: Vec<_> =
        server.requests().into_iter().filter(|(n, _)| *n == name).map(|(_, s)| s).collect();
    assert_eq!(starts, [0, 50_000]);
    assert_eq!(read_game(root.path(), "game.exe"), data);
}

#[tokio::test]
async fn failed_update_keeps_previous_version() {
    let (mut server, root) = (Server::start().await, tempfile::tempdir().unwrap());
    let library = server.library(root.path());
    server.publish("1.0.0", &[("game.exe", b"uno")]);
    install(&library).await.unwrap();
    server.publish("2.0.0", &[("game.exe", b"dos")]);
    server.state.lock().unwrap().files.remove(&Blob::of(b"dos").sha256);
    assert!(install(&library).await.is_err());
    assert_eq!(library.installed("demo").await.unwrap().version, "1.0.0");
    assert_eq!(read_game(root.path(), "game.exe"), b"uno");
}

#[tokio::test]
async fn reinstall_repairs_damaged_files() {
    let (mut server, root) = (Server::start().await, tempfile::tempdir().unwrap());
    let library = server.library(root.path());
    server.publish("1.0.0", &[("game.exe", b"bueno"), ("game.pck", b"intacto")]);
    install(&library).await.unwrap();
    std::fs::write(library.executable("demo").await.unwrap(), b"mal!!").unwrap();
    let (_, progress) = install(&library).await.unwrap();
    assert_eq!(progress.total, 5);
    assert_eq!(read_game(root.path(), "game.exe"), b"bueno");
}

#[tokio::test]
async fn rejects_tampered_and_stale_catalogs() {
    let (mut server, root) = (Server::start().await, tempfile::tempdir().unwrap());
    let library = server.library(root.path());
    server.publish("1.0.0", &[("game.exe", b"uno")]);
    let old = server.state.lock().unwrap().files[CATALOG_FILE].clone();
    server.publish("2.0.0", &[("game.exe", b"dos")]);
    library.refresh().await.unwrap();

    server.state.lock().unwrap().files.insert(CATALOG_FILE.into(), old.clone());
    assert!(matches!(library.refresh().await, Err(Error::StaleCatalog)));

    let forged = String::from_utf8(old).unwrap().replace("Demo", "Dema");
    server.state.lock().unwrap().files.insert(CATALOG_FILE.into(), forged.into_bytes());
    assert!(matches!(library.refresh().await, Err(Error::BadSignature)));

    server.state.lock().unwrap().files.remove(CATALOG_FILE);
    let offline = library.refresh().await.unwrap();
    assert!(offline.offline);
    assert_eq!(offline.catalog.sequence, 2);
}

#[tokio::test]
async fn rejects_corrupt_content() {
    let (mut server, root) = (Server::start().await, tempfile::tempdir().unwrap());
    let library = server.library(root.path());
    server.publish("1.0.0", &[("game.exe", b"uno")]);
    server.state.lock().unwrap().files.insert(Blob::of(b"uno").sha256, b"XXX".to_vec());
    assert!(matches!(install(&library).await, Err(Error::Corrupt)));
    assert!(library.installed("demo").await.is_none());
}

#[tokio::test]
async fn uninstall_removes_files() {
    let (mut server, root) = (Server::start().await, tempfile::tempdir().unwrap());
    let library = server.library(root.path());
    server.publish("1.0.0", &[("game.exe", b"uno")]);
    install(&library).await.unwrap();
    library.uninstall("demo").await.unwrap();
    assert!(!root.path().join("games/demo").exists());
    assert!(matches!(library.uninstall("demo").await, Err(Error::NotInstalled)));
}

#[test]
fn unsafe_paths_are_rejected() {
    for bad in ["../x", "a/../../x", "/etc/x", "C:/x", "a\\b", "", "a//b", "x:ads", "a/.", "nul "] {
        assert!(check_path(bad).is_err(), "{bad}");
    }
    for good in ["game.exe", "data/niño 1.txt", ".config"] {
        assert!(check_path(good).is_ok(), "{good}");
    }
    assert!(check_name("id", "..").is_err());
    assert!(check_name("id", "a/b").is_err());
}

#[tokio::test]
async fn cancelled_install_keeps_previous_version_and_download() {
    let (mut server, root) = (Server::start().await, tempfile::tempdir().unwrap());
    let library = server.library(root.path());
    server.publish("1.0.0", &[("game.exe", b"uno")]);
    install(&library).await.unwrap();
    server.publish("2.0.0", &[("game.exe", b"dos")]);
    let catalog = library.refresh().await.unwrap().catalog;
    let game = catalog.game("demo").unwrap();

    let staged = library.stage(game, DEFAULT_CHANNEL, &mut |_| ()).await.unwrap();
    library.shelve(&staged).await;
    assert_eq!(library.installed("demo").await.unwrap().version, "1.0.0");
    assert_eq!(read_game(root.path(), "game.exe"), b"uno");

    server.requests();
    install(&library).await.unwrap();
    assert_eq!(read_game(root.path(), "game.exe"), b"dos");
    let exe = Blob::of(b"dos").sha256;
    assert!(server.requests().iter().all(|(name, _)| *name != exe), "no debe bajar el juego otra vez");
}

#[tokio::test]
async fn discarded_package_still_counts_as_installed() {
    let (mut server, root) = (Server::start().await, tempfile::tempdir().unwrap());
    let library = server.library(root.path());
    server.publish("1.0.0", &[("game.exe", b"uno")]);
    let catalog = library.refresh().await.unwrap().catalog;
    let staged = library.stage(catalog.game("demo").unwrap(), DEFAULT_CHANNEL, &mut |_| ()).await.unwrap();
    library.activate("demo", &staged).await.unwrap();
    library.discard_files(&staged).await;
    assert!(!library.staged_executable("demo", &staged).exists());
    assert_eq!(library.installed("demo").await.unwrap().version, "1.0.0");
}

#[tokio::test]
async fn install_finished_by_the_phone_after_a_rejection_is_recorded() {
    let (mut server, root) = (Server::start().await, tempfile::tempdir().unwrap());
    let library = server.library(root.path());
    server.publish("1.0.0", &[("game.exe", b"uno")]);
    install(&library).await.unwrap();
    server.publish("2.0.0", &[("game.exe", b"dos")]);
    let catalog = library.refresh().await.unwrap().catalog;
    let staged = library.stage(catalog.game("demo").unwrap(), DEFAULT_CHANNEL, &mut |_| ()).await.unwrap();
    library.expect("demo", &staged).await.unwrap();
    library.shelve(&staged).await;

    library.confirm("demo", "1.0.0").await.unwrap();
    assert_eq!(library.installed("demo").await.unwrap().version, "1.0.0");
    library.confirm("demo", "2.0.0").await.unwrap();
    assert_eq!(library.installed("demo").await.unwrap().version, "2.0.0");
    assert_eq!(std::fs::read_dir(root.path().join("downloads")).unwrap().count(), 0);
}
