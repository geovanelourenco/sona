//! Configuração do mixer: dados puros, serializáveis. A UI e a persistência
//! trabalham com estes tipos. O motor nunca lê estes tipos diretamente: eles
//! passam por [`crate::plan::compile`] primeiro.

use serde::{Deserialize, Serialize};

/// Versão do formato de configuração. Aumente e escreva uma migração no
/// servidor quando mudar o significado de um campo.
pub const CONFIG_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MixerConfig {
    pub version: u32,
    pub channels: Vec<ChannelConfig>,
    pub buses: Vec<BusConfig>,
    /// Grupos de controle (DCA): [`DCA_COUNT`] no máximo. Faltando entradas, valem o padrão.
    pub dcas: Vec<DcaConfig>,
}

impl Default for MixerConfig {
    fn default() -> Self {
        MixerConfig { version: CONFIG_VERSION, channels: Vec::new(), buses: Vec::new(), dcas: Vec::new() }
    }
}

/// Quantos grupos DCA existem.
pub const DCA_COUNT: usize = 8;

/// Grupo de controle: um fader e um mute que movem vários canais juntos, sem
/// mexer no fader de cada um. Quem participa é o campo `dca` do canal (bits).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DcaConfig {
    pub name: String,
    /// Deslocamento somado ao fader dos membros, em dB (0 = não mexe; no mínimo [`crate::level::OFF_DB`] silencia).
    pub fader_db: f32,
    pub mute: bool,
}

impl Default for DcaConfig {
    fn default() -> Self {
        DcaConfig { name: String::new(), fader_db: 0.0, mute: false }
    }
}

impl MixerConfig {
    /// Garante os [`DCA_COUNT`] grupos, com nome padrão "DCA n".
    pub fn ensure_dcas(&mut self) {
        self.dcas.truncate(DCA_COUNT);
        while self.dcas.len() < DCA_COUNT {
            let n = self.dcas.len() + 1;
            self.dcas.push(DcaConfig { name: format!("DCA {n}"), ..DcaConfig::default() });
        }
    }

    /// Fader e mute de um canal depois dos grupos de que ele participa.
    /// `mute_safe` protege do mute dos grupos (o deslocamento de fader vale sempre).
    pub fn effective(&self, ch: &ChannelConfig) -> (f32, bool) {
        let mut fader = ch.fader_db;
        let mut mute = ch.mute;
        for (i, d) in self.dcas.iter().enumerate().take(DCA_COUNT) {
            if ch.dca & (1 << i) == 0 {
                continue;
            }
            if d.mute && !ch.mute_safe {
                mute = true;
            }
            if d.fader_db <= crate::level::OFF_DB {
                fader = crate::level::OFF_DB;
            } else if fader > crate::level::OFF_DB {
                fader = (fader + d.fader_db).clamp(crate::level::OFF_DB, 10.0);
            }
        }
        (fader, mute)
    }
}

/// De onde o canal lê o sinal. Os índices apontam para a lista plana de
/// entradas do motor (canais físicos e de rede, ver [`crate::plan::Layout`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceMap {
    None,
    Mono { input: usize },
    Stereo { left: usize, right: usize },
}

impl SourceMap {
    pub fn is_stereo(&self) -> bool {
        matches!(self, SourceMap::Stereo { .. })
    }
    pub fn inputs(&self) -> impl Iterator<Item = usize> {
        let (a, b) = match *self {
            SourceMap::None => (None, None),
            SourceMap::Mono { input } => (Some(input), None),
            SourceMap::Stereo { left, right } => (Some(left), Some(right)),
        };
        a.into_iter().chain(b)
    }
}

/// Categorias de ajuste que uma cena pode mudar (bits de `scope` e `safe`).
pub mod scope {
    pub const FADER: u16 = 1 << 0;
    pub const MUTE: u16 = 1 << 1;
    pub const PAN: u16 = 1 << 2;
    /// Ganho de entrada e polaridade.
    pub const INPUT: u16 = 1 << 3;
    pub const HIGH_PASS: u16 = 1 << 4;
    pub const EQ: u16 = 1 << 5;
    pub const GATE: u16 = 1 << 6;
    pub const COMP: u16 = 1 << 7;
    pub const SENDS: u16 = 1 << 8;
    /// Fonte (patch): fora do padrão, trocar a entrada no meio do culto pode tirar o som.
    pub const SOURCE: u16 = 1 << 9;
    /// Nome e tags.
    pub const NAME: u16 = 1 << 10;
    pub const ALL: u16 = (1 << 11) - 1;
    /// O que uma cena muda quando ninguém escolheu: tudo, menos a fonte.
    pub const DEFAULT: u16 = ALL & !SOURCE;
}

