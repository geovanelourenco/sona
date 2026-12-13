//! Plano de controle: HTTP + WebSocket. O áudio não depende de nenhum cliente
//! conectado: fechar todas as abas não para o motor (FR-06).
//!
//! Acesso (ver `auth.rs`): pedido deste computador usa a senha do app (ou entra
//! direto sem ela); pedido de outro computador só passa com acesso remoto ligado
//! e token de sessão remota.

use crate::audio::config::AudioConfig;
use crate::audio::host::AudioHost;
use crate::audio::EngineStats;
use crate::auth::{Auth, Scope};
use crate::state::Store;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, mpsc};

pub struct App {
    pub store: Mutex<Store>,
    pub auth: Mutex<Auth>,
    pub stats: Arc<EngineStats>,
    pub host: Mutex<Option<AudioHost>>,
    pub audio: Mutex<AudioConfig>,
    audio_path: std::path::PathBuf,
    /// Aumenta a cada reconstrução do motor (sessões de rede pegam vagas novas).
    pub generation: AtomicU64,
    pub net: std::sync::OnceLock<Arc<crate::net::Hub>>,
    /// Anúncio mDNS (`_sona._tcp`, `sona.local`); some ao soltar.
    pub announcement: Mutex<Option<sona_net::discovery::Announcement>>,
    pub tx: broadcast::Sender<Arc<str>>,
    pub sessions: AtomicU64,
    pub clients: AtomicU64,
    /// Endereços deste computador na rede (ex.: http://192.168.0.10:7340).
    pub lan_urls: Vec<String>,
    login_failures: Mutex<HashMap<IpAddr, (u32, Instant)>>,
    pub player: Arc<crate::player::Player>,
    /// Atualização automática (só no app desktop).
    pub update: std::sync::OnceLock<crate::UpdateHook>,
}

/// Tentativas erradas seguidas antes de bloquear um IP.
const MAX_FAILURES: u32 = 5;
const LOCKOUT: Duration = Duration::from_secs(60);

pub type Shared = Arc<App>;

impl App {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        store: Store,
        auth: Auth,
        stats: Arc<EngineStats>,
        host: AudioHost,
        audio: AudioConfig,
        audio_path: std::path::PathBuf,
        lan_urls: Vec<String>,
        player: Arc<crate::player::Player>,
    ) -> Shared {
        let (tx, _) = broadcast::channel(256);
        Arc::new(App {
            store: Mutex::new(store),
            auth: Mutex::new(auth),
            stats,
            host: Mutex::new(Some(host)),
            audio: Mutex::new(audio),
            audio_path,
            generation: AtomicU64::new(0),
            net: std::sync::OnceLock::new(),
            announcement: Mutex::new(None),
            update: std::sync::OnceLock::new(),
            tx,
            sessions: AtomicU64::new(0),
            clients: AtomicU64::new(0),
            lan_urls,
            login_failures: Mutex::new(HashMap::new()),
            player,
        })
    }

    pub fn broadcast_state(&self, by: u64) {
        let snap = self.store.lock().unwrap().snapshot();
        let msg = json!({ "type": "state", "by": by, "state": snap }).to_string();
        let _ = self.tx.send(msg.into());
    }

    pub fn engine_status(&self) -> Value {
        let (name, devices) = match self.host.lock().unwrap().as_ref() {
            Some(h) => (h.primary_name(), serde_json::to_value(h.status()).unwrap_or_default()),
            None => ("parado".to_string(), Value::Array(vec![])),
        };
        let mut v = self.stats.snapshot(&name);
        v["clients"] = self.clients.load(Relaxed).into();
        v["devices"] = devices;
        v["bridges"] = self.bridges_status();
        v
    }

    /// Bridges ligados: vaga, nome, pacotes, perdas, deriva e atraso.
    pub fn bridges_status(&self) -> Value {
        let Some(hub) = self.net.get() else { return Value::Array(vec![]) };
        let slots = self.net_slots();
        let sr = self.audio.lock().unwrap().sample_rate as f64;
        let mut list: Vec<Value> = hub
            .links
            .lock()
            .unwrap()
            .iter()
            .map(|(&i, (name, st, since))| {
                let ds = slots.get(i).map(|s| s.stats.clone());
                json!({
                    "slot": i,
                    "name": name,
                    "seconds": since.elapsed().as_secs(),
                    "packets_in": st.packets_in.load(Relaxed),
                    "packets_out": st.packets_out.load(Relaxed),
                    "lost": st.lost.load(Relaxed),
                    "late": st.late.load(Relaxed),
                    "recovered": st.recovered.load(Relaxed),
                    "drift_ppm": ds.as_ref().map(|d| (d.correction_ppm() * 10.0).round() / 10.0),
                    "latency_ms": ds.as_ref().map(|d| (d.fill_frames.load(Relaxed) as f64 / sr * 10_000.0).round() / 10.0),
                    "underruns": ds.as_ref().map(|d| d.underruns.load(Relaxed)),
                })
            })
            .collect();
        list.sort_by_key(|v| v["slot"].as_u64());
        Value::Array(list)
    }

    /// Depois de mudar o player: acerta os canais da mesa e avisa as telas.
    pub fn player_changed(&self) {
        let spec = self.player.channel_spec();
        let changed = match self.store.lock().unwrap().sync_player(&spec) {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("Canais do player: {e}");
                false
            }
        };
        if changed {
            self.broadcast_state(0);
        }
        let msg = json!({ "type": "player", "player": self.player.snapshot() }).to_string();
        let _ = self.tx.send(msg.into());
    }

    pub fn data_dir(&self) -> std::path::PathBuf {
        self.audio_path.parent().map(|p| p.to_path_buf()).unwrap_or_default()
    }

    /// Vagas de rede do motor atual.
    pub fn net_slots(&self) -> Vec<Arc<crate::audio::netslot::NetSlot>> {
        self.host.lock().unwrap().as_ref().map(|h| h.slots.clone()).unwrap_or_default()
    }

    /// Troca a configuração de áudio: para os aparelhos, remonta os canais,
    /// cria um motor novo com o mix atual e liga de novo. Bloqueante (~1 s).
    pub fn apply_audio(&self, cfg: AudioConfig) -> Result<(), String> {
        cfg.validate()?;
        cfg.save(&self.audio_path).map_err(|e| format!("Não consegui salvar: {e}"))?;
        if let Some(old) = self.host.lock().unwrap().take() {
            old.shutdown();
        }
        let (io, pin, pout, perr) = crate::audio::host::plan_io(&cfg);
        let layout = io.to_layout(cfg.sample_rate, cfg.block);
        let engine = self.store.lock().unwrap().rebuild(io, layout);
        let host = AudioHost::start(&cfg, engine, (pin, pout), perr, self.stats.clone(), Some(self.player.attach(cfg.sample_rate)));
        *self.host.lock().unwrap() = Some(host);
        *self.audio.lock().unwrap() = cfg;
        self.generation.fetch_add(1, Relaxed);
        self.broadcast_state(0);
        Ok(())
    }
}

