//! Estado do mixer no servidor: configuração atual, cenas, revisão,
//! persistência atômica e entrega de planos ao motor.

use crate::audio::IoLayout;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sona_core::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const STATE_FORMAT: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Persisted {
    pub format: u32,
    pub mixer: MixerConfig,
    #[serde(default)]
    pub scenes: BTreeMap<String, MixerConfig>,
    /// Ordem das cenas (número = posição + 1). Cenas fora da lista vão para o fim, por nome.
    #[serde(default)]
    pub scene_order: Vec<String>,
    /// Música do Player que chama a cena ao ser carregada.
    #[serde(default)]
    pub scene_songs: BTreeMap<String, String>,
}

pub struct Store {
    pub mixer: MixerConfig,
    pub scenes: BTreeMap<String, MixerConfig>,
    pub scene_order: Vec<String>,
    pub scene_songs: BTreeMap<String, String>,
    pub rev: u64,
    pub validation: Validation,
    pub io: IoLayout,
    pub layout: Layout,
    engine: EngineHandle,
    path: PathBuf,
    dirty: bool,
}

#[derive(Debug)]
pub enum PatchError {
    Invalid(String),
    Rejected(Validation),
}

impl std::fmt::Display for PatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PatchError::Invalid(m) => f.write_str(m),
            PatchError::Rejected(v) => {
                let msgs: Vec<_> = v.errors.iter().map(|i| i.message.as_str()).collect();
                write!(f, "Configuração recusada: {}", msgs.join(" "))
            }
        }
    }
}

/// Configuração inicial para a lista de canais atual: um canal mono por
/// entrada do principal (até 24), um estéreo por par L/R dos secundários e das
/// 4 primeiras vagas de rede. Transmissão sai pela vaga de rede 1 (bridge do
/// OBS) e, se houver, também pelo primeiro secundário de saída.
pub fn default_mixer(io: &IoLayout) -> MixerConfig {
    use crate::audio::{NET_BASE, SECONDARY_BASE};
    let mut cfg = MixerConfig::default();
    let pair = |l: usize| OutputPair { left: l, right: l + 1 };
    let present_out = |i: usize| io.outputs.get(i).is_some_and(|p| p.present) && io.outputs.get(i + 1).is_some_and(|p| p.present);
    let mut broadcast = vec![pair(NET_BASE)];
    if present_out(SECONDARY_BASE) {
        broadcast.push(pair(SECONDARY_BASE));
    }
    let primary_pair = |l: usize| present_out(l).then(|| pair(l)).into_iter().collect::<Vec<_>>();
    cfg.buses = vec![
        BusConfig {
            outputs: broadcast,
            limiter: LimiterConfig { enabled: true, ceiling_db: -1.0, release_ms: 80.0 },
            ..BusConfig::new("Transmissão", BusKind::Broadcast)
        },
        BusConfig { outputs: primary_pair(0), ..BusConfig::new("Retorno PA", BusKind::PaReturn) },
        BusConfig { outputs: primary_pair(4), ..BusConfig::new("Gravação", BusKind::Recording) },
        BusConfig {
            outputs: primary_pair(6),
            monitor: Some(MonitorConfig { follow: Some(0), ..Default::default() }),
            ..BusConfig::new("Fone 1", BusKind::Monitor)
        },
        BusConfig {
            outputs: primary_pair(8),
            monitor: Some(MonitorConfig { follow: Some(0), ..Default::default() }),
            ..BusConfig::new("Fone 2", BusKind::Monitor)
        },
    ];
    let push = |cfg: &mut MixerConfig, name: String, source: SourceMap, stereo: bool| {
        cfg.channels.push(ChannelConfig {
            name,
            source,
            fader_db: if stereo { -6.0 } else { OFF_DB },
            sends: vec![
                SendConfig { bus: 0, level_db: 0.0, ..Default::default() },
                SendConfig { bus: 1, enabled: stereo, level_db: OFF_DB, ..Default::default() },
                SendConfig { bus: 2, level_db: 0.0, ..Default::default() },
            ],
            ..Default::default()
        });
    };
    let mut k = 0;
    for p in io.inputs.iter().take(SECONDARY_BASE).filter(|p| p.present) {
        k += 1;
        push(&mut cfg, format!("Ch {k}"), SourceMap::Mono { input: p.index }, false);
    }
    let mut i = SECONDARY_BASE;
    while i < NET_BASE + 8 {
        let p = &io.inputs[i];
        let stereo = p.present && p.name.ends_with(" L") && io.inputs.get(i + 1).is_some_and(|n| n.present && n.name.ends_with(" R"));
        if stereo {
            push(&mut cfg, p.name.trim_end_matches(" L").to_string(), SourceMap::Stereo { left: i, right: i + 1 }, true);
            i += 2;
        } else {
            if p.present {
                push(&mut cfg, p.name.clone(), SourceMap::Mono { input: i }, false);
            }
            i += 1;
        }
    }
    cfg
}

pub use sona_core::level::OFF_DB;

fn primary_channel(p: &crate::audio::Port, n_buses: usize) -> ChannelConfig {
    ChannelConfig {
        name: format!("Ch {}", p.index + 1),
        source: SourceMap::Mono { input: p.index },
        fader_db: OFF_DB,
        sends: (0..n_buses.min(3))
            .map(|b| SendConfig { bus: b, enabled: b != 1, level_db: if b == 1 { OFF_DB } else { 0.0 }, ..Default::default() })
            .collect(),
        ..Default::default()
    }
}