fn default_scope() -> u16 {
    scope::DEFAULT
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelConfig {
    pub name: String,
    /// Etiquetas livres ("Vocal", "Banda"…) para achar e filtrar canais.
    pub tags: Vec<String>,
    /// Cor própria do canal (`#rrggbb`). Vazia: usa a cor da primeira tag.
    pub color: String,
    pub source: SourceMap,
    pub trim_db: f32,
    pub polarity_invert: bool,
    pub gate: GateConfig,
    pub eq: EqConfig,
    pub comp: CompConfig,
    pub fader_db: f32,
    pub mute: bool,
    /// -1 (esquerda) a +1 (direita). Em fonte estéreo é balanço.
    pub pan: f32,
    pub sends: Vec<SendConfig>,
    /// Em cena guardada: o que ela muda ao ser chamada (bits de `scope`).
    #[serde(default = "default_scope")]
    pub scope: u16,
    /// Recall Safe, no mix atual: o que nenhuma cena muda neste canal.
    pub safe: u16,
    /// Grupos DCA de que o canal participa (bit `i` = DCA `i + 1`).
    pub dca: u8,
    /// Mute Safe: o mute dos grupos e o "mutar todos" não calam este canal.
    pub mute_safe: bool,
}

impl Default for ChannelConfig {
    fn default() -> Self {
        ChannelConfig {
            name: String::new(),
            tags: Vec::new(),
            color: String::new(),
            source: SourceMap::None,
            trim_db: 0.0,
            polarity_invert: false,
            gate: GateConfig::default(),
            eq: EqConfig::default(),
            comp: CompConfig::default(),
            fader_db: crate::level::OFF_DB,
            mute: false,
            pan: 0.0,
            sends: Vec::new(),
            scope: scope::DEFAULT,
            safe: 0,
            dca: 0,
            mute_safe: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GateConfig {
    pub enabled: bool,
    pub threshold_db: f32,
    pub range_db: f32,
    pub attack_ms: f32,
    pub hold_ms: f32,
    pub release_ms: f32,
}

impl Default for GateConfig {
    fn default() -> Self {
        GateConfig { enabled: false, threshold_db: -50.0, range_db: 60.0, attack_ms: 0.5, hold_ms: 50.0, release_ms: 150.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EqBandKind {
    Peaking,
    LowShelf,
    HighShelf,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EqBand {
    pub enabled: bool,
    pub kind: EqBandKind,
    pub freq_hz: f32,
    pub gain_db: f32,
    pub q: f32,
}

impl Default for EqBand {
    fn default() -> Self {
        EqBand { enabled: true, kind: EqBandKind::Peaking, freq_hz: 1000.0, gain_db: 0.0, q: 0.7 }
    }
}

pub const EQ_BANDS: usize = 4;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EqConfig {
    pub enabled: bool,
    pub high_pass_enabled: bool,
    pub high_pass_hz: f32,
    pub bands: [EqBand; EQ_BANDS],
}

impl Default for EqConfig {
    fn default() -> Self {
        EqConfig {
            enabled: true,
            high_pass_enabled: false,
            high_pass_hz: 80.0,
            bands: [
                EqBand { kind: EqBandKind::LowShelf, freq_hz: 120.0, ..EqBand::default() },
                EqBand { freq_hz: 400.0, q: 1.0, ..EqBand::default() },
                EqBand { freq_hz: 2500.0, q: 1.0, ..EqBand::default() },
                EqBand { kind: EqBandKind::HighShelf, freq_hz: 8000.0, ..EqBand::default() },
            ],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompConfig {
    pub enabled: bool,
    pub threshold_db: f32,
    pub ratio: f32,
    pub knee_db: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub makeup_db: f32,
}

impl Default for CompConfig {
    fn default() -> Self {
        CompConfig { enabled: false, threshold_db: -18.0, ratio: 3.0, knee_db: 6.0, attack_ms: 10.0, release_ms: 120.0, makeup_db: 0.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SendConfig {
    pub bus: usize,
    pub enabled: bool,
    pub level_db: f32,
    /// Pré-fader: o envio não segue o fader do canal (segue o mute).
    pub pre_fader: bool,
}

impl Default for SendConfig {
    fn default() -> Self {
        SendConfig { bus: 0, enabled: true, level_db: 0.0, pre_fader: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BusKind {
    /// Mix da transmissão (OBS).
    Broadcast,
    /// Retorno para a mesa física pelo USB. Desligado por padrão.
    PaReturn,
    Recording,
    /// Fone de um operador. Solo/PFL só afeta este tipo de bus.
    Monitor,
    /// Subgrupo interno.
    Group,
}

/// Par de canais de saída (índices na lista plana de saídas do motor).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputPair {
    pub left: usize,
    pub right: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BusSendConfig {
    pub bus: usize,
    pub level_db: f32,
}

impl Default for BusSendConfig {
    fn default() -> Self {
        BusSendConfig { bus: 0, level_db: 0.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoloMode {
    /// Pré-fader: escuta o canal processado, antes do fader.
    Pfl,
    /// Pós-fader: escuta o canal depois do fader e do pan.
    Afl,
}

/// O que um bus de monitor toca. Com solo ativo, o solo substitui o resto.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MonitorConfig {
    /// Bus que o operador acompanha quando não há solo (ex.: a transmissão).
    pub follow: Option<usize>,
    pub solo: Vec<usize>,
    pub solo_mode: SoloMode,
}

impl Default for MonitorConfig {
    fn default() -> Self {
        MonitorConfig { follow: None, solo: Vec::new(), solo_mode: SoloMode::Pfl }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LimiterConfig {
    pub enabled: bool,
    pub ceiling_db: f32,
    pub release_ms: f32,
}

impl Default for LimiterConfig {
    fn default() -> Self {
        LimiterConfig { enabled: false, ceiling_db: -1.0, release_ms: 80.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BusConfig {
    pub name: String,
    pub kind: BusKind,
    /// Bus desligado não toca em nenhuma saída. Retorno de PA nasce desligado.
    pub enabled: bool,
    pub fader_db: f32,
    pub mute: bool,
    pub limiter: LimiterConfig,
    pub outputs: Vec<OutputPair>,
    pub bus_sends: Vec<BusSendConfig>,
    pub monitor: Option<MonitorConfig>,
    /// Como no canal: só `FADER` (fader, limitador e fone), `MUTE` e `SENDS` valem em bus.
    #[serde(default = "default_scope")]
    pub scope: u16,
    pub safe: u16,
}

impl Default for BusConfig {
    fn default() -> Self {
        BusConfig {
            name: String::new(),
            kind: BusKind::Group,
            enabled: true,
            fader_db: 0.0,
            mute: false,
            limiter: LimiterConfig::default(),
            outputs: Vec::new(),
            bus_sends: Vec::new(),
            monitor: None,
            scope: scope::DEFAULT,
            safe: 0,
        }
    }
}

impl BusConfig {
    pub fn new(name: &str, kind: BusKind) -> Self {
        BusConfig {
            name: name.into(),
            kind,
            enabled: kind != BusKind::PaReturn,
            monitor: (kind == BusKind::Monitor).then(MonitorConfig::default),
            ..BusConfig::default()
        }
    }
}

#[cfg(test)]
mod dca_tests {
    use super::*;

    fn mix() -> MixerConfig {
        let mut m = MixerConfig::default();
        m.ensure_dcas();
        m
    }

    #[test]
    fn sem_grupo_nada_muda() {
        let m = mix();
        let ch = ChannelConfig { fader_db: -6.0, ..Default::default() };
        assert_eq!(m.effective(&ch), (-6.0, false));
    }

    #[test]
    fn fader_do_grupo_soma_e_mute_cala() {
        let mut m = mix();
        m.dcas[0].fader_db = -10.0;
        m.dcas[1].mute = true;
        let ch = ChannelConfig { fader_db: -6.0, dca: 0b01, ..Default::default() };
        assert_eq!(m.effective(&ch), (-16.0, false));
        let ch2 = ChannelConfig { fader_db: -6.0, dca: 0b10, ..Default::default() };
        assert_eq!(m.effective(&ch2), (-6.0, true));
    }

    #[test]
    fn mute_safe_protege_do_mute_do_grupo() {
        let mut m = mix();
        m.dcas[0].mute = true;
        let ch = ChannelConfig { dca: 1, mute_safe: true, fader_db: 0.0, ..Default::default() };
        assert!(!m.effective(&ch).1);
    }

    #[test]
    fn grupo_no_minimo_silencia_e_canal_fechado_continua_fechado() {
        let mut m = mix();
        m.dcas[0].fader_db = crate::level::OFF_DB;
        let ch = ChannelConfig { fader_db: 0.0, dca: 1, ..Default::default() };
        assert_eq!(m.effective(&ch).0, crate::level::OFF_DB);
        m.dcas[0].fader_db = 6.0;
        let off = ChannelConfig { fader_db: crate::level::OFF_DB, dca: 1, ..Default::default() };
        assert_eq!(m.effective(&off).0, crate::level::OFF_DB);
        let loud = ChannelConfig { fader_db: 8.0, dca: 1, ..Default::default() };
        assert_eq!(m.effective(&loud).0, 10.0);
    }

    #[test]
    fn config_antiga_sem_grupos_le_normal() {
        let m: MixerConfig = serde_json::from_str(r#"{"version":1,"channels":[{"name":"x"}],"buses":[]}"#).unwrap();
        assert!(m.dcas.is_empty());
        assert_eq!(m.channels[0].dca, 0);
        assert!(!m.channels[0].mute_safe);
    }
}