pub fn router(app: Shared, web_dir: Option<std::path::PathBuf>) -> Router {
    let api = Router::new()
        .route("/api/health", get(health))
        .route("/api/access", get(access).post(update_access))
        .route("/api/login", axum::routing::post(login))
        .route("/api/state", get(state))
        .route("/api/devices", get(devices))
        .route("/api/audio", get(audio_get).post(audio_set))
        .route("/api/ws", get(ws))
        .route("/api/bridge", get(bridge_ws))
        .route("/api/player", get(player_get).post(player_action))
        .route("/api/update", get(update_get))
        .route("/api/update/install", axum::routing::post(update_install))
        .route("/api/update/check", axum::routing::post(update_check))
        .route("/api/show/backups", get(backups_list).post(backups_create))
        .route("/api/show/restore", axum::routing::post(backups_restore))
        .route("/api/player/browse", get(player_browse))
        .route("/api/player/roots", axum::routing::post(player_roots))
        .route("/api/player/import", axum::routing::post(player_import))
        .route("/api/player/songs", axum::routing::post(player_create))
        .route("/api/player/songs/{id}", axum::routing::post(player_update).delete(player_delete))
        .route(
            "/api/player/songs/{id}/files/{file}",
            axum::routing::put(player_upload).delete(player_remove_file).layer(axum::extract::DefaultBodyLimit::disable()),
        );
    let api = match web_dir {
        Some(dir) if dir.join("index.html").exists() => {
            let index = dir.join("index.html");
            api.fallback_service(crate::no_cache(
                tower_http::services::ServeDir::new(dir).fallback(tower_http::services::ServeFile::new(index)),
            ))
        }
        _ => api,
    };
    api.with_state(app)
}

fn is_local(peer: &SocketAddr) -> bool {
    match peer.ip() {
        IpAddr::V4(ip) => ip.is_loopback(),
        IpAddr::V6(ip) => ip.is_loopback() || ip.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()),
    }
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers.get("authorization")?.to_str().ok()?.strip_prefix("Bearer ")
}

fn deny(code: StatusCode, msg: &str) -> Response {
    (code, Json(json!({ "error": msg }))).into_response()
}

/// Confere o token e a origem. Token local só vale deste computador; token
/// remoto só vale com o acesso remoto ligado (desligar apaga as sessões remotas).
#[allow(clippy::result_large_err)]
fn authed(app: &App, token: Option<&str>, peer: &SocketAddr) -> Result<(String, Scope), Response> {
    let Some((name, scope)) = token.and_then(|t| app.auth.lock().unwrap().verify(t)) else {
        return Err(deny(StatusCode::UNAUTHORIZED, "Sessão ausente ou encerrada. Entre de novo."));
    };
    if scope == Scope::Local && !is_local(peer) {
        return Err(deny(StatusCode::UNAUTHORIZED, "Esta sessão só vale no computador do servidor."));
    }
    if scope == Scope::Remote && !app.auth.lock().unwrap().status().remote_enabled {
        return Err(deny(StatusCode::UNAUTHORIZED, "Acesso remoto desligado."));
    }
    Ok((name, scope))
}