/// Garante um canal para cada entrada do principal (ex.: a mesa foi escolhida
/// depois da primeira configuração, ou o driver tem entradas além das 32, como
/// o Player L/R da Ui24R). Entradas sem canal entram depois do último canal que
/// já usa o principal (ou no começo, se nenhum usa). Índices de solo e cenas
/// são deslocados juntos. `true` se mudou.
pub fn adopt_primary_inputs(mixer: &mut MixerConfig, scenes: &mut BTreeMap<String, MixerConfig>, io: &IoLayout) -> bool {
    use crate::audio::SECONDARY_BASE;
    let used: std::collections::HashSet<usize> = mixer.channels.iter().flat_map(|c| c.source.inputs()).collect();
    let missing: Vec<&crate::audio::Port> =
        io.inputs.iter().take(SECONDARY_BASE).filter(|p| p.present && !used.contains(&p.index)).collect();
    if missing.is_empty() {
        return false;
    }
    let at = mixer.channels.iter().rposition(|c| c.source.inputs().any(|i| i < SECONDARY_BASE)).map(|i| i + 1).unwrap_or(0);
    let new: Vec<ChannelConfig> = missing.iter().map(|p| primary_channel(p, mixer.buses.len())).collect();
    let n = new.len();
    let insert = |m: &mut MixerConfig| {
        let pos = at.min(m.channels.len());
        m.channels.splice(pos..pos, new.iter().cloned());
        for b in &mut m.buses {
            if let Some(mon) = &mut b.monitor {
                for c in &mut mon.solo {
                    if *c >= pos {
                        *c += n;
                    }
                }
            }
        }
    };
    insert(mixer);
    for sc in scenes.values_mut() {
        insert(sc);
    }
    true
}

/// A lista de canais atual tem a Ui24R como principal (portas com o nome da mesa).
pub fn is_ui24r(io: &IoLayout) -> bool {
    use crate::audio::ui24r;
    (0..ui24r::USB_CHANNELS).all(|i| {
        let p = &io.inputs[i];
        p.present && ui24r::input_name(i).is_some_and(|n| p.name == format!("{n} · USB {}", i + 1))
    })
}

/// Com a Ui24R, deixa os canais com a numeração da mesa: o canal que recebe a
/// USB 11 se chama "Ch 1" e vem primeiro; Line In, Master e AUX vêm depois.
/// Só renomeia canais que ainda têm o nome automático ("Ch N" pela USB N);
/// Master e AUX ganham a tag "mix da mesa". Os ajustes de cada canal seguem
/// com ele. Solo e cenas acompanham a nova ordem. `true` se mudou.
pub fn apply_desk_layout(mixer: &mut MixerConfig, scenes: &mut BTreeMap<String, MixerConfig>, io: &IoLayout) -> bool {
    use crate::audio::ui24r;
    if !is_ui24r(io) {
        return false;
    }
    let fix = |m: &mut MixerConfig| -> bool {
        let mut changed = false;
        let desk_input = |c: &ChannelConfig| match c.source {
            SourceMap::Mono { input } if input < ui24r::USB_CHANNELS => Some(input),
            SourceMap::Stereo { left, right } if left < ui24r::USB_CHANNELS && right < ui24r::USB_CHANNELS => Some(left),
            _ => None,
        };
        for c in &mut m.channels {
            let Some(i) = desk_input(c) else { continue };
            let generic = c.name == format!("Ch {}", i + 1) || c.name == format!("USB {}", i + 1) || c.name.trim().is_empty();
            if !generic {
                continue;
            }
            c.name = match c.source {
                SourceMap::Stereo { .. } => ui24r::input_name(i).unwrap().trim_end_matches(" L").to_string(),
                _ => ui24r::input_name(i).unwrap(),
            };
            if ui24r::is_desk_mix(i) && !c.tags.iter().any(|t| t == ui24r::DESK_MIX_TAG) {
                c.tags.push(ui24r::DESK_MIX_TAG.into());
            }
            changed = true;
        }
        // Reordena só as posições ocupadas por canais da mesa; os demais ficam onde estão.
        let slots: Vec<usize> = (0..m.channels.len()).filter(|&k| desk_input(&m.channels[k]).is_some()).collect();
        let mut sorted = slots.clone();
        sorted.sort_by_key(|&k| (ui24r::order(desk_input(&m.channels[k]).unwrap()), k));
        if sorted != slots {
            // perm[antigo] = novo
            let mut perm: Vec<usize> = (0..m.channels.len()).collect();
            for (&dst, &src) in slots.iter().zip(&sorted) {
                perm[src] = dst;
            }
            let mut out = m.channels.clone();
            for (old, c) in m.channels.drain(..).enumerate() {
                out[perm[old]] = c;
            }
            m.channels = out;
            for b in &mut m.buses {
                if let Some(mon) = &mut b.monitor {
                    for c in &mut mon.solo {
                        if let Some(&n) = perm.get(*c) {
                            *c = n;
                        }
                    }
                }
            }
            changed = true;
        }
        changed
    };
    let mut changed = fix(mixer);
    for sc in scenes.values_mut() {
        changed |= fix(sc);
    }
    changed
}

/// Migra arquivos antigos para o formato atual.
pub fn migrate(mut v: Value) -> Result<Persisted, String> {
    let format = v.get("format").and_then(Value::as_u64).unwrap_or(0);
    if format == 0 {
        // Formato 0 (rascunho): o arquivo era só a MixerConfig.
        v = serde_json::json!({ "format": 1, "mixer": v, "scenes": {} });
    }
    if v["format"].as_u64() != Some(STATE_FORMAT as u64) {
        return Err(format!("Formato de estado {} é mais novo que este servidor.", v["format"]));
    }
    serde_json::from_value(v).map_err(|e| e.to_string())
}

/// Copia de `src` para `dst` só as categorias de `mask` (bits de `scope`).
pub fn copy_channel(dst: &mut ChannelConfig, src: &ChannelConfig, mask: u16) {
    if mask & scope::FADER != 0 {
        dst.fader_db = src.fader_db;
    }
    if mask & scope::MUTE != 0 {
        dst.mute = src.mute;
    }
    if mask & scope::PAN != 0 {
        dst.pan = src.pan;
    }
    if mask & scope::INPUT != 0 {
        dst.trim_db = src.trim_db;
        dst.polarity_invert = src.polarity_invert;
    }
    if mask & scope::HIGH_PASS != 0 {
        dst.eq.high_pass_enabled = src.eq.high_pass_enabled;
        dst.eq.high_pass_hz = src.eq.high_pass_hz;
    }
    if mask & scope::EQ != 0 {
        dst.eq.enabled = src.eq.enabled;
        dst.eq.bands = src.eq.bands.clone();
    }
    if mask & scope::GATE != 0 {
        dst.gate = src.gate.clone();
    }
    if mask & scope::COMP != 0 {
        dst.comp = src.comp.clone();
    }
    if mask & scope::SENDS != 0 {
        dst.sends = src.sends.clone();
    }
    if mask & scope::SOURCE != 0 {
        dst.source = src.source;
    }
    if mask & scope::NAME != 0 {
        dst.name = src.name.clone();
        dst.tags = src.tags.clone();
        dst.color = src.color.clone();
    }
}

