//! Prueba contra un Discord simulado, en el mismo socket que usa el de verdad.
#![cfg(target_os = "linux")]

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::mpsc::{channel, Receiver};
use std::thread;
use std::time::Duration;

use presence::Presence;
use serde_json::{json, Value};

const SOON: Duration = Duration::from_secs(5);
const REPEAT: Duration = Duration::from_millis(100);

/// `None` cuando el launcher cierra la conexión.
type Seen = Option<Value>;

fn read(stream: &mut UnixStream) -> Option<(u32, Value)> {
    let mut header = [0; 8];
    stream.read_exact(&mut header).ok()?;
    let size = u32::from_le_bytes(header[4..].try_into().unwrap());
    let mut data = vec![0; size as usize];
    stream.read_exact(&mut data).ok()?;
    Some((u32::from_le_bytes(header[..4].try_into().unwrap()), serde_json::from_slice(&data).unwrap()))
}

fn write(stream: &mut UnixStream, value: &Value) {
    let data = value.to_string();
    let _ = stream.write_all(&[1u32.to_le_bytes(), (data.len() as u32).to_le_bytes()].concat());
    let _ = stream.write_all(data.as_bytes());
}

/// Atiende `connections` conexiones, y corta cada una tras `messages` avisos.
fn discord(dir: &Path, connections: usize, messages: usize) -> Receiver<Seen> {
    let path = dir.join("discord-ipc-0");
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(path).unwrap();
    let (seen, inbox) = channel();
    thread::spawn(move || {
        for stream in listener.incoming().take(connections) {
            let mut stream = stream.unwrap();
            let (_, hello) = read(&mut stream).unwrap();
            assert_eq!(hello["client_id"], "42");
            write(&mut stream, &json!({ "evt": "READY" }));
            for _ in 0..messages {
                match read(&mut stream) {
                    Some((1, message)) => {
                        write(&mut stream, &json!({ "evt": null }));
                        let _ = seen.send(Some(message["args"]["activity"].clone()));
                    }
                    _ => break,
                }
            }
            let _ = seen.send(None);
        }
    });
    inbox
}

fn wait(inbox: &Receiver<Seen>, what: impl Fn(&Seen) -> bool) -> Seen {
    loop {
        let seen = inbox.recv_timeout(SOON).expect("no llegó lo esperado");
        if what(&seen) {
            return seen;
        }
    }
}

fn named<'a>(name: &'a str) -> impl Fn(&Seen) -> bool + 'a {
    move |seen| seen.as_ref().is_some_and(|a| a["name"] == name)
}

// Una sola prueba: la ruta del socket sale de una variable de entorno, común a todo el proceso.
#[test]
fn shows_and_hides_the_game() {
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("XDG_RUNTIME_DIR", dir.path());

    // El juego se abre antes que Discord: aparece igual cuando Discord llega.
    let presence = Presence::with_repeat("42", true, REPEAT);
    presence.started("war", "War");
    thread::sleep(REPEAT * 2);
    let inbox = discord(dir.path(), usize::MAX, usize::MAX);
    let first = wait(&inbox, named("War")).unwrap();
    assert!(first["timestamps"]["start"].as_i64().unwrap() > 1_700_000_000_000);

    // Repetir el aviso no reinicia el tiempo de juego.
    assert_eq!(wait(&inbox, named("War")).unwrap()["timestamps"], first["timestamps"]);

    // Con dos juegos manda el último; al cerrarlo vuelve el otro, y sin juegos no queda nada.
    presence.started("sin-musica", "Sin Música");
    let second = wait(&inbox, named("Sin Música")).unwrap();
    assert_eq!(second["assets"]["large_image"], "sin_musica");
    presence.stopped("sin-musica");
    wait(&inbox, named("War"));
    presence.stopped("war");
    wait(&inbox, Option::is_none);

    // Con el interruptor apagado no se avisa; al encenderlo aparece el juego en curso.
    presence.set_visible(false);
    presence.started("war", "War");
    assert!(inbox.recv_timeout(REPEAT * 3).is_err());
    presence.set_visible(true);
    wait(&inbox, named("War"));
    presence.set_visible(false);
    wait(&inbox, Option::is_none);

    // Si Discord se reinicia, vuelve a aparecer.
    let inbox = discord(dir.path(), usize::MAX, 1);
    presence.set_visible(true);
    wait(&inbox, named("War"));
    wait(&inbox, Option::is_none);
    wait(&inbox, named("War"));
}