async fn health(State(app): State<Shared>) -> Json<Value> {
    Json(json!({ "name": "sona", "version": env!("CARGO_PKG_VERSION"), "build": crate::BUILD, "engine": app.engine_status() }))
}

/// Sem token: diz à tela de entrada o que pedir.
async fn access(State(app): State<Shared>, ConnectInfo(peer): ConnectInfo<SocketAddr>) -> Json<Value> {
    let st = app.auth.lock().unwrap().status();
    let local = is_local(&peer);
    Json(json!({
        "local": local,
        // A primeira configuração só aparece neste computador.
        "setup_needed": local && !st.setup_done,
        "app_password": st.app_password,
        "remote_enabled": st.remote_enabled,
        "lan_urls": if local || st.remote_enabled { app.lan_urls.clone() } else { Vec::new() },
    }))
}

#[derive(Deserialize)]
struct LoginReq {
    #[serde(default)]
    password: String,
    #[serde(default)]
    name: String,
}

async fn login(State(app): State<Shared>, ConnectInfo(peer): ConnectInfo<SocketAddr>, Json(req): Json<LoginReq>) -> Response {
    let ip = peer.ip();
    let scope = if is_local(&peer) { Scope::Local } else { Scope::Remote };
    if scope == Scope::Remote && !app.auth.lock().unwrap().status().remote_enabled {
        return deny(StatusCode::FORBIDDEN, "Acesso remoto desligado. Ative no computador do servidor, em Configurações.");
    }
    {
        let mut f = app.login_failures.lock().unwrap();
        if let Some((n, at)) = f.get(&ip).copied() {
            if n >= MAX_FAILURES && at.elapsed() < LOCKOUT {
                let wait = (LOCKOUT - at.elapsed()).as_secs() + 1;
                return deny(StatusCode::TOO_MANY_REQUESTS, &format!("Muitas tentativas. Tente de novo em {wait} s."));
            }
            if at.elapsed() >= LOCKOUT {
                f.remove(&ip);
            }
        }
    }
    // Argon2 custa dezenas de ms: roda fora do executor assíncrono.
    let app2 = app.clone();
    let password = req.password;
    let ok = tokio::task::spawn_blocking(move || app2.auth.lock().unwrap().check(scope, &password)).await.unwrap_or(false);
    if !ok {
        let mut f = app.login_failures.lock().unwrap();
        let e = f.entry(ip).or_insert((0, Instant::now()));
        e.0 += 1;
        e.1 = Instant::now();
        tracing::warn!("senha errada de {ip} ({}ª)", e.0);
        return deny(StatusCode::UNAUTHORIZED, "Senha incorreta.");
    }
    app.login_failures.lock().unwrap().remove(&ip);
    let name = match (scope, req.name.trim()) {
        (Scope::Local, _) => "Este computador".to_string(),
        (_, "") => ip.to_string(),
        (_, n) => n.chars().take(40).collect(),
    };
    let token = app.auth.lock().unwrap().issue(&name, scope);
    if scope == Scope::Remote {
        tracing::info!("entrada remota: {name} de {ip}");
    }
    Json(json!({ "token": token, "name": name })).into_response()
}

/// Muda senhas e conclui a primeira configuração. Campo ausente = sem mudança;
/// `null` = apagar a senha.
#[allow(clippy::result_large_err)]
async fn update_access(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let token = bearer(&headers).map(str::to_string);
    let (name, _) = match authed(&app, token.as_deref(), &peer) {
        Ok(x) => x,
        Err(r) => return r,
    };
    let field = |k: &str| -> Result<Option<Option<String>>, Response> {
        match body.get(k) {
            None => Ok(None),
            Some(Value::Null) => Ok(Some(None)),
            Some(Value::String(s)) => Ok(Some(Some(s.clone()))),
            Some(_) => Err(deny(StatusCode::BAD_REQUEST, "Senha precisa ser texto ou null.")),
        }
    };
    let (app_pw, remote_pw) = match (field("app_password"), field("remote_password")) {
        (Ok(a), Ok(r)) => (a, r),
        (Err(e), _) | (_, Err(e)) => return e,
    };
    let finish = body.get("finish_setup").and_then(Value::as_bool).unwrap_or(false);
    let app2 = app.clone();
    let result = tokio::task::spawn_blocking(move || {
        let mut a = app2.auth.lock().unwrap();
        // Valida as duas antes de gravar qualquer uma.
        for p in [&app_pw, &remote_pw].into_iter().flatten().flatten() {
            if p.chars().count() < crate::auth::MIN_PASSWORD {
                return Err(format!("A senha precisa de pelo menos {} caracteres.", crate::auth::MIN_PASSWORD));
            }
        }
        if let Some(p) = app_pw {
            a.set_password(Scope::Local, p.as_deref(), token.as_deref())?;
        }
        if let Some(p) = remote_pw {
            a.set_password(Scope::Remote, p.as_deref(), token.as_deref())?;
        }
        if finish {
            a.finish_setup();
        }
        Ok(a.status())
    })
    .await;
    match result {
        Ok(Ok(st)) => {
            tracing::info!("{name} mudou o acesso: senha do app {}, acesso remoto {}", on(st.app_password), on(st.remote_enabled));
            Json(json!({ "app_password": st.app_password, "remote_enabled": st.remote_enabled, "setup_done": st.setup_done }))
                .into_response()
        }
        Ok(Err(e)) => deny(StatusCode::BAD_REQUEST, &e),
        Err(_) => deny(StatusCode::INTERNAL_SERVER_ERROR, "Falha ao salvar."),
    }
}

