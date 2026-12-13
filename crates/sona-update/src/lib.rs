//! Atualização automática do app (Windows), no modelo do Lumo.
//!
//! Quem publica (o CI, a cada merge na `main`) deixa dois arquivos no mesmo
//! endereço: `<Produto>-Setup.json` (versão, build = commit, sha256) e
//! `<Produto>-Setup.exe`. O app confere ao abrir e a cada 6 horas, baixa o novo
//! em segundo plano, confere o sha256 e **só então** avisa. Nada é instalado
//! sem o operador: ele escolhe "Reiniciar e atualizar" ou a atualização roda
//! no próximo fechamento do app. Nunca no meio do culto.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Descrição do instalador publicado.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetupInfo {
    pub version: String,
    /// Identificação do build (commit). Diferente do instalado = há atualização.
    #[serde(default)]
    pub build: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct Config {
    /// Endereço da pasta que tem os dois arquivos (sem barra no fim).
    pub base_url: String,
    /// Nome dos arquivos, sem extensão: "Sona-Setup" ou "Sona-Bridge-Setup".
    pub asset: String,
    /// Pasta onde o instalador baixado fica guardado.
    pub dir: PathBuf,
    /// Build instalado agora (`"dev"` desliga a atualização).
    pub current_build: String,
}

/// Instalador baixado, conferido e pronto.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Ready {
    pub version: String,
    pub build: String,
    #[serde(skip)]
    pub path: PathBuf,
}

/// O que a interface mostra.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Status {
    /// Há endereço de publicação e este é um build de instalador.
    pub enabled: bool,
    pub checking: bool,
    pub ready: Option<Ready>,
    pub error: Option<String>,
    /// Build instalado.
    pub current: String,
}

const CHECK_EVERY: Duration = Duration::from_secs(6 * 3600);
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(20);

pub struct Updater {
    cfg: Config,
    state: Mutex<Status>,
}

impl Updater {
    pub fn new(cfg: Config) -> Arc<Updater> {
        let enabled = !cfg.base_url.is_empty() && !cfg.current_build.is_empty() && cfg.current_build != "dev";
        let state = Status { enabled, current: cfg.current_build.clone(), ..Default::default() };
        Arc::new(Updater { cfg, state: Mutex::new(state) })
    }

    pub fn status(&self) -> Status {
        self.state.lock().unwrap().clone()
    }

    /// Liga a conferência em segundo plano: logo depois de abrir e a cada 6 horas.
    pub fn spawn(self: &Arc<Self>) {
        if !self.status().enabled {
            return;
        }
        let me = self.clone();
        std::thread::Builder::new()
            .name("sona-update".into())
            .spawn(move || {
                std::thread::sleep(FIRST_CHECK_AFTER);
                loop {
                    me.check();
                    std::thread::sleep(CHECK_EVERY);
                }
            })
            .ok();
    }

    /// Confere, baixa e valida. Seguro de chamar várias vezes. Bloqueia.
    pub fn check(&self) -> Option<Ready> {
        {
            let mut s = self.state.lock().unwrap();
            if !s.enabled || s.checking {
                return s.ready.clone();
            }
            if s.ready.is_some() {
                return s.ready.clone();
            }
            s.checking = true;
        }
        let result = self.fetch_and_download();
        let mut s = self.state.lock().unwrap();
        s.checking = false;
        match result {
            Ok(Some(r)) => {
                tracing::info!("atualização {} ({}) pronta para instalar", r.version, r.build);
                s.error = None;
                s.ready = Some(r);
            }
            Ok(None) => s.error = None,
            Err(e) => {
                tracing::warn!("atualização: {e}");
                s.error = Some(e);
            }
        }
        s.ready.clone()
    }

    fn fetch_and_download(&self) -> Result<Option<Ready>, String> {
        let url = format!("{}/{}.json", self.cfg.base_url.trim_end_matches('/'), self.cfg.asset);
        let agent = agent(Duration::from_secs(20));
        let mut res = agent.get(&url).call().map_err(|e| format!("não consegui conferir {url}: {e}"))?;
        let text = res.body_mut().read_to_string().map_err(|e| e.to_string())?;
        let info: SetupInfo = serde_json::from_str(&text).map_err(|e| format!("descrição da atualização inválida: {e}"))?;
        // Sem build ou sem sha256 não dá para conferir; igual ao instalado: nada a fazer.
        if info.build.is_empty() || info.sha256.len() != 64 || info.build == self.cfg.current_build {
            return Ok(None);
        }
        let path = self.download(&info)?;
        Ok(Some(Ready { version: info.version, build: info.build, path }))
    }

