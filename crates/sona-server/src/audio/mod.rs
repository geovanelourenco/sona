//! Hospedagem do motor: um dispositivo principal (dita o relógio), dispositivos
//! secundários (cada um com o seu relógio, via ponte de deriva) e vagas de rede
//! para os bridges.
//!
//! Lista plana de canais do motor, com faixas fixas para que trocar um aparelho
//! não embaralhe o roteamento salvo:
//!
//! | faixa | uso |
//! |---|---|
//! | 0..64 | dispositivo principal (Ui24R, simulado) |
//! | 64..96 | dispositivos secundários, na ordem da configuração |
//! | 96..112 | vagas de rede: vaga `i` usa 96 + 2i (L) e 97 + 2i (R) |
//! | 112..164 | player multitrack: soma (112–113), click/guia (114–115), faixa `k` em 116 + 2k (L) e 117 + 2k (R) |

pub mod composite;
pub mod config;
pub mod host;
#[cfg(feature = "hw")]
pub mod hw;
pub mod netslot;
pub mod player_rt;
pub mod sim;
pub mod ui24r;

use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};

pub const PRIMARY_BASE: usize = 0;
pub const PRIMARY_MAX: usize = 64;
pub const SECONDARY_BASE: usize = 64;
pub const SECONDARY_MAX: usize = 32;
pub const NET_BASE: usize = 96;
pub const NET_SLOTS: usize = 8;
pub const PLAYER_BASE: usize = NET_BASE + 2 * NET_SLOTS;
/// Faixas que o player toca ao mesmo tempo.
pub const PLAYER_TRACKS: usize = 24;
pub const PLAYER_SUM: usize = PLAYER_BASE;
pub const PLAYER_CUE: usize = PLAYER_BASE + 2;
pub const PLAYER_TRACK_BASE: usize = PLAYER_BASE + 4;
pub const PORTS: usize = PLAYER_TRACK_BASE + 2 * PLAYER_TRACKS;
/// Canais que o motor aceita (mesa de 32 + rede + faixas do player).
pub const MAX_CHANNELS: usize = 96;

/// Um canal na lista plana de entradas ou saídas do motor.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Port {
    pub index: usize,
    pub name: String,
    pub device: String,
    /// Domínio de relógio / dispositivo. Mesmo número = mesmo aparelho.
    pub domain: u32,
    /// Existe na configuração atual (faixas vazias ficam com `present: false`).
    pub present: bool,
    /// O aparelho ou bridge está ligado agora.
    pub connected: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct IoLayout {
    pub inputs: Vec<Port>,
    pub outputs: Vec<Port>,
}

impl Default for IoLayout {
    fn default() -> Self {
        let blank = |i| Port { index: i, ..Port::default() };
        IoLayout { inputs: (0..PORTS).map(blank).collect(), outputs: (0..PORTS).map(blank).collect() }
    }
}

impl IoLayout {
    pub fn to_layout(&self, sample_rate: u32, block: usize) -> sona_core::Layout {
        let mut l = sona_core::Layout::new(sample_rate as f32, block.max(64), PORTS, PORTS);
        l.max_channels = MAX_CHANNELS;
        l.input_domains = self.inputs.iter().map(|p| p.domain).collect();
        l.output_domains = self.outputs.iter().map(|p| p.domain).collect();
        l
    }

    pub fn set(&mut self, output: bool, index: usize, name: String, device: &str, domain: u32) {
        let list = if output { &mut self.outputs } else { &mut self.inputs };
        if let Some(p) = list.get_mut(index) {
            *p = Port { index, name, device: device.into(), domain, present: true, connected: true };
        }
    }
}

/// Domínios de relógio (para o aviso de laço pela mesa).
pub const DOMAIN_PRIMARY: u32 = 1;
pub const DOMAIN_NET: u32 = 1000;
/// O player gera áudio no relógio do motor, mas não é aparelho (sem laço pela mesa).
pub const DOMAIN_PLAYER: u32 = 2000;