fn on(b: bool) -> &'static str {
    if b {
        "ligada"
    } else {
        "desligada"
    }
}

async fn state(State(app): State<Shared>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap) -> Response {
    match authed(&app, bearer(&headers), &peer) {
        Ok(_) => Json(app.store.lock().unwrap().snapshot()).into_response(),
        Err(r) => r,
    }
}

fn backups_json(app: &Shared) -> Value {
    let list: Vec<Value> = app
        .store
        .lock()
        .unwrap()
        .backup_list()
        .into_iter()
        .map(|(file, secs, bytes)| json!({ "file": file, "secs": secs, "bytes": bytes }))
        .collect();
    json!({ "backups": list })
}

async fn backups_list(State(app): State<Shared>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap) -> Response {
    match authed(&app, bearer(&headers), &peer) {
        Ok(_) => Json(backups_json(&app)).into_response(),
        Err(r) => r,
    }
}

/// `GET /api/update`: estado da atualização automática (precisa de sessão).
async fn update_get(State(app): State<Shared>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap) -> Response {
    if let Err(r) = authed(&app, bearer(&headers), &peer) {
        return r;
    }
    let Some(hook) = app.update.get() else {
        return Json(
            json!({ "enabled": false, "checking": false, "ready": null, "error": null, "current": crate::BUILD, "can_install": false }),
        )
        .into_response();
    };
    let mut v = serde_json::to_value(hook.updater.status()).unwrap_or(Value::Null);
    // Só quem está neste computador reinicia o app; os outros veem o aviso.
    v["can_install"] = json!(hook.install.is_some() && is_local(&peer));
    Json(v).into_response()
}

/// `POST /api/update/check`: confere agora (em vez de esperar a próxima hora) e devolve o estado.
async fn update_check(State(app): State<Shared>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap) -> Response {
    if let Err(r) = authed(&app, bearer(&headers), &peer) {
        return r;
    }
    let Some(hook) = app.update.get() else {
        return deny(StatusCode::NOT_FOUND, "A atualização automática não está ligada neste servidor.");
    };
    let updater = hook.updater.clone();
    // Baixar pode demorar minutos: fora da thread do servidor.
    let _ = tokio::task::spawn_blocking(move || updater.check()).await;
    update_get(State(app), ConnectInfo(peer), headers).await
}

/// `POST /api/update/install`: reinicia o app para instalar a atualização
/// pronta. Só neste computador: um operador remoto não derruba o áudio.
async fn update_install(State(app): State<Shared>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap) -> Response {
    if let Err(r) = authed(&app, bearer(&headers), &peer) {
        return r;
    }
    if !is_local(&peer) {
        return deny(StatusCode::FORBIDDEN, "Reiniciar para atualizar só vale no computador do servidor.");
    }
    let Some(hook) = app.update.get() else {
        return deny(StatusCode::NOT_FOUND, "A atualização automática não está ligada neste servidor.");
    };
    let (Some(install), true) = (&hook.install, hook.updater.status().ready.is_some()) else {
        return deny(StatusCode::CONFLICT, "Nenhuma atualização pronta para instalar.");
    };
    // Responde antes: instalar fecha o servidor que está respondendo.
    let install = install.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        install();
    });
    Json(json!({ "ok": true })).into_response()
}

async fn backups_create(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Response {
    if let Err(r) = authed(&app, bearer(&headers), &peer) {
        return r;
    }
    let label = v["label"].as_str().unwrap_or("").to_string();
    let made = app.store.lock().unwrap().backup_create(&label);
    match made {
        Ok(_) => Json(backups_json(&app)).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e }))).into_response(),
    }
}