    fn download(&self, info: &SetupInfo) -> Result<PathBuf, String> {
        std::fs::create_dir_all(&self.cfg.dir).map_err(|e| e.to_string())?;
        let safe: String = info.build.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')).collect();
        let final_path = self.cfg.dir.join(format!("{}-{safe}.exe", self.cfg.asset));
        // Baixado antes e inteiro?
        if final_path.exists() {
            if sha256_file(&final_path).as_deref() == Ok(info.sha256.as_str()) {
                return Ok(final_path);
            }
            let _ = std::fs::remove_file(&final_path);
        }
        let url = format!("{}/{}.exe", self.cfg.base_url.trim_end_matches('/'), self.cfg.asset);
        let agent = agent(Duration::from_secs(30 * 60));
        let mut res = agent.get(&url).call().map_err(|e| format!("não consegui baixar {url}: {e}"))?;
        let part = final_path.with_extension("exe.part");
        let mut hasher = Sha256::new();
        {
            let mut out = std::fs::File::create(&part).map_err(|e| e.to_string())?;
            let mut body = res.body_mut().as_reader();
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                let n = body.read(&mut buf).map_err(|e| format!("download interrompido: {e}"))?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
                out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            }
            out.flush().map_err(|e| e.to_string())?;
        }
        if hex::encode(hasher.finalize()) != info.sha256.to_lowercase() {
            let _ = std::fs::remove_file(&part);
            return Err("instalador baixado não confere (sha256)".into());
        }
        std::fs::rename(&part, &final_path).map_err(|e| e.to_string())?;
        Ok(final_path)
    }

    /// Roda o instalador em silêncio (`/S` do NSIS do Tauri: fecha o app em
    /// uso e instala). Com `relaunch`, o instalador abre o app de novo (`/R`).
    /// Só no Windows. Chame depois de parar o áudio e salvar o estado.
    pub fn install(&self, relaunch: bool) -> Result<(), String> {
        let ready = self.status().ready.ok_or("nenhuma atualização pronta")?;
        spawn_installer(&ready.path, relaunch)
    }
}

#[cfg(windows)]
fn spawn_installer(path: &Path, relaunch: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    let args: &[&str] = if relaunch { &["/S", "/R"] } else { &["/S"] };
    std::process::Command::new(path)
        .args(args)
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("não consegui abrir o instalador: {e}"))
}

#[cfg(not(windows))]
fn spawn_installer(_path: &Path, _relaunch: bool) -> Result<(), String> {
    Err("a instalação automática só existe no Windows".into())
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(timeout)).build().into()
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    /// Servidor HTTP mínimo: caminho → corpo.
    fn serve(files: HashMap<String, Vec<u8>>) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let mut s = s;
                let mut line = String::new();
                BufReader::new(s.try_clone().unwrap()).read_line(&mut line).unwrap();
                let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                match files.get(&path) {
                    Some(b) => {
                        let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len());
                        let _ = s.write_all(b);
                    }
                    None => {
                        let _ = write!(s, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    }
                }
            }
        });
        format!("http://127.0.0.1:{port}")
    }

    fn sha(b: &[u8]) -> String {
        hex::encode(Sha256::digest(b))
    }

    fn updater(base: String, current: &str, tag: &str) -> Arc<Updater> {
        let dir = std::env::temp_dir().join(format!("sona-update-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Updater::new(Config { base_url: base, asset: "Sona-Setup".into(), dir, current_build: current.into() })
    }

    fn feed(exe: &[u8], build: &str, hash: &str) -> HashMap<String, Vec<u8>> {
        let json = serde_json::json!({"version": "0.2.0", "build": build, "sha256": hash}).to_string();
        HashMap::from([("/Sona-Setup.json".to_string(), json.into_bytes()), ("/Sona-Setup.exe".to_string(), exe.to_vec())])
    }

    #[test]
    fn baixa_confere_e_fica_pronto() {
        let exe = b"instalador-novo".to_vec();
        let u = updater(serve(feed(&exe, "def456", &sha(&exe))), "abc123", "ok");
        let r = u.check().expect("pronto");
        assert_eq!(r.build, "def456");
        assert_eq!(std::fs::read(&r.path).unwrap(), exe);
        assert!(u.status().ready.is_some());
        assert!(u.status().error.is_none());
        // Segunda conferência não baixa de novo.
        assert_eq!(u.check().unwrap().path, r.path);
    }

    #[test]
    fn mesmo_build_nao_faz_nada() {
        let exe = b"x".to_vec();
        let u = updater(serve(feed(&exe, "abc123", &sha(&exe))), "abc123", "igual");
        assert!(u.check().is_none());
        assert!(u.status().error.is_none());
    }

    #[test]
    fn instalador_corrompido_e_recusado() {
        let u = updater(serve(feed(b"outra-coisa", "def456", &sha(b"instalador-novo"))), "abc123", "ruim");
        assert!(u.check().is_none());
        let st = u.status();
        assert!(st.ready.is_none());
        assert!(st.error.unwrap().contains("sha256"));
        // Nada sobra pela metade.
        let leftovers = std::fs::read_dir(&u.cfg.dir).map(|d| d.flatten().count()).unwrap_or(0);
        assert_eq!(leftovers, 0);
    }

    #[test]
    fn sem_publicacao_vira_erro_e_nao_trava() {
        let u = updater(serve(HashMap::new()), "abc123", "sem");
        assert!(u.check().is_none());
        assert!(u.status().error.is_some());
    }

    #[test]
    fn build_de_desenvolvimento_e_sem_endereco_ficam_desligados() {
        assert!(!updater("http://127.0.0.1:1".into(), "dev", "dev").status().enabled);
        assert!(!updater(String::new(), "abc", "vazio").status().enabled);
        assert!(updater("http://127.0.0.1:1".into(), "abc", "on").status().enabled);
    }

    #[test]
    fn instalar_sem_atualizacao_pronta_falha() {
        assert!(updater("http://127.0.0.1:1".into(), "abc", "nada").install(true).is_err());
    }
}