/// Em bus: `FADER` leva fader, limitador e fone; `MUTE`, o mute; `SENDS`, os envios para outros buses.
pub fn copy_bus(dst: &mut BusConfig, src: &BusConfig, mask: u16) {
    if mask & scope::FADER != 0 {
        dst.fader_db = src.fader_db;
        dst.limiter = src.limiter.clone();
        dst.monitor = src.monitor.clone();
    }
    if mask & scope::MUTE != 0 {
        dst.mute = src.mute;
    }
    if mask & scope::SENDS != 0 {
        dst.bus_sends = src.bus_sends.clone();
    }
}

/// Escrita atômica: arquivo temporário, fsync, rename.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

/// Prepara a configuração salva para o hardware atual. Canais que não existem
/// na lista atual ficam desligados no motor, mas continuam na configuração (a
/// UI mostra como desconectados). Aparelho presente mas fora do ar também gera
/// aviso (o motor já recebe silêncio dele). Vagas de rede sem bridge não avisam.
pub fn runtime_config(cfg: &MixerConfig, io: &IoLayout) -> (MixerConfig, Vec<plan::Issue>) {
    use crate::audio::NET_BASE;
    let mut rt = cfg.clone();
    let mut issues = Vec::new();
    let missing = |list: &[crate::audio::Port], i: usize| list.get(i).is_none_or(|p| !p.present);
    let offline = |list: &[crate::audio::Port], i: usize| list.get(i).is_some_and(|p| p.present && !p.connected && i < NET_BASE);
    for (i, ch) in rt.channels.iter_mut().enumerate() {
        if ch.source.inputs().any(|x| missing(&io.inputs, x)) {
            issues.push(plan::Issue {
                code: "input_disconnected",
                path: format!("/channels/{i}/source"),
                message: format!("A entrada de \"{}\" não existe na configuração de áudio atual.", ch.name),
            });
            ch.source = SourceMap::None;
        } else if ch.source.inputs().any(|x| offline(&io.inputs, x)) {
            issues.push(plan::Issue {
                code: "input_offline",
                path: format!("/channels/{i}/source"),
                message: format!("O aparelho da entrada de \"{}\" está fora do ar.", ch.name),
            });
        }
    }
    for (b, bus) in rt.buses.iter_mut().enumerate() {
        let before = bus.outputs.len();
        bus.outputs.retain(|o| !missing(&io.outputs, o.left) && !missing(&io.outputs, o.right));
        if bus.outputs.len() != before {
            issues.push(plan::Issue {
                code: "output_disconnected",
                path: format!("/buses/{b}/outputs"),
                message: format!("Uma saída de \"{}\" não existe na configuração de áudio atual.", bus.name),
            });
        }
        if bus.outputs.iter().any(|o| offline(&io.outputs, o.left)) {
            issues.push(plan::Issue {
                code: "output_offline",
                path: format!("/buses/{b}/outputs"),
                message: format!("O aparelho de saída de \"{}\" está fora do ar.", bus.name),
            });
        }
    }
    (rt, issues)
}