async fn backups_restore(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Response {
    if let Err(r) = authed(&app, bearer(&headers), &peer) {
        return r;
    }
    let file = v["file"].as_str().unwrap_or("").to_string();
    let done = app.store.lock().unwrap().backup_restore(&file);
    match done {
        Ok(()) => {
            app.broadcast_state(0);
            Json(backups_json(&app)).into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn devices(State(app): State<Shared>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap) -> Response {
    match authed(&app, bearer(&headers), &peer) {
        Ok(_) => {
            #[cfg(feature = "hw")]
            let list = tokio::task::spawn_blocking(crate::audio::hw::list_devices).await.unwrap_or_default();
            #[cfg(not(feature = "hw"))]
            let list: Vec<Value> = Vec::new();
            Json(json!({ "devices": list })).into_response()
        }
        Err(r) => r,
    }
}

async fn audio_get(State(app): State<Shared>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap) -> Response {
    match authed(&app, bearer(&headers), &peer) {
        Ok(_) => {
            let cfg = app.audio.lock().unwrap().clone();
            let status = app.host.lock().unwrap().as_ref().map(|h| h.status()).unwrap_or_default();
            Json(json!({ "config": cfg, "status": status })).into_response()
        }
        Err(r) => r,
    }
}

async fn audio_set(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(cfg): Json<AudioConfig>,
) -> Response {
    let name = match authed(&app, bearer(&headers), &peer) {
        Ok((n, _)) => n,
        Err(r) => return r,
    };
    let app2 = app.clone();
    match tokio::task::spawn_blocking(move || app2.apply_audio(cfg)).await {
        Ok(Ok(())) => {
            tracing::info!("{name} trocou a configuração de áudio.");
            let status = app.host.lock().unwrap().as_ref().map(|h| h.status()).unwrap_or_default();
            Json(json!({ "ok": true, "status": status })).into_response()
        }
        Ok(Err(e)) => deny(StatusCode::BAD_REQUEST, &e),
        Err(_) => deny(StatusCode::INTERNAL_SERVER_ERROR, "Falha ao trocar a configuração de áudio."),
    }
}

#[derive(Deserialize)]
struct WsQuery {
    token: Option<String>,
}

async fn bridge_ws(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Query(q): Query<WsQuery>,
    upgrade: WebSocketUpgrade,
) -> Response {
    match authed(&app, q.token.as_deref(), &peer) {
        Ok(_) => {
            let token = q.token.unwrap_or_default();
            upgrade.on_upgrade(move |socket| crate::net::bridge_session(app, socket, peer, token))
        }
        Err(r) => r,
    }
}

async fn ws(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Query(q): Query<WsQuery>,
    upgrade: WebSocketUpgrade,
) -> Response {
    match authed(&app, q.token.as_deref(), &peer) {
        Ok((name, _)) => {
            let token = q.token.unwrap_or_default();
            upgrade.on_upgrade(move |socket| session(app, socket, name, token))
        }
        Err(r) => r,
    }
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum ClientMsg {
    #[serde(rename = "patch")]
    Patch { path: String, value: Value },
    #[serde(rename = "scene.save")]
    SceneSave { name: String },
    #[serde(rename = "scene.recall")]
    SceneRecall { name: String },
    #[serde(rename = "scene.delete")]
    SceneDelete { name: String },
    #[serde(rename = "scene.move")]
    SceneMove { name: String, delta: i32 },
    #[serde(rename = "scene.song")]
    SceneSong { name: String, song: Option<String> },
    #[serde(rename = "scene.scope")]
    SceneScope { name: String, bus: bool, index: usize, bits: u16 },
    /// Qual canal o analisador de espectro vigia (`null`: nenhum).
    #[serde(rename = "watch")]
    Watch { channel: Option<usize> },
    #[serde(rename = "ping")]
    Ping,
}

async fn session(app: Shared, socket: WebSocket, name: String, token: String) {
    let id = app.sessions.fetch_add(1, Relaxed) + 1;
    app.clients.fetch_add(1, Relaxed);
    tracing::info!("cliente {id} conectou ({name})");
    let (mut sink, mut stream) = socket.split();
    let (direct_tx, mut direct_rx) = mpsc::channel::<String>(32);
    let mut bcast = app.tx.subscribe();

    let hello = json!({
        "type": "hello",
        "session": id,
        "name": name,
        "state": app.store.lock().unwrap().snapshot(),
        "engine": app.engine_status(),
        "player": app.player.snapshot(),
        "version": env!("CARGO_PKG_VERSION"),
        "build": crate::BUILD,
    });
    if sink.send(Message::Text(hello.to_string().into())).await.is_err() {
        app.clients.fetch_sub(1, Relaxed);
        return;
    }

    let revoked = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (app_w, revoked_w) = (app.clone(), revoked.clone());
    let writer = tokio::spawn(async move {
        let mut check = tokio::time::interval(Duration::from_secs(2));
        loop {
            let text: String = tokio::select! {
                _ = check.tick() => {
                    // Senha trocada ou acesso remoto desligado: encerra a sessão aberta.
                    if app_w.auth.lock().unwrap().verify(&token).is_none() {
                        revoked_w.store(true, Relaxed);
                        let msg = json!({"type": "revoked", "message": "Sua sessão foi encerrada porque a senha mudou. Entre de novo."});
                        let _ = sink.send(Message::Text(msg.to_string().into())).await;
                        let _ = sink.send(Message::Close(None)).await;
                        break;
                    }
                    continue;
                },
                m = bcast.recv() => match m {
                    Ok(t) => t.to_string(),
                    // Cliente lento: pula medidores perdidos, segue.
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                },
                m = direct_rx.recv() => match m { Some(t) => t, None => break },
            };
            if sink.send(Message::Text(text.into())).await.is_err() {
                break;
            }
        }
    });

    while let Some(Ok(msg)) = stream.next().await {
        if revoked.load(Relaxed) {
            break;
        }
        let Message::Text(text) = msg else { continue };
        let reply = |m: Value| {
            let _ = direct_tx.try_send(m.to_string());
        };
        let parsed: ClientMsg = match serde_json::from_str(&text) {
            Ok(m) => m,
            Err(e) => {
                reply(json!({"type": "error", "message": format!("Mensagem inválida: {e}")}));
                continue;
            }
        };
        let result = {
            let mut store = app.store.lock().unwrap();
            match parsed {
                ClientMsg::Patch { path, value } => store.patch(&path, value),
                ClientMsg::SceneSave { name } => {
                    store.save_scene(&name);
                    Ok(())
                }
                ClientMsg::SceneRecall { name } => store.recall_scene(&name),
                ClientMsg::SceneDelete { name } => {
                    store.delete_scene(&name);
                    Ok(())
                }
                ClientMsg::SceneMove { name, delta } => store.move_scene(&name, delta),
                ClientMsg::SceneSong { name, song } => store.set_scene_song(&name, song),
                ClientMsg::SceneScope { name, bus, index, bits } => store.set_scene_scope(&name, bus, index, bits),
                ClientMsg::Watch { channel } => {
                    let n = store.mixer.channels.len();
                    let v = channel.filter(|c| *c < n).map_or(sona_core::NO_WATCH, |c| c as u32);
                    store.meters().watch.store(v, Relaxed);
                    continue;
                }
                ClientMsg::Ping => {
                    reply(json!({"type": "pong"}));
                    continue;
                }
            }
        };
        match result {
            Ok(()) => app.broadcast_state(id),
            Err(e) => {
                let issues = match &e {
                    crate::state::PatchError::Rejected(v) => serde_json::to_value(v).unwrap_or_default(),
                    _ => Value::Null,
                };
                reply(json!({"type": "error", "message": e.to_string(), "issues": issues}));
                // Reenvia o estado para o cliente desfazer o que mostrou otimista.
                let snap = app.store.lock().unwrap().snapshot();
                reply(json!({"type": "state", "by": 0, "state": snap}));
            }
        }
    }
    writer.abort();
    app.clients.fetch_sub(1, Relaxed);
    tracing::info!("cliente {id} saiu");
}

/// Medidores a 20 Hz e estado do motor a 1 Hz para todos os clientes.
pub fn spawn_meter_task(app: Shared) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        let mut n = 0u64;
        let r = |v: f32| ((v as f64) * 10_000.0).round() / 10_000.0;
        loop {
            tick.tick().await;
            n += 1;
            // Pega a cada vez: o motor pode ter sido reconstruído.
            let meters = app.store.lock().unwrap().meters();
            if app.tx.receiver_count() == 0 {
                // Ninguém olhando: zera os picos e para o analisador (o áudio não para).
                meters.watch.store(sona_core::NO_WATCH, Relaxed);
                for m in &meters.channel_peak {
                    sona_core::Meters::take(m);
                }
                continue;
            }
            let (nc, nb) = {
                let s = app.store.lock().unwrap();
                (s.mixer.channels.len(), s.mixer.buses.len())
            };
            use sona_core::Meters as M;
            let ch: Vec<f64> = meters.channel_peak.iter().take(nc).map(|m| r(M::take(m))).collect();
            let gr: Vec<f64> = meters.channel_gr_db.iter().take(nc).map(|m| ((M::take(m) as f64) * 10.0).round() / 10.0).collect();
            let gate: Vec<f64> = meters.channel_gate.iter().take(nc).map(|m| r(M::take(m))).collect();
            let bus: Vec<[f64; 2]> = meters.bus_peak.iter().take(nb).map(|[a, b]| [r(M::take(a)), r(M::take(b))]).collect();
            let lim: Vec<f64> = meters.bus_limit_db.iter().take(nb).map(|m| ((M::take(m) as f64) * 10.0).round() / 10.0).collect();
            // Espectro só do canal vigiado: 32 faixas em dB (−100 a 0), antes e depois do EQ.
            let watch = meters.watch.load(Relaxed);
            let spec = (watch != sona_core::NO_WATCH).then(|| {
                let db = |slots: &[std::sync::atomic::AtomicU32]| -> Vec<f64> {
                    slots.iter().map(|m| (M::take(m) as f64).max(1e-5).log10().mul_add(20.0, 0.0).clamp(-100.0, 0.0).round()).collect()
                };
                json!({"ch": watch, "pre": db(&meters.spec_pre), "post": db(&meters.spec_post)})
            });
            let _ = app
                .tx
                .send(json!({"type": "meters", "ch": ch, "gr": gr, "gate": gate, "bus": bus, "lim": lim, "spec": spec}).to_string().into());
            if n.is_multiple_of(20) {
                let _ = app.tx.send(json!({"type": "engine", "engine": app.engine_status()}).to_string().into());
            }
        }
    });
}

/// Reconstrói o motor quando o gerenciador pede (principal apareceu depois).
pub fn spawn_rebuild_watch(app: Shared) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tick.tick().await;
            let want = app.host.lock().unwrap().as_ref().is_some_and(|h| h.rebuild.swap(false, Relaxed));
            if want {
                let cfg = app.audio.lock().unwrap().clone();
                let app2 = app.clone();
                let _ = tokio::task::spawn_blocking(move || app2.apply_audio(cfg)).await;
            }
        }
    });
}