/// Estatísticas da thread de áudio, sem trava.
#[derive(Default)]
pub struct EngineStats {
    pub running: AtomicBool,
    pub sample_rate: AtomicU32,
    pub block: AtomicU32,
    /// Carga do último bloco, em milésimos do orçamento de tempo real.
    pub load_permille: AtomicU32,
    /// Pior carga desde a última leitura.
    pub load_peak_permille: AtomicU32,
    /// Blocos que estouraram o orçamento (equivale a underrun no hardware).
    pub late_blocks: AtomicU64,
    /// Entrada do principal sem dados quando a saída pediu.
    pub input_starved: AtomicU64,
    /// Reserva atual da fila de entrada, em amostras por canal.
    pub input_reserve: AtomicU32,
    pub blocks: AtomicU64,
}

/// Decide, por bloco, se a fila de entrada tem dados ou se segue em silêncio.
/// Espera a reserva encher no começo e depois de cada falta; cada falta
/// aumenta a reserva em meio bloco, até `max`. Só inteiros: serve para a thread
/// de áudio.
pub struct InputGate {
    pub reserve: usize,
    max: usize,
    step: usize,
    hold: bool,
    primed: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Gate {
    Take,
    /// Silêncio. `starved` é verdadeiro só quando faltou dado de verdade.
    Silence {
        starved: bool,
    },
}

impl InputGate {
    pub fn new(block: usize, slack: f32) -> Self {
        InputGate { reserve: (block as f32 * slack) as usize, max: block * 3, step: (block / 2).max(1), hold: true, primed: false }
    }

    /// `avail` e `n` em quadros (amostras por canal).
    pub fn next(&mut self, avail: usize, n: usize) -> Gate {
        if self.hold && avail >= n + self.reserve {
            self.hold = false;
            self.primed = true;
        }
        if !self.hold && avail >= n {
            return Gate::Take;
        }
        let starved = self.primed && !self.hold;
        if starved {
            self.reserve = (self.reserve + self.step).min(self.max);
        }
        self.hold = true;
        Gate::Silence { starved }
    }
}

impl EngineStats {
    pub fn record(&self, elapsed_s: f64, budget_s: f64) {
        let permille = ((elapsed_s / budget_s) * 1000.0).min(u32::MAX as f64) as u32;
        self.load_permille.store(permille, Relaxed);
        self.load_peak_permille.fetch_max(permille, Relaxed);
        self.blocks.fetch_add(1, Relaxed);
        if elapsed_s > budget_s {
            self.late_blocks.fetch_add(1, Relaxed);
        }
    }

    pub fn snapshot(&self, device: &str) -> serde_json::Value {
        serde_json::json!({
            "device": device,
            "running": self.running.load(Relaxed),
            "sample_rate": self.sample_rate.load(Relaxed),
            "block": self.block.load(Relaxed),
            "load": self.load_permille.load(Relaxed) as f32 / 1000.0,
            "load_peak": self.load_peak_permille.swap(0, Relaxed) as f32 / 1000.0,
            "late_blocks": self.late_blocks.load(Relaxed),
            "input_starved": self.input_starved.load(Relaxed),
            "input_reserve": self.input_reserve.load(Relaxed),
            "blocks": self.blocks.load(Relaxed),
        })
    }
}

#[cfg(test)]
mod gate_tests {
    use super::*;

    #[test]
    fn espera_a_reserva_no_comeco_sem_contar_falta() {
        let mut g = InputGate::new(256, 1.0);
        assert_eq!(g.next(256, 256), Gate::Silence { starved: false });
        assert_eq!(g.next(512, 256), Gate::Take);
    }

    #[test]
    fn falta_de_dado_conta_e_aumenta_a_reserva() {
        let mut g = InputGate::new(256, 1.0);
        assert_eq!(g.next(512, 256), Gate::Take);
        assert_eq!(g.next(100, 256), Gate::Silence { starved: true });
        assert_eq!(g.reserve, 256 + 128);
        // segue esperando a reserva maior; não conta de novo enquanto espera
        assert_eq!(g.next(300, 256), Gate::Silence { starved: false });
        assert_eq!(g.next(256 + 384, 256), Gate::Take);
    }

    #[test]
    fn reserva_tem_teto() {
        let mut g = InputGate::new(256, 2.0);
        for _ in 0..20 {
            g.next(1000, 256);
            g.next(0, 256);
        }
        assert_eq!(g.reserve, 256 * 3);
    }
}