impl Store {
    pub fn load(path: PathBuf, io: IoLayout, layout: Layout) -> (Store, Engine) {
        let persisted = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Value>(&bytes).map_err(|e| e.to_string()).and_then(migrate) {
                Ok(p) => Some(p),
                Err(e) => {
                    let bad = path.with_extension(format!("corrupt-{}.json", std::process::id()));
                    tracing::error!("Estado ilegível ({e}). Guardei uma cópia em {} e comecei do padrão.", bad.display());
                    let _ = std::fs::copy(&path, &bad);
                    None
                }
            },
            Err(_) => None,
        };
        let fresh = persisted.is_none();
        let Persisted { mut mixer, mut scenes, scene_order, scene_songs, .. } = persisted.unwrap_or_else(|| Persisted {
            format: STATE_FORMAT,
            mixer: default_mixer(&io),
            scenes: BTreeMap::new(),
            scene_order: Vec::new(),
            scene_songs: BTreeMap::new(),
        });
        mixer.ensure_dcas();
        let adopted = adopt_primary_inputs(&mut mixer, &mut scenes, &io);
        let adopted = apply_desk_layout(&mut mixer, &mut scenes, &io) || adopted;
        let (rt, disconnected) = runtime_config(&mixer, &io);
        let (plan, mut validation) = match compile(&rt, &layout) {
            Ok(x) => x,
            Err(v) => {
                tracing::error!("Configuração salva inválida: {:?}. O motor começa vazio.", v.errors);
                (Plan::empty(), v)
            }
        };
        validation.warnings.extend(disconnected);
        let (engine, handle) = Engine::new(layout.clone(), plan);
        let mut store = Store {
            mixer,
            scenes,
            scene_order,
            scene_songs,
            rev: 1,
            validation,
            io,
            layout,
            engine: handle,
            path,
            dirty: fresh || adopted,
        };
        if fresh {
            store.save();
        }
        (store, engine)
    }

    pub fn meters(&self) -> std::sync::Arc<Meters> {
        self.engine.meters.clone()
    }

    /// Troca a lista de canais (nova configuração de áudio) e cria um motor novo
    /// com o mix atual. O motor antigo deve ter sido parado antes.
    pub fn rebuild(&mut self, io: IoLayout, layout: Layout) -> Engine {
        if adopt_primary_inputs(&mut self.mixer, &mut self.scenes, &io) {
            tracing::info!("Canais criados para as entradas do dispositivo principal.");
            self.dirty = true;
        }
        if apply_desk_layout(&mut self.mixer, &mut self.scenes, &io) {
            tracing::info!("Canais organizados com a numeração da Ui24R.");
            self.dirty = true;
        }
        let (rt, disconnected) = runtime_config(&self.mixer, &io);
        let (plan, mut validation) = match compile(&rt, &layout) {
            Ok(x) => x,
            Err(v) => (Plan::empty(), v),
        };
        validation.warnings.extend(disconnected);
        let (engine, handle) = Engine::new(layout.clone(), plan);
        self.engine = handle;
        self.io = io;
        self.layout = layout;
        self.validation = validation;
        self.rev += 1;
        engine
    }

    /// Atualiza nome e estado de um canal de rede (bridge ligou ou saiu) sem
    /// mexer no motor.
    pub fn set_net_port(&mut self, slot: usize, name: Option<&str>) {
        for c in 0..2 {
            let idx = crate::audio::NET_BASE + 2 * slot + c;
            let side = if c == 0 { "L" } else { "R" };
            let label = match name {
                Some(n) => format!("{n} {side}"),
                None => format!("Rede {} {side}", slot + 1),
            };
            for list in [&mut self.io.inputs, &mut self.io.outputs] {
                if let Some(p) = list.get_mut(idx) {
                    p.name = label.clone();
                    p.connected = name.is_some();
                }
            }
        }
        self.rev += 1;
    }

    /// Valida, compila e entrega a nova configuração ao motor.
    pub fn commit(&mut self, next: MixerConfig) -> Result<(), PatchError> {
        let (rt, disconnected) = runtime_config(&next, &self.io);
        let (plan, mut v) = compile(&rt, &self.layout).map_err(PatchError::Rejected)?;
        if let Err(_p) = self.engine.submit(plan) {
            return Err(PatchError::Invalid("O motor de áudio não está recebendo mudanças.".into()));
        }
        v.warnings.extend(disconnected);
        self.mixer = next;
        self.validation = v;
        self.rev += 1;
        self.dirty = true;
        Ok(())
    }

    /// Deixa na mesa os canais que o player precisa (`spec`: nome, porta L,
    /// estéreo). Canal que já existe com a mesma fonte fica com os ajustes;
    /// os de faixa ("MT …") ganham o nome da faixa atual. Canais do player que
    /// sobram são tirados. `true` se mudou.
    pub fn sync_player(&mut self, spec: &[(String, usize, bool)]) -> Result<bool, PatchError> {
        use crate::audio::{PLAYER_BASE, PLAYER_TRACK_BASE};
        let source = |l: usize, st: bool| if st { SourceMap::Stereo { left: l, right: l + 1 } } else { SourceMap::Mono { input: l } };
        let is_player = |c: &ChannelConfig| c.source.inputs().any(|i| (PLAYER_BASE..crate::audio::PORTS).contains(&i));
        let mut next = self.mixer.clone();
        let old = next.channels.clone();
        let wanted: Vec<SourceMap> = spec.iter().map(|(_, l, st)| source(*l, *st)).collect();
        // Mantém (na posição) canais do player que continuam; remove os demais.
        let mut perm: Vec<Option<usize>> = Vec::with_capacity(old.len());
        let mut kept = Vec::with_capacity(old.len());
        for c in old.into_iter() {
            if is_player(&c) && !wanted.contains(&c.source) {
                perm.push(None);
            } else {
                perm.push(Some(kept.len()));
                kept.push(c);
            }
        }
        let mut changed = perm.iter().any(Option::is_none);
        for ((name, l, _), src) in spec.iter().zip(&wanted) {
            match kept.iter_mut().find(|c| c.source == *src) {
                Some(c) => {
                    if *l >= PLAYER_TRACK_BASE && c.name.starts_with("MT ") && c.name != *name {
                        c.name = name.clone();
                        changed = true;
                    }
                }
                None => {
                    let cue = name == "Click + guia";
                    let sends = next
                        .buses
                        .iter()
                        .enumerate()
                        .map(|(b, bus)| {
                            let monitor = bus.kind == BusKind::Monitor;
                            let on = if cue { monitor } else { matches!(bus.kind, BusKind::Broadcast | BusKind::Recording) };
                            SendConfig { bus: b, enabled: on, level_db: if on { 0.0 } else { OFF_DB }, ..Default::default() }
                        })
                        .collect();
                    kept.push(ChannelConfig {
                        name: name.clone(),
                        source: *src,
                        fader_db: if cue { 0.0 } else { -6.0 },
                        sends,
                        tags: vec!["multitrack".into()],
                        ..Default::default()
                    });
                    changed = true;
                }
            }
        }
        if !changed {
            return Ok(false);
        }
        next.channels = kept;
        for b in &mut next.buses {
            if let Some(m) = &mut b.monitor {
                m.solo = m.solo.iter().filter_map(|&c| perm.get(c).copied().flatten()).collect();
            }
        }
        self.commit(next)?;
        Ok(true)
    }

    /// Aplica um JSON Merge Patch (RFC 7386) no caminho dado.
    pub fn patch(&mut self, path: &str, value: Value) -> Result<(), PatchError> {
        let mut doc = serde_json::to_value(&self.mixer).expect("serializa");
        let target = doc.pointer_mut(path).ok_or_else(|| PatchError::Invalid(format!("Caminho {path} não existe.")))?;
        merge(target, value);
        let next: MixerConfig = serde_json::from_value(doc).map_err(|e| PatchError::Invalid(format!("Valor inválido: {e}")))?;
        self.commit(next)
    }

    /// Nomes das cenas na ordem de exibição.
    pub fn scene_names(&self) -> Vec<String> {
        let mut out: Vec<String> = self.scene_order.iter().filter(|n| self.scenes.contains_key(*n)).cloned().collect();
        for n in self.scenes.keys() {
            if !out.contains(n) {
                out.push(n.clone());
            }
        }
        out
    }

    /// Salva o mix atual. Cena nova: escopo padrão (tudo, menos a fonte). Cena
    /// que já existe: só as categorias do escopo dela são atualizadas.
    pub fn save_scene(&mut self, name: &str) {
        match self.scenes.get_mut(name) {
            Some(old) => {
                for (o, cur) in old.channels.iter_mut().zip(&self.mixer.channels) {
                    let scope = o.scope;
                    copy_channel(o, cur, scope);
                }
                for (o, cur) in old.buses.iter_mut().zip(&self.mixer.buses) {
                    let scope = o.scope;
                    copy_bus(o, cur, scope);
                }
            }
            None => {
                let mut sc = self.mixer.clone();
                sc.channels.iter_mut().for_each(|c| (c.scope, c.safe) = (scope::DEFAULT, 0));
                sc.buses.iter_mut().for_each(|b| (b.scope, b.safe) = (scope::DEFAULT, 0));
                self.scenes.insert(name.to_string(), sc);
                self.scene_order = self.scene_names();
            }
        }
        self.rev += 1;
        self.dirty = true;
    }

    pub fn delete_scene(&mut self, name: &str) -> bool {
        let had = self.scenes.remove(name).is_some();
        if had {
            self.scene_order.retain(|n| n != name);
            self.scene_songs.remove(name);
            self.rev += 1;
            self.dirty = true;
        }
        had
    }

    /// Sobe (`delta` < 0) ou desce a cena na lista.
    pub fn move_scene(&mut self, name: &str, delta: i32) -> Result<(), PatchError> {
        let mut order = self.scene_names();
        let at = order.iter().position(|n| n == name).ok_or_else(|| PatchError::Invalid(format!("Cena \"{name}\" não existe.")))?;
        let to = (at as i32 + delta).clamp(0, order.len() as i32 - 1) as usize;
        let n = order.remove(at);
        order.insert(to, n);
        self.scene_order = order;
        self.rev += 1;
        self.dirty = true;
        Ok(())
    }

    /// Liga a cena a uma música do Player (`None` desliga).
    pub fn set_scene_song(&mut self, name: &str, song: Option<String>) -> Result<(), PatchError> {
        if !self.scenes.contains_key(name) {
            return Err(PatchError::Invalid(format!("Cena \"{name}\" não existe.")));
        }
        match song {
            Some(id) => self.scene_songs.insert(name.to_string(), id),
            None => self.scene_songs.remove(name),
        };
        self.rev += 1;
        self.dirty = true;
        Ok(())
    }

    /// Escolhe o que a cena muda em um canal (`bus` = false) ou bus (`bus` = true).
    pub fn set_scene_scope(&mut self, name: &str, bus: bool, index: usize, bits: u16) -> Result<(), PatchError> {
        let sc = self.scenes.get_mut(name).ok_or_else(|| PatchError::Invalid(format!("Cena \"{name}\" não existe.")))?;
        let bits = bits & scope::ALL;
        let slot = if bus { sc.buses.get_mut(index).map(|b| &mut b.scope) } else { sc.channels.get_mut(index).map(|c| &mut c.scope) };
        *slot.ok_or_else(|| PatchError::Invalid("Canal ou bus fora da cena.".into()))? = bits;
        self.rev += 1;
        self.dirty = true;
        Ok(())
    }

    /// Cenas ligadas a uma música do Player.
    pub fn scenes_for_song(&self, song: &str) -> Vec<String> {
        self.scene_names().into_iter().filter(|n| self.scene_songs.get(n).is_some_and(|s| s == song)).collect()
    }

    /// Chama a cena: só muda o que está no escopo dela e não está em Recall Safe.
    /// Fontes dos canais, saídas, tipo e liga/desliga dos buses só mudam se o
    /// escopo incluir a fonte (nunca no padrão).
    pub fn recall_scene(&mut self, name: &str) -> Result<(), PatchError> {
        let scene = self.scenes.get(name).cloned().ok_or_else(|| PatchError::Invalid(format!("Cena \"{name}\" não existe.")))?;
        let mut next = self.mixer.clone();
        for (cur, s) in next.channels.iter_mut().zip(&scene.channels) {
            let mask = s.scope & !cur.safe;
            copy_channel(cur, s, mask);
        }
        let nb = next.buses.len();
        for (cur, s) in next.buses.iter_mut().zip(&scene.buses) {
            let mask = s.scope & !cur.safe;
            copy_bus(cur, s, mask);
        }
        // Envios que apontam para buses que não existem mais caem fora.
        for ch in &mut next.channels {
            ch.sends.retain(|s| s.bus < nb);
        }
        self.commit(next)
    }

    pub fn snapshot(&self) -> Value {
        serde_json::json!({
            "rev": self.rev,
            "mixer": self.mixer,
            "scenes": self.scene_names(),
            "scene_songs": self.scene_songs,
            "scene_scopes": self.scenes.iter().map(|(n, m)| (n.clone(), serde_json::json!({
                "channels": m.channels.iter().map(|c| c.scope).collect::<Vec<_>>(),
                "buses": m.buses.iter().map(|b| b.scope).collect::<Vec<_>>(),
            }))).collect::<BTreeMap<_, _>>(),
            "validation": self.validation,
            "io": self.io,
        })
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    fn backups_dir(&self) -> PathBuf {
        self.path.parent().map(|p| p.join("backups")).unwrap_or_else(|| PathBuf::from("backups"))
    }

    /// Guarda uma cópia do show (mix, cenas, ordem e músicas ligadas). Mantém as 30 mais novas.
    pub fn backup_create(&mut self, label: &str) -> Result<String, String> {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let clean: String = label.chars().filter(|c| c.is_alphanumeric() || *c == '-').take(24).collect();
        let mut name = format!("show-{secs:012}");
        if !clean.is_empty() {
            name = format!("{name}-{clean}");
        }
        let mut n = 0;
        let dir = self.backups_dir();
        let mut file = format!("{name}.json");
        while dir.join(&file).exists() {
            n += 1;
            file = format!("{name}-{n}.json");
        }
        let p = Persisted {
            format: STATE_FORMAT,
            mixer: self.mixer.clone(),
            scenes: self.scenes.clone(),
            scene_order: self.scene_order.clone(),
            scene_songs: self.scene_songs.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&p).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        write_atomic(&dir.join(&file), &bytes).map_err(|e| e.to_string())?;
        let mut all = self.backup_list();
        while all.len() > 30 {
            if let Some(old) = all.pop() {
                let _ = std::fs::remove_file(dir.join(&old.0));
            }
        }
        Ok(file)
    }

    /// Cópias guardadas: (arquivo, segundos desde 1970, bytes), da mais nova para a mais velha.
    pub fn backup_list(&self) -> Vec<(String, u64, u64)> {
        let mut out: Vec<(String, u64, u64)> = std::fs::read_dir(self.backups_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let f = e.file_name().to_string_lossy().into_owned();
                let secs = f.strip_prefix("show-")?.get(..12)?.parse().ok()?;
                f.ends_with(".json").then(|| (f, secs, e.metadata().map(|m| m.len()).unwrap_or(0)))
            })
            .collect();
        out.sort_by(|a, b| b.0.cmp(&a.0));
        out
    }

    /// Volta ao show de uma cópia. Antes, guarda o estado atual para poder desfazer.
    pub fn backup_restore(&mut self, file: &str) -> Result<(), PatchError> {
        if !self.backup_list().iter().any(|b| b.0 == file) {
            return Err(PatchError::Invalid("Essa cópia não existe.".into()));
        }
        let bytes = std::fs::read(self.backups_dir().join(file)).map_err(|e| PatchError::Invalid(e.to_string()))?;
        let value: Value = serde_json::from_slice(&bytes).map_err(|e| PatchError::Invalid(format!("Cópia ilegível: {e}")))?;
        let p = migrate(value).map_err(|e| PatchError::Invalid(format!("Cópia ilegível: {e}")))?;
        let mut mixer = p.mixer;
        mixer.ensure_dcas();
        let mut scenes = p.scenes;
        adopt_primary_inputs(&mut mixer, &mut scenes, &self.io);
        apply_desk_layout(&mut mixer, &mut scenes, &self.io);
        self.backup_create("antes-de-restaurar").map_err(PatchError::Invalid)?;
        self.commit(mixer)?;
        self.scenes = scenes;
        self.scene_order = p.scene_order;
        self.scene_songs = p.scene_songs;
        Ok(())
    }

    pub fn save(&mut self) {
        let p = Persisted {
            format: STATE_FORMAT,
            mixer: self.mixer.clone(),
            scenes: self.scenes.clone(),
            scene_order: self.scene_order.clone(),
            scene_songs: self.scene_songs.clone(),
        };
        match serde_json::to_vec_pretty(&p).map_err(std::io::Error::other).and_then(|b| write_atomic(&self.path, &b)) {
            Ok(()) => self.dirty = false,
            Err(e) => tracing::error!("Falha ao salvar {}: {e}", self.path.display()),
        }
        self.engine.collect();
    }

    pub fn collect(&mut self) {
        self.engine.collect();
    }
}

