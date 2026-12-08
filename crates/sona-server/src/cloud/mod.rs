//! Google Drive para a biblioteca do Player: login (OAuth "app instalado" com
//! PKCE e retorno em 127.0.0.1), navegação nas pastas e importação de uma pasta
//! multitrack como música.
//!
//! Só leitura (`drive.readonly`). Os tokens ficam em `data/cloud/gdrive.json`; o
//! segredo do cliente e os tokens nunca saem nas respostas da API. As URLs do
//! Google são configuráveis (`Endpoints`) para os testes usarem um servidor falso.

use crate::player::{library, Player, AUDIO_EXT};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SCOPE: &str = "https://www.googleapis.com/auth/drive.readonly";
const FOLDER_MIME: &str = "application/vnd.google-apps.folder";
const PENDING_TTL: Duration = Duration::from_secs(600);
const MAX_JOBS: usize = 20;

#[derive(Clone, Debug)]
pub struct Endpoints {
    pub auth: String,
    pub token: String,
    pub api: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Endpoints {
            auth: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            api: "https://www.googleapis.com/drive/v3".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct Saved {
    client_id: String,
    client_secret: String,
    refresh_token: Option<String>,
    access_token: Option<String>,
    /// Segundos desde 1970.
    expires_at: u64,
}

struct Pending {
    verifier: String,
    redirect: String,
    at: Instant,
}

/// Uma importação do Drive em andamento ou terminada.
#[derive(Clone, Debug)]
pub struct Job {
    pub id: u64,
    pub folder: String,
    pub name: String,
    /// "baixando" | "conferindo" | "pronto" | "erro"
    pub state: &'static str,
    pub done: usize,
    pub total: usize,
    pub error: Option<String>,
    pub song: Option<String>,
    pub failed: Vec<(String, String)>,
}

impl Job {
    fn to_json(&self) -> Value {
        json!({
            "id": self.id, "folder": self.folder, "name": self.name, "state": self.state,
            "done": self.done, "total": self.total, "error": self.error, "song": self.song,
            "failed": self.failed.iter().map(|(f, e)| json!({ "file": f, "error": e })).collect::<Vec<_>>(),
        })
    }
}

pub struct Gdrive {
    path: PathBuf,
    tmp: PathBuf,
    ep: Endpoints,
    inner: Mutex<Inner>,
    jobs: Mutex<Vec<Job>>,
    seq: Mutex<u64>,
}

#[derive(Default)]
struct Inner {
    saved: Saved,
    pending: HashMap<String, Pending>,
}

struct Item {
    id: String,
    name: String,
    dir: bool,
    bytes: u64,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn b64url(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn pct(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn random_b64(n: usize) -> String {
    let mut b = vec![0u8; n];
    getrandom::fill(&mut b).expect("gerador aleatório do sistema");
    b64url(&b)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn is_audio_name(name: &str) -> bool {
    Path::new(name).extension().and_then(|e| e.to_str()).is_some_and(|e| AUDIO_EXT.contains(&e.to_lowercase().as_str()))
}

fn agent(url: &str) -> ureq::Agent {
    let local = url.starts_with("http://127.0.0.1") || url.starts_with("http://localhost");
    let mut b = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)));
    if local {
        b = b.proxy(None);
    }
    b.build().into()
}

fn net_err(e: ureq::Error) -> String {
    format!("Sem conexão com o Google: {e}")
}

/// Mensagem do Google para o usuário (corpo de erro JSON do OAuth ou da API).
fn google_error(status: u16, body: &Value) -> String {
    let code = body["error"].as_str().or_else(|| body["error"]["status"].as_str()).unwrap_or("");
    let msg = body["error"]["message"].as_str().or_else(|| body["error_description"].as_str()).unwrap_or("");
    match (status, code) {
        (_, "invalid_grant") => "O Google recusou o login (expirou ou foi revogado). Conecte de novo.".into(),
        (_, "invalid_client") | (_, "unauthorized_client") => {
            "O Google não reconhece este ID de cliente ou segredo. Confira em Configurações.".into()
        }
        (404, _) => "Pasta ou arquivo não encontrado no Drive.".into(),
        (403, _) => format!("O Google negou o acesso{}.", if msg.is_empty() { String::new() } else { format!(": {msg}") }),
        _ => format!("O Google respondeu {status}{}.", if msg.is_empty() { String::new() } else { format!(": {msg}") }),
    }
}

impl Gdrive {
    pub fn open(dir: PathBuf) -> Arc<Gdrive> {
        Self::with_endpoints(dir, Endpoints::default())
    }

    pub fn with_endpoints(dir: PathBuf, ep: Endpoints) -> Arc<Gdrive> {
        let path = dir.join("gdrive.json");
        let saved = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        // Sobras de downloads interrompidos.
        let tmp = dir.join("tmp");
        let _ = std::fs::remove_dir_all(&tmp);
        Arc::new(Gdrive {
            path,
            tmp,
            ep,
            inner: Mutex::new(Inner { saved, pending: HashMap::new() }),
            jobs: Mutex::new(Vec::new()),
            seq: Mutex::new(0),
        })
    }

    fn persist(&self, saved: &Saved) -> Result<(), String> {
        if let Some(d) = self.path.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("Não consegui salvar o login: {e}"))?;
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(saved).unwrap_or_default())
            .map_err(|e| format!("Não consegui salvar o login: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&tmp, &self.path).map_err(|e| format!("Não consegui salvar o login: {e}"))
    }

    pub fn status(&self) -> Value {
        let i = self.inner.lock().unwrap();
        json!({ "configured": !i.saved.client_id.is_empty() && !i.saved.client_secret.is_empty(), "connected": i.saved.refresh_token.is_some(), "client_id": i.saved.client_id })
    }

    pub fn set_credentials(&self, client_id: &str, client_secret: &str) -> Result<(), String> {
        let (id, secret) = (client_id.trim(), client_secret.trim());
        if id.is_empty() || secret.is_empty() || id.len() > 300 || secret.len() > 300 {
            return Err("Preencha o ID do cliente e o segredo.".into());
        }
        let mut i = self.inner.lock().unwrap();
        let mut s = i.saved.clone();
        if s.client_id != id || s.client_secret != secret {
            s = Saved { client_id: id.into(), client_secret: secret.into(), ..Default::default() };
        }
        self.persist(&s)?;
        i.saved = s;
        Ok(())
    }

    pub fn disconnect(&self) -> Result<(), String> {
        let mut i = self.inner.lock().unwrap();
        let s = Saved { refresh_token: None, access_token: None, expires_at: 0, ..i.saved.clone() };
        self.persist(&s)?;
        i.saved = s;
        Ok(())
    }

    /// Começa o login: devolve o endereço do Google que o usuário abre no navegador.
    pub fn begin(&self, redirect: &str) -> Result<String, String> {
        let mut i = self.inner.lock().unwrap();
        if i.saved.client_id.is_empty() || i.saved.client_secret.is_empty() {
            return Err("Salve o ID do cliente e o segredo antes de conectar.".into());
        }
        i.pending.retain(|_, p| p.at.elapsed() < PENDING_TTL);
        let verifier = random_b64(48);
        let challenge = b64url(&Sha256::digest(verifier.as_bytes()));
        let state = random_b64(24);
        let url = format!(
            "{}?client_id={}&redirect_uri={}&response_type=code&scope={}&code_challenge={}&code_challenge_method=S256&access_type=offline&prompt=consent&state={}",
            self.ep.auth,
            pct(&i.saved.client_id),
            pct(redirect),
            pct(SCOPE),
            challenge,
            pct(&state)
        );
        i.pending.insert(state, Pending { verifier, redirect: redirect.into(), at: Instant::now() });
        Ok(url)
    }

    /// Retorno do Google: troca o código pelos tokens. O `state` vale uma vez só.
    pub fn finish(&self, state: &str, code: &str) -> Result<(), String> {
        let (p, id, secret) = {
            let mut i = self.inner.lock().unwrap();
            let p = i
                .pending
                .remove(state)
                .filter(|p| p.at.elapsed() < PENDING_TTL)
                .ok_or("Esse pedido de login não existe ou expirou. Comece de novo.")?;
            (p, i.saved.client_id.clone(), i.saved.client_secret.clone())
        };
        let body = self.token_call(&[
            ("client_id", id.as_str()),
            ("client_secret", secret.as_str()),
            ("code", code),
            ("code_verifier", p.verifier.as_str()),
            ("redirect_uri", p.redirect.as_str()),
            ("grant_type", "authorization_code"),
        ])?;
        let refresh = body["refresh_token"].as_str().ok_or(
            "O Google não devolveu a permissão de uso contínuo. Revogue o Sona em myaccount.google.com/permissions e conecte de novo.",
        )?;
        let mut i = self.inner.lock().unwrap();
        let mut s = i.saved.clone();
        s.refresh_token = Some(refresh.into());
        s.access_token = body["access_token"].as_str().map(String::from);
        s.expires_at = now() + body["expires_in"].as_u64().unwrap_or(0);
        self.persist(&s)?;
        i.saved = s;
        Ok(())
    }

    fn token_call(&self, form: &[(&str, &str)]) -> Result<Value, String> {
        let mut resp = agent(&self.ep.token).post(&self.ep.token).send_form(form.iter().copied()).map_err(net_err)?;
        let status = resp.status().as_u16();
        let body: Value = resp.body_mut().read_json().unwrap_or(Value::Null);
        if status / 100 != 2 {
            return Err(google_error(status, &body));
        }
        Ok(body)
    }

    /// Token de acesso válido; renova com o refresh token quando perto de vencer.
    fn access_token(&self, force: bool) -> Result<String, String> {
        let s = self.inner.lock().unwrap().saved.clone();
        let refresh = s.refresh_token.clone().ok_or("Conecte o Google Drive primeiro.")?;
        if !force {
            if let Some(t) = s.access_token.as_ref().filter(|_| s.expires_at > now() + 60) {
                return Ok(t.clone());
            }
        }
        let body = self.token_call(&[
            ("client_id", s.client_id.as_str()),
            ("client_secret", s.client_secret.as_str()),
            ("refresh_token", refresh.as_str()),
            ("grant_type", "refresh_token"),
        ])?;
        let token = body["access_token"].as_str().ok_or("O Google não devolveu o token de acesso.")?.to_string();
        let mut i = self.inner.lock().unwrap();
        i.saved.access_token = Some(token.clone());
        i.saved.expires_at = now() + body["expires_in"].as_u64().unwrap_or(0);
        let snap = i.saved.clone();
        drop(i);
        let _ = self.persist(&snap);
        Ok(token)
    }

    /// GET autenticado; renova o token e tenta de novo se vier 401.
    fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<ureq::http::Response<ureq::Body>, String> {
        let url = format!("{}{}", self.ep.api, path);
        let mut force = false;
        loop {
            let token = self.access_token(force)?;
            let mut req = agent(&url).get(&url).header("Authorization", &format!("Bearer {token}"));
            for (k, v) in query {
                req = req.query(k, v);
            }
            let mut resp = req.call().map_err(net_err)?;
            let status = resp.status().as_u16();
            if status == 401 && !force {
                force = true;
                continue;
            }
            if status / 100 != 2 {
                let body: Value = resp.body_mut().read_json().unwrap_or(Value::Null);
                return Err(google_error(status, &body));
            }
            return Ok(resp);
        }
    }

    fn children(&self, folder: &str) -> Result<Vec<Item>, String> {
        if folder != "root" && !valid_id(folder) {
            return Err("Pasta inválida.".into());
        }
        let q = format!("'{folder}' in parents and trashed = false");
        let mut out = Vec::new();
        let mut page: Option<String> = None;
        for _ in 0..10 {
            let mut query = vec![
                ("q", q.as_str()),
                ("fields", "nextPageToken,files(id,name,mimeType,size)"),
                ("pageSize", "1000"),
                ("orderBy", "name"),
                ("supportsAllDrives", "true"),
                ("includeItemsFromAllDrives", "true"),
            ];
            if let Some(p) = page.as_deref() {
                query.push(("pageToken", p));
            }
            let mut resp = self.get("/files", &query)?;
            let body: Value = resp.body_mut().read_json().map_err(|e| format!("Resposta do Google ilegível: {e}"))?;
            for f in body["files"].as_array().into_iter().flatten() {
                let (Some(id), Some(name)) = (f["id"].as_str(), f["name"].as_str()) else { continue };
                if name.starts_with('.') {
                    continue;
                }
                out.push(Item {
                    id: id.into(),
                    name: name.into(),
                    dir: f["mimeType"].as_str() == Some(FOLDER_MIME),
                    bytes: f["size"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0),
                });
            }
            page = body["nextPageToken"].as_str().map(String::from);
            if page.is_none() {
                break;
            }
        }
        Ok(out)
    }

    fn folder_name(&self, folder: &str) -> String {
        if folder == "root" {
            return "Meu Drive".into();
        }
        self.get(&format!("/files/{folder}"), &[("fields", "name"), ("supportsAllDrives", "true")])
            .ok()
            .and_then(|mut r| r.body_mut().read_json::<Value>().ok())
            .and_then(|v| v["name"].as_str().map(String::from))
            .unwrap_or_else(|| "Pasta".into())
    }

    /// Lista uma pasta do Drive (`root` = Meu Drive) no formato da biblioteca local.
    pub fn browse(&self, folder: &str) -> Result<Value, String> {
        let items = self.children(folder)?;
        let audio_here = items.iter().filter(|i| !i.dir && is_audio_name(&i.name)).count();
        let dirs: Vec<&Item> = items.iter().filter(|i| i.dir).take(60).collect();
        // Conta os áudios de cada subpasta para marcar as multitrack (em paralelo).
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for chunk in dirs.chunks(8) {
            let res: Vec<(&str, usize)> = std::thread::scope(|sc| {
                let hs: Vec<_> = chunk
                    .iter()
                    .map(|d| {
                        sc.spawn(move || {
                            (
                                d.id.as_str(),
                                self.children(&d.id).map(|c| c.iter().filter(|i| !i.dir && is_audio_name(&i.name)).count()).unwrap_or(0),
                            )
                        })
                    })
                    .collect();
                hs.into_iter().filter_map(|h| h.join().ok()).collect()
            });
            counts.extend(res);
        }
        let mut entries: Vec<Value> = Vec::new();
        for i in &items {
            if i.dir {
                let n = counts.get(i.id.as_str()).copied().unwrap_or(0);
                entries.push(json!({ "kind": "dir", "name": i.name, "path": i.id, "audio": n, "multitrack": n >= 2 }));
            }
        }
        for i in &items {
            if !i.dir && is_audio_name(&i.name) {
                entries.push(json!({ "kind": "file", "name": i.name, "path": i.id, "bytes": i.bytes }));
            }
        }
        entries.truncate(500);
        Ok(
            json!({ "path": folder, "name": self.folder_name(folder), "audio": audio_here, "multitrack": audio_here >= 2, "entries": entries }),
        )
    }

    fn download(&self, id: &str, dst: &Path, expect: u64) -> Result<(), String> {
        let mut resp = self.get(&format!("/files/{id}"), &[("alt", "media"), ("supportsAllDrives", "true")])?;
        let mut out = std::fs::File::create(dst).map_err(|e| format!("não consegui gravar: {e}"))?;
        let n = std::io::copy(&mut resp.body_mut().as_reader().take(4 << 30), &mut out)
            .map_err(|e| format!("o download foi interrompido: {e}"))?;
        if expect > 0 && n != expect {
            return Err(format!("o download veio incompleto ({n} de {expect} bytes)"));
        }
        Ok(())
    }

    pub fn jobs_json(&self) -> Value {
        Value::Array(self.jobs.lock().unwrap().iter().map(Job::to_json).collect())
    }

    fn update_job(&self, id: u64, f: impl FnOnce(&mut Job)) {
        if let Some(j) = self.jobs.lock().unwrap().iter_mut().find(|j| j.id == id) {
            f(j);
        }
    }

    /// Baixa e importa a pasta `folder` em segundo plano. `on_done` roda ao terminar.
    pub fn start_import(
        self: &Arc<Self>,
        player: Arc<Player>,
        folder: &str,
        name: &str,
        on_done: impl FnOnce() + Send + 'static,
    ) -> Result<u64, String> {
        if !valid_id(folder) {
            return Err("Pasta inválida.".into());
        }
        let source = format!("gdrive:{folder}");
        if player.lib.lock().unwrap().songs.iter().any(|s| s.source == source) {
            return Err("Esta pasta já está na biblioteca.".into());
        }
        let id = {
            let mut jobs = self.jobs.lock().unwrap();
            if jobs.iter().any(|j| j.folder == folder && matches!(j.state, "baixando" | "conferindo")) {
                return Err("Esta pasta já está sendo importada.".into());
            }
            let mut seq = self.seq.lock().unwrap();
            *seq += 1;
            jobs.retain(|j| !(j.folder == folder && j.state == "erro"));
            jobs.push(Job {
                id: *seq,
                folder: folder.into(),
                name: name.chars().take(120).collect(),
                state: "baixando",
                done: 0,
                total: 0,
                error: None,
                song: None,
                failed: vec![],
            });
            let extra = jobs.len().saturating_sub(MAX_JOBS);
            jobs.drain(..extra);
            *seq
        };
        let me = self.clone();
        let (folder, name) = (folder.to_string(), name.to_string());
        std::thread::spawn(move || {
            let res = me.run_import(id, &player, &folder, &name, &source);
            if let Err(e) = res {
                me.update_job(id, |j| {
                    j.state = "erro";
                    j.error = Some(e);
                });
            }
            on_done();
        });
        Ok(id)
    }

    fn run_import(&self, id: u64, player: &Player, folder: &str, name: &str, source: &str) -> Result<(), String> {
        let files: Vec<Item> = self.children(folder)?.into_iter().filter(|i| !i.dir && is_audio_name(&i.name)).collect();
        if files.len() < 2 {
            return Err("A pasta precisa de pelo menos 2 arquivos de áudio para ser uma música multitrack.".into());
        }
        if files.len() > crate::audio::PLAYER_TRACKS {
            return Err(format!("A pasta tem {} arquivos; o limite é {} faixas por música.", files.len(), crate::audio::PLAYER_TRACKS));
        }
        self.update_job(id, |j| j.total = files.len());
        let dir = self.tmp.join(format!("job-{id}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("não consegui criar a pasta temporária: {e}"))?;
        let result = (|| {
            let mut paths = Vec::new();
            for (n, f) in files.iter().enumerate() {
                let local = dir.join(f.name.replace(['/', '\\'], "_"));
                self.download(&f.id, &local, f.bytes).map_err(|e| format!("{}: {e}", f.name))?;
                paths.push(local);
                self.update_job(id, |j| j.done = n + 1);
            }
            self.update_job(id, |j| j.state = "conferindo");
            library::import_files(player, name, source, &paths)
        })();
        let _ = std::fs::remove_dir_all(&dir);
        let r = result?;
        self.update_job(id, |j| {
            j.state = "pronto";
            j.song = Some(r.id);
            j.failed = r.failed;
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests;
