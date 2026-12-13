//! Configuração do bridge (`bridge.json`). Guarda o token de sessão, nunca a senha.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Endpoint {
    /// Nome do aparelho. "sim" = aparelho simulado (testes).
    pub device: String,
    pub channels: u16,
}

/// Escuta local: toca uma cópia do que chega (ou do que sai) numa saída deste
/// computador, sem mudar o que vai para o OBS ou para o servidor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Monitor {
    pub device: String,
    /// "receive" (o que chega do servidor) ou "send" (o que este PC envia).
    pub source: String,
    pub volume_db: f32,
}

impl Default for Monitor {
    fn default() -> Self {
        Monitor { device: String::new(), source: "receive".into(), volume_db: -12.0 }
    }
}

/// Sinal extra: mais um par estéreo de envio e/ou de recepção, numa vaga de
/// rede própria. O primeiro sinal é o próprio bridge (`send`/`receive`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Line {
    /// Nome no console (vira o canal da mesa). Vazio: "<bridge> <n>".
    pub name: String,
    pub send: Option<Endpoint>,
    pub receive: Option<Endpoint>,
}

/// Máximo de sinais extras (o servidor tem 8 vagas de rede para todos os bridges).
pub const MAX_LINES: usize = 7;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BridgeConfig {
    /// Endereço do servidor, ex.: "192.168.0.10:7340".
    pub server: String,
    /// Nome do servidor achado na rede (ex.: "Sona (PC-SOM)"). Se o IP mudar,
    /// o bridge procura de novo por este nome.
    pub server_name: String,
    /// Nome deste bridge no console (ex.: "OBS", "Mídia").
    pub name: String,
    /// Token de sessão recebido no login (não é a senha).
    pub token: String,
    /// Aparelho cujo áudio vai para o servidor (ex.: cabo onde o Lumo toca).
    pub send: Option<Endpoint>,
    /// Aparelho que toca o que vem do servidor (ex.: "CABLE Input" para o OBS).
    pub receive: Option<Endpoint>,
    /// Escuta ligada (None = desligada).
    pub monitor: Option<Monitor>,
    /// Sinais extras, além do primeiro (cada um ocupa uma vaga de rede).
    pub lines: Vec<Line>,
    /// Desvio do relógio dos aparelhos simulados, em ppm (testes de deriva).
    pub sim_ppm: f64,
}

impl Default for BridgeConfig {
    fn default() -> Self {
        BridgeConfig {
            server: String::new(),
            server_name: String::new(),
            name: "Bridge".into(),
            token: String::new(),
            send: None,
            receive: None,
            monitor: None,
            lines: Vec::new(),
            sim_ppm: 0.0,
        }
    }
}

impl BridgeConfig {
    pub fn load(path: &Path) -> BridgeConfig {
        std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self).expect("serializa"))?;
        std::fs::rename(tmp, path)
    }

    /// Nome de um sinal extra no console: o dado, ou "<bridge> <n>" (n a partir de 2).
    pub fn line_name(&self, i: usize) -> String {
        let l = self.lines.get(i);
        match l.map(|l| l.name.trim()).filter(|n| !n.is_empty()) {
            Some(n) => n.chars().take(32).collect(),
            None => format!("{} {}", self.name, i + 2).chars().take(32).collect(),
        }
    }

    /// "host:porta" sem esquema; porta 7340 se faltar.
    pub fn server_addr(&self) -> String {
        let s = self.server.trim().trim_start_matches("http://").trim_end_matches('/');
        if s.contains(':') {
            s.to_string()
        } else {
            format!("{s}:7340")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_antiga_sem_sinais_extras_abre() {
        let c: BridgeConfig = serde_json::from_str(r#"{"name":"OBS","send":{"device":"sim","channels":2}}"#).unwrap();
        assert!(c.lines.is_empty());
        assert_eq!(c.name, "OBS");
    }

    #[test]
    fn nome_do_sinal_extra() {
        let mut c = BridgeConfig { name: "OBS".into(), ..Default::default() };
        c.lines = vec![Line { name: "  Mic ".into(), ..Default::default() }, Line::default()];
        assert_eq!(c.line_name(0), "Mic");
        assert_eq!(c.line_name(1), "OBS 3");
    }
}
