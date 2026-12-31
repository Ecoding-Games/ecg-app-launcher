//! Cuenta de jugador: entrar con Discord, perfil y boletos para los juegos.
//!
//! Es opcional. Sin cuenta, o si el servicio no responde, los juegos se abren igual.
#![cfg(not(target_os = "android"))]

pub use keyring::Entry;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// Lo que espera un juego por su boleto antes de abrirse sin él.
const TICKET_WAIT: Duration = Duration::from_secs(3);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("No se pudo conectar con el servicio de cuentas")]
    Http(#[from] reqwest::Error),
    #[error("No se pudo guardar tu sesión en Windows: {0}")]
    Store(#[from] keyring::Error),
    #[error("Tu sesión terminó. Vuelve a entrar con Discord")]
    SignedOut,
    #[error("No se pudo completar el ingreso. Inténtalo otra vez")]
    SignIn,
    #[error("{0}")]
    Rejected(&'static str),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    /// Vacío hasta que el jugador elige uno.
    #[serde(rename(deserialize = "apodo"), alias = "nickname")]
    pub nickname: Option<String>,
    #[serde(rename(deserialize = "numero"), alias = "number")]
    pub number: Option<u32>,
    pub avatar: Option<String>,
}

/// Va completo al almacén de credenciales, para mostrar el perfil también sin internet.
#[derive(Clone, Serialize, Deserialize)]
struct Session {
    token: String,
    profile: Profile,
}

pub struct Account {
    base: String,
    http: reqwest::Client,
    entry: Entry,
    session: Mutex<Option<Session>>,
    /// Verificador PKCE del ingreso en curso.
    pending: Mutex<Option<String>>,
}

impl Account {
    pub fn new(base: &str, entry: Entry) -> Result<Self> {
        let http = reqwest::Client::builder()
            .https_only(!base.starts_with("http://127.0.0.1"))
            .timeout(Duration::from_secs(15))
            .build()?;
        // Una sesión ilegible equivale a no tener: se vuelve a entrar.
        let session = entry.get_password().ok().and_then(|saved| serde_json::from_str(&saved).ok());
        Ok(Self {
            base: base.trim_end_matches('/').to_owned(),
            http,
            entry,
            session: Mutex::new(session),
            pending: Mutex::default(),
        })
    }

    /// El último perfil conocido, sin consultar al servicio.
    pub fn profile(&self) -> Option<Profile> {
        lock(&self.session).as_ref().map(|s| s.profile.clone())
    }

    /// Página que hay que abrir en el navegador para entrar. Solo después de que la persona dijo
    /// que tiene la edad mínima y aceptó el aviso de privacidad: el servicio lo deja anotado.
    pub fn start_sign_in(&self) -> String {
        let mut random = [0; 32];
        getrandom::fill(&mut random).expect("el sistema no da números al azar");
        let verifier = URL_SAFE_NO_PAD.encode(random);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
        *lock(&self.pending) = Some(verifier);
        format!("{}/entrar?reto={challenge}&acepta=1", self.base)
    }

    /// Termina el ingreso con el enlace `egames://entrar?codigo=…` que abre el navegador.
    pub async fn finish_sign_in(&self, link: &str) -> Result<Profile> {
        let code = link.split_once("codigo=").map(|(_, code)| code).ok_or(Error::SignIn)?;
        // Cualquier página puede abrir ese enlace: sin un ingreso empezado aquí no vale.
        let verifier = lock(&self.pending).clone().ok_or(Error::SignIn)?;
        let body = json!({ "codigo": code, "verificador": verifier });

        #[derive(Deserialize)]
        struct Opened {
            sesion: String,
            jugador: Profile,
        }
        let answer = self.send(Method::POST, "/sesion", None, Some(body)).await;
        let answer = answer.map_err(|e| if matches!(e, Error::SignedOut) { Error::SignIn } else { e })?;
        let opened: Opened = answer.json().await?;
        *lock(&self.pending) = None;
        self.save(Session { token: opened.sesion, profile: opened.jugador.clone() })?;
        Ok(opened.jugador)
    }

    /// Trae el perfil del servicio. Si la sesión ya no vale, la olvida.
    pub async fn refresh(&self) -> Result<Option<Profile>> {
        let Some(token) = self.token() else { return Ok(None) };
        match self.send(Method::GET, "/yo", Some(&token), None).await {
            Ok(answer) => self.keep(token, answer.json().await?).map(Some),
            Err(Error::SignedOut) => self.forget().map(|()| None),
            Err(e) => Err(e),
        }
    }

    pub async fn set_profile(&self, nickname: &str, avatar: &str) -> Result<Profile> {
        let token = self.token().ok_or(Error::SignedOut)?;
        let body = json!({ "apodo": nickname, "avatar": avatar });
        let answer = self.send(Method::PUT, "/yo", Some(&token), Some(body)).await?;
        self.keep(token, answer.json().await?)
    }

    /// Sale en esta PC aunque el servicio no responda.
    pub async fn sign_out(&self) -> Result<()> {
        if let Some(token) = self.token() {
            let _ = self.send(Method::DELETE, "/sesion", Some(&token), None).await;
        }
        self.forget()
    }

    /// Borra la cuenta del servicio. Si no se pudo, la sesión sigue para reintentar.
    pub async fn delete(&self) -> Result<()> {
        let token = self.token().ok_or(Error::SignedOut)?;
        self.send(Method::DELETE, "/yo", Some(&token), None).await?;
        self.forget()
    }

    /// Boleto de un solo uso para que el juego sepa quién juega; nada si no hay cuenta o servicio.
    pub async fn ticket(&self, game: &str) -> Option<String> {
        #[derive(Deserialize)]
        struct Ticket {
            boleto: String,
        }
        let token = self.token().filter(|_| self.profile().is_some_and(|p| p.nickname.is_some()))?;
        let ask = async {
            let answer = self.send(Method::POST, "/boleto", Some(&token), Some(json!({ "juego": game }))).await?;
            Ok::<Ticket, Error>(answer.json().await?)
        };
        tokio::time::timeout(TICKET_WAIT, ask).await.ok()?.ok().map(|t| t.boleto)
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    fn token(&self) -> Option<String> {
        lock(&self.session).as_ref().map(|s| s.token.clone())
    }

    fn keep(&self, token: String, profile: Profile) -> Result<Profile> {
        self.save(Session { token, profile: profile.clone() })?;
        Ok(profile)
    }

    fn save(&self, session: Session) -> Result<()> {
        let mut current = lock(&self.session);
        self.entry.set_password(&serde_json::to_string(&session).expect("la sesión es texto"))?;
        *current = Some(session);
        Ok(())
    }

    fn forget(&self) -> Result<()> {
        *lock(&self.session) = None;
        match self.entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    async fn send(&self, method: Method, path: &str, token: Option<&str>, body: Option<Value>) -> Result<reqwest::Response> {
        let mut request = self.http.request(method, format!("{}{path}", self.base));
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        if let Some(body) = body {
            request = request.json(&body);
        }
        let answer = request.send().await?;
        match answer.status() {
            StatusCode::UNAUTHORIZED => Err(Error::SignedOut),
            StatusCode::BAD_REQUEST | StatusCode::CONFLICT => {
                let reason: Value = answer.json().await.unwrap_or_default();
                Err(Error::Rejected(match reason["error"].as_str() {
                    Some("apodo_invalido") => "El apodo lleva de 3 a 16 letras, números, espacios, puntos o guiones",
                    Some("apodo_agotado") => "Ese apodo ya lo usan demasiadas personas. Prueba con otro",
                    _ => "El servicio de cuentas no aceptó el cambio",
                }))
            }
            _ => Ok(answer.error_for_status()?),
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