/// Salva em disco 0,5 s depois da última mudança e libera planos devolvidos.
pub fn spawn_save_task(app: Shared) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(500));
        let mut last_rev = 0;
        loop {
            tick.tick().await;
            let app2 = app.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let mut s = app2.store.lock().unwrap();
                s.collect();
                // Espera um tique sem mudança (debounce) antes de gravar.
                if s.is_dirty() && s.rev == last_rev {
                    s.save();
                }
                s.rev
            })
            .await
            .map(|rev| last_rev = rev);
        }
    });
}

// ── Player multitrack ──

fn bad(e: String) -> Response {
    deny(StatusCode::BAD_REQUEST, &e)
}

async fn player_get(State(app): State<Shared>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap) -> Response {
    match authed(&app, bearer(&headers), &peer) {
        Ok(_) => Json(app.player.snapshot()).into_response(),
        Err(r) => r,
    }
}

/// Ao carregar uma música, chama as cenas ligadas a ela (respeitando escopo e Recall Safe).
/// A troca automática no fim da música não chama cena.
fn recall_linked_scenes(app: &Shared, song: &str) {
    let changed = {
        let mut st = app.store.lock().unwrap();
        let names = st.scenes_for_song(song);
        for n in &names {
            if let Err(e) = st.recall_scene(n) {
                tracing::warn!("Cena \"{n}\" ligada à música não pôde ser chamada: {e}");
            }
        }
        !names.is_empty()
    };
    if changed {
        app.broadcast_state(0);
    }
}