fn merge(target: &mut Value, patch: Value) {
    match patch {
        Value::Object(map) => {
            if !target.is_object() {
                *target = Value::Object(Default::default());
            }
            let t = target.as_object_mut().unwrap();
            for (k, v) in map {
                if v.is_null() {
                    t.remove(&k);
                } else {
                    merge(t.entry(k).or_insert(Value::Null), v);
                }
            }
        }
        other => *target = other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{config::AudioConfig, host::plan_io};

    #[test]
    fn mesa_escolhida_depois_ganha_canais_no_comeco() {
        // Primeira configuração sem mesa: só canais de rede.
        let (io0, ..) = plan_io(&AudioConfig { primary: "internal".into(), ..Default::default() });
        let mut mixer = default_mixer(&io0);
        assert!(mixer.channels.iter().all(|c| c.source.inputs().all(|i| i >= crate::audio::SECONDARY_BASE)));
        let rede = mixer.channels.len();
        mixer.buses[3].monitor.as_mut().unwrap().solo = vec![0];
        let mut scenes = BTreeMap::from([("Culto".to_string(), mixer.clone())]);
        // Depois a mesa (simulada, 24 entradas) vira o principal.
        let (io1, ..) = plan_io(&AudioConfig { primary: "sim".into(), ..Default::default() });
        assert!(adopt_primary_inputs(&mut mixer, &mut scenes, &io1));
        assert_eq!(mixer.channels.len(), rede + 24);
        assert_eq!(mixer.channels[23].name, "Ch 24");
        assert_eq!(mixer.channels[0].name, "Ch 1");
        assert_eq!(mixer.channels[0].source, SourceMap::Mono { input: 0 });
        assert_eq!(mixer.buses[3].monitor.as_ref().unwrap().solo, vec![24], "solo segue o mesmo canal");
        assert_eq!(scenes["Culto"].channels.len(), rede + 24, "cena deslocada junto");
        // Segunda vez não duplica.
        assert!(!adopt_primary_inputs(&mut mixer, &mut scenes, &io1));
    }
}

#[cfg(test)]
mod extra_tests {
    use super::*;
    use crate::audio::{config::AudioConfig, host::plan_io};

    /// Driver com entradas além das que já têm canal (ex.: Player L/R depois
    /// do 32): os canais novos entram logo depois do último canal da mesa.
    #[test]
    fn entradas_extras_entram_depois_dos_canais_da_mesa() {
        let (io, ..) = plan_io(&AudioConfig { primary: "sim".into(), ..Default::default() });
        let mut mixer = default_mixer(&io);
        // Simula uma instalação antiga que só criou 22 canais da mesa.
        mixer.channels.drain(22..24);
        let total = mixer.channels.len();
        mixer.buses[3].monitor.as_mut().unwrap().solo = vec![1, 22];
        let mut scenes = BTreeMap::new();
        assert!(adopt_primary_inputs(&mut mixer, &mut scenes, &io));
        assert_eq!(mixer.channels.len(), total + 2);
        assert_eq!(mixer.channels[22].name, "Ch 23");
        assert_eq!(mixer.channels[23].source, SourceMap::Mono { input: 23 });
        assert_eq!(mixer.buses[3].monitor.as_ref().unwrap().solo, vec![1, 24], "solo depois do ponto de inserção desloca");
        assert!(!adopt_primary_inputs(&mut mixer, &mut scenes, &io), "não duplica");
    }
}

#[cfg(test)]
mod ui24r_tests {
    use super::*;
    use crate::audio::{ui24r, IoLayout};

    fn io_ui24r() -> IoLayout {
        let mut io = IoLayout::default();
        for i in 0..ui24r::USB_CHANNELS {
            io.set(false, i, format!("{} · USB {}", ui24r::input_name(i).unwrap(), i + 1), "Soundcraft USB Audio ASIO", 1);
            io.set(true, i, format!("USB {}", i + 1), "Soundcraft USB Audio ASIO", 1);
        }
        io
    }

    /// Instalação feita antes do perfil: "Ch N" ligado à USB N. Depois do
    /// perfil, o canal 1 do Sona é o canal 1 da mesa (USB 11), com os ajustes
    /// que já tinha; Master e AUX vão para o fim com a tag.
    #[test]
    fn instalacao_antiga_ganha_numeracao_da_mesa() {
        let mut io_old = io_ui24r();
        for i in 0..ui24r::USB_CHANNELS {
            io_old.inputs[i].name = format!("USB {}", i + 1);
        }
        let mut mixer = default_mixer(&io_old);
        assert_eq!(mixer.channels[10].name, "Ch 11");
        mixer.channels[10].fader_db = -3.0; // era o canal 1 da mesa
        mixer.channels[12].name = "Pastor".into(); // nome dado pelo operador
        let rede = mixer.channels.len() - ui24r::USB_CHANNELS;
        mixer.buses[3].monitor.as_mut().unwrap().solo = vec![10, ui24r::USB_CHANNELS];
        let mut scenes = BTreeMap::from([("Culto".to_string(), mixer.clone())]);
        let io = io_ui24r();
        assert!(apply_desk_layout(&mut mixer, &mut scenes, &io));
        let names: Vec<&str> = mixer.channels.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(&names[..4], ["Ch 1", "Ch 2", "Pastor", "Ch 4"]);
        assert_eq!(names[19], "Ch 20");
        assert_eq!(&names[20..23], ["Line In L", "Line In R", "Master L"]);
        assert_eq!(names[31], "AUX 8");
        assert_eq!(mixer.channels[0].source, SourceMap::Mono { input: 10 });
        assert_eq!(mixer.channels[0].fader_db, -3.0, "ajustes seguem o canal");
        assert_eq!(mixer.channels[22].tags, vec![ui24r::DESK_MIX_TAG.to_string()]);
        assert!(mixer.channels[0].tags.is_empty());
        assert_eq!(mixer.channels.len(), ui24r::USB_CHANNELS + rede, "rede continua");
        assert_eq!(mixer.buses[3].monitor.as_ref().unwrap().solo, vec![0, ui24r::USB_CHANNELS], "solo segue o canal");
        assert_eq!(scenes["Culto"].channels[0].name, "Ch 1", "cenas também");
        assert!(!apply_desk_layout(&mut mixer, &mut scenes, &io), "não mexe de novo");
    }

    #[test]
    fn primeira_configuracao_com_a_ui24r() {
        let io = io_ui24r();
        let mut mixer = default_mixer(&io);
        let mut scenes = BTreeMap::new();
        adopt_primary_inputs(&mut mixer, &mut scenes, &io);
        apply_desk_layout(&mut mixer, &mut scenes, &io);
        assert_eq!(mixer.channels[0].name, "Ch 1");
        assert_eq!(mixer.channels[0].source, SourceMap::Mono { input: 10 });
        assert_eq!(mixer.channels[21].name, "Line In R");
        assert_eq!(mixer.channels[22].name, "Master L");
    }

    #[test]
    fn outras_mesas_nao_mudam() {
        let (io, ..) = crate::audio::host::plan_io(&crate::audio::config::AudioConfig { primary: "sim".into(), ..Default::default() });
        let mut mixer = default_mixer(&io);
        let before = mixer.clone();
        assert!(!apply_desk_layout(&mut mixer, &mut BTreeMap::new(), &io));
        assert_eq!(serde_json::to_value(&mixer).unwrap(), serde_json::to_value(&before).unwrap());
    }
}

#[cfg(test)]
mod player_tests {
    use super::*;
    use crate::audio::{config::AudioConfig, host::plan_io, PLAYER_CUE, PLAYER_SUM, PLAYER_TRACK_BASE};

    #[test]
    fn canais_do_player_seguem_o_modo() {
        let dir = std::env::temp_dir().join(format!("sona-sync-{}", std::process::id()));
        let (io, ..) = plan_io(&AudioConfig { primary: "sim".into(), ..Default::default() });
        let layout = io.to_layout(48_000, 256);
        let (mut store, _engine) = Store::load(dir.join("state.json"), io, layout);
        let base = store.mixer.channels.len();
        let simple = vec![("Player".to_string(), PLAYER_SUM, true), ("Click + guia".to_string(), PLAYER_CUE, true)];
        assert!(store.sync_player(&simple).unwrap());
        assert_eq!(store.mixer.channels.len(), base + 2);
        let cue = &store.mixer.channels[base + 1];
        assert!(!cue.sends[0].enabled, "click nunca na transmissão");
        assert!(cue.sends.iter().any(|s| s.enabled && store.mixer.buses[s.bus].kind == BusKind::Monitor));
        assert!(!store.sync_player(&simple).unwrap(), "idempotente");
        // Faixa por canal: some o "Player", aparecem as faixas; o fone fica com os ajustes.
        store.mixer.channels[base + 1].fader_db = -3.0;
        let split = vec![
            ("Click + guia".to_string(), PLAYER_CUE, true),
            ("MT Baixo".to_string(), PLAYER_TRACK_BASE, false),
            ("MT Teclas".to_string(), PLAYER_TRACK_BASE + 2, true),
        ];
        assert!(store.sync_player(&split).unwrap());
        let names: Vec<&str> = store.mixer.channels[base..].iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Click + guia", "MT Baixo", "MT Teclas"]);
        assert_eq!(store.mixer.channels[base].fader_db, -3.0);
        assert_eq!(store.mixer.channels[base + 2].source, SourceMap::Stereo { left: PLAYER_TRACK_BASE + 2, right: PLAYER_TRACK_BASE + 3 });
        // Outra música: faixa 1 vira "Guitarra" (mesmo canal, nome novo).
        let split2 = vec![("Click + guia".to_string(), PLAYER_CUE, true), ("MT Guitarra".to_string(), PLAYER_TRACK_BASE, false)];
        assert!(store.sync_player(&split2).unwrap());
        assert_eq!(store.mixer.channels.len(), base + 2);
        assert_eq!(store.mixer.channels[base + 1].name, "MT Guitarra");
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod scene_tests {
    use super::*;
    use crate::audio::{config::AudioConfig, host::plan_io};

    fn store(tag: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("sona-scenes-{tag}-{}", std::process::id()));
        let (io, ..) = plan_io(&AudioConfig { primary: "sim".into(), ..Default::default() });
        let layout = io.to_layout(48_000, 256);
        Store::load(dir.join("state.json"), io, layout).0
    }

    #[test]
    fn escopo_limita_o_que_a_cena_muda() {
        let mut s = store("escopo");
        s.mixer.channels[0].fader_db = -10.0;
        s.mixer.channels[0].pan = -0.5;
        s.mixer.channels[0].name = "Pastor".into();
        s.save_scene("Culto");
        // A cena só mexe no fader do canal 0.
        s.set_scene_scope("Culto", false, 0, scope::FADER).unwrap();
        s.mixer.channels[0].fader_db = 0.0;
        s.mixer.channels[0].pan = 0.9;
        s.mixer.channels[0].name = "Outro".into();
        s.recall_scene("Culto").unwrap();
        assert_eq!(s.mixer.channels[0].fader_db, -10.0);
        assert_eq!(s.mixer.channels[0].pan, 0.9, "pan fora do escopo fica como está");
        assert_eq!(s.mixer.channels[0].name, "Outro");
    }

    #[test]
    fn recall_safe_vence_o_escopo() {
        let mut s = store("safe");
        s.mixer.channels[1].mute = false;
        s.save_scene("A");
        s.set_scene_scope("A", false, 1, scope::ALL).unwrap();
        s.mixer.channels[1].mute = true;
        s.mixer.channels[1].safe = scope::MUTE;
        s.recall_scene("A").unwrap();
        assert!(s.mixer.channels[1].mute, "mute protegido não muda");
        assert_eq!(s.mixer.channels[1].safe, scope::MUTE, "a proteção continua");
    }

    #[test]
    fn fonte_so_muda_se_o_escopo_pedir() {
        let mut s = store("fonte");
        let original = s.mixer.channels[0].source;
        s.save_scene("A");
        s.mixer.channels[0].source = SourceMap::None;
        s.recall_scene("A").unwrap();
        assert_eq!(s.mixer.channels[0].source, SourceMap::None, "padrão não toca na fonte");
        s.set_scene_scope("A", false, 0, scope::DEFAULT | scope::SOURCE).unwrap();
        s.recall_scene("A").unwrap();
        assert_eq!(s.mixer.channels[0].source, original);
    }

    #[test]
    fn atualizar_so_grava_o_escopo() {
        let mut s = store("atualizar");
        s.mixer.channels[0].fader_db = -6.0;
        s.mixer.channels[0].pan = 0.2;
        s.save_scene("A");
        s.set_scene_scope("A", false, 0, scope::FADER).unwrap();
        s.mixer.channels[0].fader_db = -20.0;
        s.mixer.channels[0].pan = -1.0;
        s.save_scene("A");
        assert_eq!(s.scenes["A"].channels[0].fader_db, -20.0);
        assert_eq!(s.scenes["A"].channels[0].pan, 0.2, "pan não está no escopo: mantém o antigo");
        assert_eq!(s.scenes["A"].channels[0].scope, scope::FADER, "o escopo não muda ao atualizar");
    }

    #[test]
    fn ordem_e_musica_da_cena() {
        let mut s = store("ordem");
        for n in ["B", "A", "C"] {
            s.save_scene(n);
        }
        assert_eq!(s.scene_names(), ["B", "A", "C"], "ordem de criação, não alfabética");
        s.move_scene("C", -2).unwrap();
        assert_eq!(s.scene_names(), ["C", "B", "A"]);
        s.set_scene_song("A", Some("m1".into())).unwrap();
        assert_eq!(s.scenes_for_song("m1"), ["A"]);
        s.delete_scene("A");
        assert!(s.scenes_for_song("m1").is_empty());
        assert!(s.move_scene("Z", 1).is_err());
    }

    #[test]
    fn cena_antiga_sem_escopo_chama_como_antes() {
        let mut s = store("antiga");
        s.mixer.channels[0].fader_db = -4.0;
        s.mixer.channels[0].name = "Voz".into();
        s.save_scene("Velha");
        // Simula arquivo antigo: os campos novos não existiam.
        let mut v = serde_json::to_value(&s.scenes["Velha"]).unwrap();
        for c in v["channels"].as_array_mut().unwrap() {
            c.as_object_mut().unwrap().remove("scope");
            c.as_object_mut().unwrap().remove("safe");
        }
        s.scenes.insert("Velha".into(), serde_json::from_value(v).unwrap());
        s.mixer.channels[0].fader_db = 0.0;
        s.mixer.channels[0].name = "X".into();
        s.recall_scene("Velha").unwrap();
        assert_eq!(s.mixer.channels[0].fader_db, -4.0);
        assert_eq!(s.mixer.channels[0].name, "Voz");
    }
}

#[cfg(test)]
mod backup_tests {
    use super::*;
    use crate::audio::{config::AudioConfig, host::plan_io};

    fn store(tag: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("sona-bkp-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (io, ..) = plan_io(&AudioConfig { primary: "sim".into(), ..Default::default() });
        let layout = io.to_layout(48_000, 256);
        Store::load(dir.join("state.json"), io, layout).0
    }

    #[test]
    fn copia_e_restaura_mix_e_cenas() {
        let mut st = store("ida");
        st.save_scene("Culto");
        let file = st.backup_create("manha").unwrap();
        let gain = st.mixer.channels[0].trim_db;
        st.mixer.channels[0].trim_db = gain + 6.0;
        st.delete_scene("Culto");
        assert!(st.scene_names().is_empty());
        st.backup_restore(&file).unwrap();
        assert_eq!(st.mixer.channels[0].trim_db, gain);
        assert_eq!(st.scene_names(), vec!["Culto".to_string()]);
        // restaurar guardou o estado de antes
        assert!(st.backup_list().iter().any(|b| b.0.contains("antes-de-restaurar")));
    }

    #[test]
    fn grupos_dca_existem_e_aceitam_ajuste() {
        let mut st = store("dca");
        assert_eq!(st.mixer.dcas.len(), sona_core::DCA_COUNT);
        st.patch("/dcas/0", serde_json::json!({"mute": true, "name": "Banda"})).unwrap();
        st.patch("/channels/0", serde_json::json!({"dca": 1, "mute_safe": true})).unwrap();
        assert!(st.mixer.dcas[0].mute);
        assert_eq!(st.mixer.channels[0].dca, 1);
        // sobrevive à cópia e à restauração
        let f = st.backup_create("g").unwrap();
        st.patch("/dcas/0", serde_json::json!({"mute": false})).unwrap();
        st.backup_restore(&f).unwrap();
        assert!(st.mixer.dcas[0].mute);
    }

    #[test]
    fn nome_fora_da_lista_e_recusado() {
        let mut st = store("nome");
        assert!(st.backup_restore("../state.json").is_err());
        assert!(st.backup_restore("show-000000000001.json").is_err());
    }

    #[test]
    fn guarda_so_as_30_mais_novas() {
        let mut st = store("max");
        for _ in 0..35 {
            st.backup_create("").unwrap();
        }
        assert_eq!(st.backup_list().len(), 30);
    }
}
