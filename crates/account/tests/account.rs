//! Prueba contra un servicio de cuentas simulado.
#![cfg(target_os = "linux")]

use std::sync::{Arc, Mutex};

use account::{Account, Error};
use keyring::Entry;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

type Seen = Arc<Mutex<Vec<String>>>;

/// Responde a cada pedido lo que diga `answer`, y guarda lo que recibió.
async fn service(answer: fn(&str) -> (u16, &'static str)) -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Seen::default();
    let log = seen.clone();
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut data = Vec::new();
            let request = loop {
                let mut chunk = [0; 4096];
                let read = stream.read(&mut chunk).await.unwrap();
                data.extend_from_slice(&chunk[..read]);
                let text = String::from_utf8_lossy(&data).into_owned();
                let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
                let size = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length: ")?.parse().ok());
                if body.len() >= size.unwrap_or(0) {
                    break text;
                }
            };
            let (status, body) = answer(request.lines().next().unwrap());
            log.lock().unwrap().push(request);
            let head = format!("HTTP/1.1 {status} X\r\ncontent-type: application/json\r\nconnection: close\r\n");
            let _ = stream.write_all(format!("{head}content-length: {}\r\n\r\n{body}", body.len()).as_bytes()).await;
        }
    });
    (base, seen)
}

fn working(request: &str) -> (u16, &'static str) {
    match request.rsplit_once(' ').unwrap().0 {
        "POST /sesion" => (200, r#"{"sesion":"s1","jugador":{"id":"1","apodo":null,"numero":null,"avatar":null}}"#),
        "PUT /yo" | "GET /yo" => (200, r#"{"id":"1","apodo":"Fabri","numero":4821,"avatar":"rayo"}"#),
        "POST /boleto" => (200, r#"{"boleto":"b1"}"#),
        "DELETE /yo" | "DELETE /sesion" => (204, ""),
        other => panic!("pedido inesperado: {other}"),
    }
}

// Sin almacén de credenciales, `keyring` guarda en memoria, dentro de cada `Entry`.
fn entry() -> Entry {
    Entry::new("prueba", "sesion").unwrap()
}

#[tokio::test]
async fn signs_in_and_identifies_the_player() {
    let (base, seen) = service(working).await;
    let account = Account::new(&base, entry()).unwrap();
    assert!(account.ticket("war").await.is_none());

    // Un enlace que nadie pidió no abre sesión.
    assert!(matches!(account.finish_sign_in("egames://entrar?codigo=c1").await, Err(Error::SignIn)));
    assert!(seen.lock().unwrap().is_empty());

    assert!(account.start_sign_in().starts_with(&format!("{base}/entrar?reto=")));
    assert_eq!(account.finish_sign_in("egames://entrar?codigo=c1").await.unwrap().nickname, None);
    assert!(seen.lock().unwrap()[0].contains(r#""codigo":"c1""#));
    // Sin apodo todavía no hay nada que decirle al juego.
    assert!(account.ticket("war").await.is_none());

    let profile = account.set_profile("Fabri", "rayo").await.unwrap();
    assert_eq!((profile.nickname.as_deref(), profile.number), (Some("Fabri"), Some(4821)));
    assert_eq!(account.ticket("war").await.as_deref(), Some("b1"));
    assert!(seen.lock().unwrap().last().unwrap().contains("Bearer s1"));

    account.delete().await.unwrap();
    assert!(account.profile().is_none());
}

#[tokio::test]
async fn remembers_the_profile_without_internet() {
    let entry = entry();
    entry.set_password(r#"{"token":"s1","profile":{"nickname":"Fabri","number":4821,"avatar":"rayo"}}"#).unwrap();
    let account = Account::new("http://127.0.0.1:1", entry).unwrap();
    assert!(matches!(account.refresh().await, Err(Error::Http(_))));
    assert_eq!(account.profile().unwrap().nickname.as_deref(), Some("Fabri"));
    assert!(account.ticket("war").await.is_none());
    account.sign_out().await.unwrap();
    assert!(account.profile().is_none());
}

#[tokio::test]
async fn forgets_a_session_the_service_no_longer_accepts() {
    let (base, _) = service(|_| (401, r#"{"error":"sin_sesion"}"#)).await;
    let entry = entry();
    entry.set_password(r#"{"token":"s1","profile":{"nickname":"Fabri","number":4821,"avatar":"rayo"}}"#).unwrap();
    let account = Account::new(&base, entry).unwrap();
    assert_eq!(account.refresh().await.unwrap(), None);
    assert!(account.profile().is_none());
}