/// `{"action": "play" | "pause" | "stop" | "next" | "prev" | "seek" | "load" | "settings" | "reorder", …}`
async fn player_action(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Response {
    if let Err(r) = authed(&app, bearer(&headers), &peer) {
        return r;
    }
    let app2 = app.clone();
    let res = tokio::task::spawn_blocking(move || -> Result<(), String> {
        let p = &app2.player;
        match v["action"].as_str().unwrap_or("") {
            "play" => p.play(),
            "pause" => p.pause(),
            "stop" => p.stop(),
            "seek" => p.seek_seconds(v["seconds"].as_f64().unwrap_or(0.0)),
            "load" => {
                let id = v["id"].as_str().unwrap_or("");
                p.load(id)?;
                recall_linked_scenes(&app2, id);
            }
            "next" | "prev" => {
                let id = p.neighbor(if v["action"] == "next" { 1 } else { -1 }).ok_or("Não há outra música nessa direção.")?;
                let was = p.sh.playing.load(Relaxed);
                p.load(&id)?;
                recall_linked_scenes(&app2, &id);
                if was {
                    p.play();
                }
            }
            "settings" => p.set_settings(&v),
            "reorder" => {
                let ids: Vec<String> =
                    v["ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                p.reorder(&ids);
            }
            other => return Err(format!("Ação desconhecida: {other}")),
        }
        app2.player_changed();
        Ok(())
    })
    .await
    .unwrap_or_else(|_| Err("Falha interna.".into()));
    match res {
        Ok(()) => Json(app.player.snapshot()).into_response(),
        Err(e) => bad(e),
    }
}

/// `GET /api/player/browse?path=` — pastas e arquivos de áudio dentro das pastas da biblioteca.
async fn player_browse(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    if let Err(r) = authed(&app, bearer(&headers), &peer) {
        return r;
    }
    let roots = app.player.lib.lock().unwrap().roots.clone();
    let path = q.get("path").cloned().unwrap_or_default();
    match tokio::task::spawn_blocking(move || crate::player::library::browse(&roots, &path)).await {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(e)) => bad(e),
        Err(_) => bad("Falha interna.".into()),
    }
}

/// `POST /api/player/roots` `{"roots": ["C:\\Cultos", …]}` — pastas da biblioteca.
async fn player_roots(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Response {
    if let Err(r) = authed(&app, bearer(&headers), &peer) {
        return r;
    }
    let roots: Vec<String> =
        v["roots"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    match app.player.set_roots(&roots) {
        Ok(()) => {
            app.player_changed();
            Json(app.player.snapshot()).into_response()
        }
        Err(e) => bad(e),
    }
}

/// `POST /api/player/import` `{"path": "…"}` — importa uma pasta multitrack como música.
async fn player_import(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Response {
    if let Err(r) = authed(&app, bearer(&headers), &peer) {
        return r;
    }
    let roots = app.player.lib.lock().unwrap().roots.clone();
    let path = v["path"].as_str().unwrap_or("").to_string();
    let app2 = app.clone();
    let res = tokio::task::spawn_blocking(move || crate::player::library::import_folder(&app2.player, &roots, &path)).await;
    match res {
        Ok(Ok(r)) => {
            app.player_changed();
            Json(json!({ "id": r.id, "tracks": r.tracks, "sections": r.sections, "failed": r.failed.iter().map(|(f, e)| json!({ "file": f, "error": e })).collect::<Vec<_>>() })).into_response()
        }
        Ok(Err(e)) => bad(e),
        Err(_) => bad("Falha interna.".into()),
    }
}

async fn player_create(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Response {
    if let Err(r) = authed(&app, bearer(&headers), &peer) {
        return r;
    }
    match app.player.create_song(v["name"].as_str().unwrap_or("")) {
        Ok(id) => {
            app.player_changed();
            Json(json!({ "id": id })).into_response()
        }
        Err(e) => bad(e),
    }
}

async fn player_update(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<String>,
    Json(v): Json<Value>,
) -> Response {
    if let Err(r) = authed(&app, bearer(&headers), &peer) {
        return r;
    }
    match app.player.update_song(&id, &v) {
        Ok(()) => {
            app.player_changed();
            Json(json!({"ok": true})).into_response()
        }
        Err(e) => bad(e),
    }
}

async fn player_delete(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    if let Err(r) = authed(&app, bearer(&headers), &peer) {
        return r;
    }
    let app2 = app.clone();
    let res = tokio::task::spawn_blocking(move || app2.player.delete_song(&id)).await.unwrap_or_else(|_| Err("Falha interna.".into()));
    match res {
        Ok(()) => {
            app.player_changed();
            Json(json!({"ok": true})).into_response()
        }
        Err(e) => bad(e),
    }
}

/// Corpo cru do arquivo (pode ter centenas de MB): gravado em partes no disco.
async fn player_upload(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    axum::extract::Path((id, file)): axum::extract::Path<(String, String)>,
    body: axum::body::Body,
) -> Response {
    use tokio::io::AsyncWriteExt;
    if let Err(r) = authed(&app, bearer(&headers), &peer) {
        return r;
    }
    let path = match app.player.upload_path(&id, &file) {
        Ok(p) => p,
        Err(e) => return bad(e),
    };
    let tmp = path.with_extension("parcial");
    let mut out = match tokio::fs::File::create(&tmp).await {
        Ok(f) => f,
        Err(e) => return bad(format!("Não consegui gravar: {e}")),
    };
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let ok = match chunk {
            Ok(b) => out.write_all(&b).await.is_ok(),
            Err(_) => false,
        };
        if !ok {
            drop(out);
            let _ = tokio::fs::remove_file(&tmp).await;
            return bad("Envio interrompido.".into());
        }
    }
    if out.flush().await.is_err() || tokio::fs::rename(&tmp, &path).await.is_err() {
        let _ = tokio::fs::remove_file(&tmp).await;
        return bad("Não consegui gravar o arquivo.".into());
    }
    drop(out);
    let app2 = app.clone();
    let res = tokio::task::spawn_blocking(move || app2.player.add_file(&id, &file)).await.unwrap_or_else(|_| Err("Falha interna.".into()));
    match res {
        Ok(t) => {
            app.player_changed();
            Json(json!({ "track": t })).into_response()
        }
        Err(e) => bad(e),
    }
}

async fn player_remove_file(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    axum::extract::Path((id, file)): axum::extract::Path<(String, String)>,
) -> Response {
    if let Err(r) = authed(&app, bearer(&headers), &peer) {
        return r;
    }
    match app.player.remove_track(&id, &file) {
        Ok(()) => {
            app.player_changed();
            Json(json!({"ok": true})).into_response()
        }
        Err(e) => bad(e),
    }
}

/// Posição e níveis do player a 10 Hz enquanto toca; fim da música avança o
/// repertório (para, ou toca a próxima se "parar no fim" estiver desligado).
pub fn spawn_player_task(app: Shared) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        let mut was_playing = false;
        let mut prep_seen = 0u64;
        loop {
            tick.tick().await;
            let p = app.player.clone();
            let v = p.prep_version.load(Relaxed);
            if v != prep_seen {
                prep_seen = v;
                app.player_changed();
            }
            if p.sh.ended.swap(false, Relaxed) {
                let app2 = app.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    let p = &app2.player;
                    let auto = !p.lib.lock().unwrap().stop_at_end;
                    match p.neighbor(1) {
                        Some(next) => {
                            let _ = p.load(&next);
                            if auto {
                                p.play();
                            }
                        }
                        None => p.stop(),
                    }
                    app2.player_changed();
                })
                .await;
            }
            let playing = p.sh.playing.load(Relaxed);
            if (playing || was_playing) && app.tx.receiver_count() > 0 {
                let _ = app.tx.send(p.tick().to_string().into());
            }
            if playing != was_playing {
                app.player_changed();
            }
            was_playing = playing;
        }
    });
}
