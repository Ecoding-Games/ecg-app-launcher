//! «Jugando a…» en Discord.
//!
//! Habla con el Discord de escritorio de la misma PC. El jugador no inicia sesión ni autoriza
//! nada; si Discord no está abierto, se vuelve a intentar mientras dure el juego.
#![cfg(not(target_os = "android"))]

use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use discord_rich_presence::activity::{Activity, Assets, Timestamps};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};

/// Cada cuánto se repite el aviso, para notar si Discord se abrió, se cerró o se reinició.
/// Discord admite cinco cambios cada veinte segundos.
const REPEAT: Duration = Duration::from_secs(15);

enum Event {
    Started { id: String, name: String, since: i64 },
    Stopped { id: String },
    Visible(bool),
}

/// Las llamadas vuelven enseguida: Discord se atiende en un hilo aparte.
pub struct Presence(Sender<Event>);

impl Presence {
    pub fn new(app_id: &str, visible: bool) -> Self {
        Self::with_repeat(app_id, visible, REPEAT)
    }

    /// Como `new`, con otra frecuencia. Lo usan las pruebas.
    pub fn with_repeat(app_id: &str, visible: bool, repeat: Duration) -> Self {
        let (events, inbox) = channel();
        let app_id = app_id.to_owned();
        thread::spawn(move || run(&app_id, visible, repeat, &inbox));
        Self(events)
    }

    pub fn started(&self, id: &str, name: &str) {
        let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64;
        self.send(Event::Started { id: id.to_owned(), name: name.to_owned(), since });
    }

    pub fn stopped(&self, id: &str) {
        self.send(Event::Stopped { id: id.to_owned() });
    }

    pub fn set_visible(&self, visible: bool) {
        self.send(Event::Visible(visible));
    }

    fn send(&self, event: Event) {
        let _ = self.0.send(event);
    }
}

struct Playing {
    id: String,
    name: String,
    since: i64,
}

fn run(app_id: &str, mut visible: bool, repeat: Duration, inbox: &Receiver<Event>) {
    // Si hay varios juegos abiertos, se muestra el último.
    let mut playing: Vec<Playing> = Vec::new();
    let mut client = None;
    loop {
        let shown = playing.last().filter(|_| visible);
        let event = match shown {
            Some(game) => {
                client = show(client, app_id, game);
                inbox.recv_timeout(repeat)
            }
            None => {
                // Al cerrar la conexión, Discord quita el aviso.
                if let Some(mut client) = client.take() {
                    let _ = client.close();
                }
                inbox.recv().map_err(|_| RecvTimeoutError::Disconnected)
            }
        };
        match event {
            Ok(Event::Started { id, name, since }) => {
                playing.retain(|g| g.id != id);
                playing.push(Playing { id, name, since });
            }
            Ok(Event::Stopped { id }) => playing.retain(|g| g.id != id),
            Ok(Event::Visible(value)) => visible = value,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Nombre de la imagen del juego en el portal de Discord. Si no está subida, sale un «?».
fn image_key(id: &str) -> String {
    id.replace('-', "_")
}

/// Devuelve la conexión si sigue sirviendo. Sin Discord no hay nada que avisar al jugador.
fn show(client: Option<DiscordIpcClient>, app_id: &str, game: &Playing) -> Option<DiscordIpcClient> {
    let mut client = match client {
        Some(client) => client,
        None => {
            let mut client = DiscordIpcClient::new(app_id);
            client.connect().ok()?;
            client
        }
    };
    let activity = Activity::new()
        .name(&game.name)
        .assets(Assets::new().large_image(image_key(&game.id)).large_text(&game.name))
        .timestamps(Timestamps::new().start(game.since));
    client.set_activity(activity).ok()?;
    // Hay que leer la respuesta: si no, se acumulan hasta trabar la conexión.
    client.recv().ok()?;
    Some(client)
}
