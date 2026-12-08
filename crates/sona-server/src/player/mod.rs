//! Player multitrack: biblioteca de músicas (pasta `multitrack/` nos dados),
//! repertório, transporte e mix por faixa. O áudio é decodificado numa thread
//! de disco e entregue ao motor por uma fila sem trava (`audio::player_rt`).
//!
//! Saída: "simples" soma as faixas num canal estéreo "Player"; "faixa por
//! canal" põe cada faixa num canal da mesa. Click e guia (faixas `cue`) nunca
//! entram na soma: vão para o canal "Click + guia", que só toca nos fones.

pub mod decode;
pub mod library;
pub mod markers;
pub mod pitch;

use crate::audio::player_rt::{PlayerRt, PlayerShared, DEST_CUE, DEST_OWN, DEST_SUM, STRIDE};
use crate::audio::PLAYER_TRACKS;
use decode::TrackReader;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Fila entre disco e motor: 1 s.
const RING_SECONDS: usize = 1;
const CHUNK: usize = 1024;
pub const AUDIO_EXT: [&str; 6] = ["wav", "wave", "aif", "aiff", "flac", "mp3"];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TrackMeta {
    /// Nome do arquivo na pasta da música.
    pub file: String,
    pub name: String,
    pub cue: bool,
    /// Saída: "" (automática), "fones", "player" (soma) ou "own" (canal próprio).
    pub out: String,
    /// Marca do tom: a faixa acompanha a troca de tom (padrão por tipo da faixa).
    pub transpose: Option<bool>,
    pub gain_db: f32,
    pub mute: bool,
    pub solo: bool,
    pub channels: u16,
    pub sample_rate: u32,
    pub frames: u64,
}

impl Default for TrackMeta {
    fn default() -> Self {
        TrackMeta {
            file: String::new(),
            name: String::new(),
            cue: false,
            out: String::new(),
            transpose: None,
            gain_db: 0.0,
            mute: false,
            solo: false,
            channels: 2,
            sample_rate: 48_000,
            frames: 0,
        }
    }
}

impl TrackMeta {
    /// Destino efetivo: a escolha da faixa; em automático, click e guia vão
    /// para os fones e as demais para a saída padrão do player.
    pub fn dest(&self, default: Mode) -> u8 {
        match self.out.as_str() {
            "fones" => DEST_CUE,
            "player" => DEST_SUM,
            "own" => DEST_OWN,
            _ if self.cue => DEST_CUE,
            _ => match default {
                Mode::Simple => DEST_SUM,
                Mode::Split => DEST_OWN,
            },
        }
    }

    pub fn seconds(&self) -> f64 {
        self.frames as f64 / self.sample_rate.max(1) as f64
    }

    /// A faixa acompanha a troca de tom: click, guia e contagem nunca; bateria e
    /// percussão começam desligadas (dá para ligar).
    pub fn transposes(&self, no_pitch_words: &[String]) -> bool {
        if self.cue || self.out == "fones" {
            return false;
        }
        self.transpose.unwrap_or_else(|| {
            let n = self.name.to_lowercase();
            !no_pitch_words.iter().any(|w| n.contains(w.as_str()))
        })
    }
}

/// Preparo do tom em andamento (renderização em segundo plano).
#[derive(Default)]
pub struct Prep {
    pub song: String,
    pub shift: i32,
    pub working: bool,
    pub percent: f32,
    pub error: Option<String>,
}

/// Parte da música (Intro, Verso, Refrão…) que começa em `at` segundos.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Section {
    pub name: String,
    pub at: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Song {
    pub id: String,
    pub name: String,
    pub bpm: Option<f32>,
    pub key: String,
    pub tracks: Vec<TrackMeta>,
    /// Partes da música, em ordem de tempo.
    pub sections: Vec<Section>,
    /// Pasta de onde a música foi importada (vazio = enviada pelo navegador).
    pub source: String,
    /// Tom da música, em semitons (-6 a +6). As faixas que acompanham o tom tocam renderizadas.
    pub key_shift: i32,
}

impl Song {
    pub fn seconds(&self) -> f64 {
        self.tracks.iter().map(|t| t.seconds()).fold(0.0, f64::max)
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Simple,
    Split,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Library {
    /// Ordem = repertório.
    pub songs: Vec<Song>,
    pub mode: Mode,
    pub master_db: f32,
    /// Mute geral do player (todas as faixas).
    pub master_mute: bool,
    /// Pastas do computador onde a biblioteca navega.
    pub roots: Vec<String>,
    /// Para no fim de cada música (senão, toca a próxima).
    pub stop_at_end: bool,
    /// Palavras no nome do arquivo que marcam click, guia e contagem (vão para os fones).
    pub cue_words: Vec<String>,
    /// Palavras que marcam faixas que não acompanham a troca de tom.
    pub no_pitch_words: Vec<String>,
}

pub const DEFAULT_CUE_WORDS: [&str; 9] = ["click", "clique", "guia", "guide", "cue", "metronom", "metrônom", "count", "contagem"];
pub const DEFAULT_NO_PITCH_WORDS: [&str; 3] = ["bateria", "percuss", "drum"];

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// Limpa uma lista editada na tela: minúsculas, sem vazios nem repetidos.
fn clean_words(v: &Value) -> Option<Vec<String>> {
    let a = v.as_array()?;
    let mut out: Vec<String> = Vec::new();
    for w in a.iter().filter_map(|x| x.as_str()) {
        let w: String = w.trim().to_lowercase().chars().take(24).collect();
        if !w.is_empty() && !out.contains(&w) && out.len() < 30 {
            out.push(w);
        }
    }
    Some(out)
}

impl Default for Library {
    fn default() -> Self {
        Library {
            songs: Vec::new(),
            mode: Mode::Simple,
            master_db: 0.0,
            master_mute: false,
            roots: Vec::new(),
            stop_at_end: true,
            cue_words: words(&DEFAULT_CUE_WORDS),
            no_pitch_words: words(&DEFAULT_NO_PITCH_WORDS),
        }
    }
}

/// Click, guia e contagem vão para o fone por padrão.
pub fn looks_like_cue(name: &str, cue_words: &[String]) -> bool {
    let n = name.to_lowercase();
    cue_words.iter().any(|k| n.contains(k.as_str()))
}

/// "03_Bateria-L.wav" → "03 Bateria L".
pub fn track_name(file: &str) -> String {
    let stem = Path::new(file).file_stem().and_then(|s| s.to_str()).unwrap_or(file);
    stem.replace(['_', '-'], " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Nome de arquivo seguro (sem pastas, sem caracteres estranhos).
pub fn safe_file_name(name: &str) -> Option<String> {
    let base = name.rsplit(['/', '\\']).next()?.trim();
    let clean: String = base.chars().filter(|c| !c.is_control() && !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|')).collect();
    let ext = Path::new(&clean).extension()?.to_str()?.to_lowercase();
    (!clean.starts_with('.') && clean.len() <= 120 && AUDIO_EXT.contains(&ext.as_str())).then_some(clean)
}

fn db_to_lin(db: f32) -> f32 {
    if db <= -60.0 {
        0.0
    } else {
        10f32.powf(db / 20.0)
    }
}

enum Cmd {
    Load(Vec<PathBuf>),
    Seek(u64),
    Attach(rtrb::Producer<f32>, u32),
    Quit,
}

pub struct Player {
    dir: PathBuf,
    pub lib: Mutex<Library>,
    pub sh: Arc<PlayerShared>,
    pub current: Arc<Mutex<Option<String>>>,
    /// Faixas que falharam ao abrir na música atual.
    pub errors: Arc<Mutex<Vec<String>>>,
    sample_rate: std::sync::atomic::AtomicU32,
    /// Preparo do tom e contador que muda a cada passo (a tela é avisada por ele).
    pub prep: Arc<Mutex<Prep>>,
    pub prep_version: Arc<std::sync::atomic::AtomicU64>,
    tx: Mutex<mpsc::Sender<Cmd>>,
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Player {
    pub fn new(dir: PathBuf, sample_rate: u32) -> Arc<Player> {
        let lib: Library = std::fs::read(dir.join("library.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let sh = Arc::new(PlayerShared::default());
        let errors = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = mpsc::channel();
        let (sh2, err2) = (sh.clone(), errors.clone());
        let worker = std::thread::Builder::new()
            .name("sona-player-disco".into())
            .spawn(move || disk_worker(rx, sh2, err2, sample_rate))
            .expect("thread do player");
        let p = Arc::new(Player {
            dir,
            lib: Mutex::new(lib),
            sh,
            current: Arc::new(Mutex::new(None)),
            errors,
            sample_rate: sample_rate.into(),
            prep: Arc::new(Mutex::new(Prep::default())),
            prep_version: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            tx: Mutex::new(tx),
            worker: Mutex::new(Some(worker)),
        });
        let first = p.lib.lock().unwrap().songs.first().map(|s| s.id.clone());
        if let Some(id) = first {
            let _ = p.load(&id);
        }
        p.apply_gains();
        p
    }

    /// Lado de tempo real para um motor novo (a fila antiga morre com ele).
    pub fn attach(&self, sample_rate: u32) -> PlayerRt {
        let (prod, cons) = rtrb::RingBuffer::new(sample_rate as usize * RING_SECONDS * STRIDE);
        self.sample_rate.store(sample_rate, Relaxed);
        let rt = PlayerRt::new(cons, self.sh.clone());
        let _ = self.tx.lock().unwrap().send(Cmd::Attach(prod, sample_rate));
        rt
    }

    pub fn shutdown(&self) {
        let _ = self.tx.lock().unwrap().send(Cmd::Quit);
        if let Some(t) = self.worker.lock().unwrap().take() {
            let _ = t.join();
        }
    }

    fn song_dir(&self, id: &str) -> PathBuf {
        self.dir.join(id)
    }

    pub fn save(&self) {
        let lib = self.lib.lock().unwrap().clone();
        let _ = std::fs::create_dir_all(&self.dir);
        if let Ok(b) = serde_json::to_vec_pretty(&lib) {
            let _ = crate::state::write_atomic(&self.dir.join("library.json"), &b);
        }
    }

    pub fn current_song(&self) -> Option<Song> {
        let id = self.current.lock().unwrap().clone()?;
        self.lib.lock().unwrap().songs.iter().find(|s| s.id == id).cloned()
    }

    /// Ganhos efetivos (volume, mute, solo, geral) e destino de cada faixa.
    pub fn apply_gains(&self) {
        let lib = self.lib.lock().unwrap();
        let cur = self.current.lock().unwrap().clone();
        let song = cur.and_then(|id| lib.songs.iter().find(|s| s.id == id));
        let tracks: &[TrackMeta] = song.map(|s| s.tracks.as_slice()).unwrap_or(&[]);
        let any_solo = tracks.iter().any(|t| t.solo);
        let master = if lib.master_mute { 0.0 } else { db_to_lin(lib.master_db) };
        for k in 0..PLAYER_TRACKS {
            let (g, dest) = match tracks.get(k) {
                Some(t) => {
                    let audible = !t.mute && (!any_solo || t.solo);
                    (if audible { db_to_lin(t.gain_db) * master } else { 0.0 }, t.dest(lib.mode))
                }
                None => (0.0, DEST_SUM),
            };
            self.sh.set_gain(k, g);
            self.sh.dest[k].store(dest, Relaxed);
        }
    }

    pub fn load(&self, id: &str) -> Result<(), String> {
        let song = self.lib.lock().unwrap().songs.iter().find(|s| s.id == id).cloned().ok_or("Música não encontrada.")?;
        self.sh.playing.store(false, Relaxed);
        let dir = self.song_dir(id);
        let originals: Vec<PathBuf> = song.tracks.iter().take(PLAYER_TRACKS).map(|t| dir.join(&t.file)).collect();
        *self.current.lock().unwrap() = Some(id.to_string());
        self.apply_gains();
        let _ = self.tx.lock().unwrap().send(Cmd::Load(originals.clone()));
        let rate = self.sample_rate.load(Relaxed);
        let shift = song.key_shift.clamp(-pitch::MAX_SHIFT, pitch::MAX_SHIFT);
        self.prep.lock().unwrap().working = false;
        if shift == 0 {
            self.bump_prep();
            return Ok(());
        }
        // Tom: usa os arquivos já renderizados; o que falta é renderizado em segundo plano.
        let np = self.lib.lock().unwrap().no_pitch_words.clone();
        let todo: Vec<(usize, PathBuf, PathBuf)> = song
            .tracks
            .iter()
            .take(PLAYER_TRACKS)
            .enumerate()
            .filter(|(_, t)| t.transposes(&np))
            .map(|(k, t)| (k, originals[k].clone(), pitch::cache_path(&dir, &t.file, shift, rate)))
            .collect();
        let paths_for = move |todo: &[(usize, PathBuf, PathBuf)]| {
            let mut p = originals.clone();
            for (k, _, dst) in todo {
                p[*k] = dst.clone();
            }
            p
        };
        if todo.iter().all(|(_, _, dst)| dst.exists()) {
            let _ = self.tx.lock().unwrap().send(Cmd::Load(paths_for(&todo)));
            self.bump_prep();
            return Ok(());
        }
        *self.prep.lock().unwrap() = Prep { song: id.to_string(), shift, working: true, percent: 0.0, error: None };
        self.bump_prep();
        let (prep, ver, tx) = (self.prep.clone(), self.prep_version.clone(), self.tx.lock().unwrap().clone());
        let id = id.to_string();
        let cur = self.current.clone();
        std::thread::Builder::new()
            .name("sona-player-tom".into())
            .spawn(move || {
                let n = todo.len().max(1) as f32;
                let mut failed: Option<String> = None;
                for (i, (_, src, dst)) in todo.iter().enumerate() {
                    if dst.exists() {
                        continue;
                    }
                    let base = i as f32 / n;
                    let (prep2, ver2, id2) = (prep.clone(), ver.clone(), id.clone());
                    let r = pitch::render(src, dst, shift, rate, &|f| {
                        let mut p = prep2.lock().unwrap();
                        // Mudou de música ou de tom no meio: o resultado deste preparo não vale mais.
                        if p.song != id2 || p.shift != shift {
                            return;
                        }
                        let pct = base + f / n;
                        if pct - p.percent >= 0.02 {
                            p.percent = pct;
                            ver2.fetch_add(1, Relaxed);
                        }
                    });
                    if let Err(e) = r {
                        failed = Some(e);
                        break;
                    }
                }
                let mut p = prep.lock().unwrap();
                if p.song != id || p.shift != shift || !p.working {
                    return;
                }
                p.working = false;
                p.percent = 1.0;
                match failed {
                    Some(e) => p.error = Some(e),
                    None if cur.lock().unwrap().as_deref() == Some(id.as_str()) => {
                        let _ = tx.send(Cmd::Load(paths_for(&todo)));
                    }
                    None => {}
                }
                ver.fetch_add(1, Relaxed);
            })
            .map_err(|e| format!("Não consegui iniciar o preparo do tom: {e}"))?;
        Ok(())
    }

    fn bump_prep(&self) {
        self.prep_version.fetch_add(1, Relaxed);
    }

    pub fn play(&self) {
        if self.prep.lock().unwrap().working {
            return;
        }
        if self.current_song().is_some_and(|s| !s.tracks.is_empty()) {
            self.sh.ended.store(false, Relaxed);
            self.sh.playing.store(true, Relaxed);
        }
    }

    pub fn pause(&self) {
        self.sh.playing.store(false, Relaxed);
    }

    pub fn seek_seconds(&self, s: f64) {
        let f = (s.max(0.0) * self.sample_rate.load(Relaxed) as f64) as u64;
        let _ = self.tx.lock().unwrap().send(Cmd::Seek(f));
    }

    pub fn stop(&self) {
        self.pause();
        self.seek_seconds(0.0);
    }

    /// Música vizinha no repertório (`delta` = +1 próxima, -1 anterior).
    pub fn neighbor(&self, delta: isize) -> Option<String> {
        let lib = self.lib.lock().unwrap();
        let cur = self.current.lock().unwrap().clone()?;
        let i = lib.songs.iter().position(|s| s.id == cur)? as isize + delta;
        (i >= 0).then(|| lib.songs.get(i as usize).map(|s| s.id.clone())).flatten()
    }

    pub fn create_song(&self, name: &str) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Dê um nome à música.".into());
        }
        let base: String = name
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>()
            .split('-')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        let base = if base.is_empty() { "musica".to_string() } else { base.chars().take(40).collect() };
        let mut lib = self.lib.lock().unwrap();
        let mut id = base.clone();
        let mut n = 2;
        while lib.songs.iter().any(|s| s.id == id) || self.song_dir(&id).exists() {
            id = format!("{base}-{n}");
            n += 1;
        }
        std::fs::create_dir_all(self.song_dir(&id)).map_err(|e| format!("Não consegui criar a pasta: {e}"))?;
        lib.songs.push(Song { id: id.clone(), name: name.chars().take(80).collect(), ..Default::default() });
        drop(lib);
        self.save();
        if self.current.lock().unwrap().is_none() {
            let _ = self.load(&id);
        }
        Ok(id)
    }

    /// Caminho onde gravar um arquivo enviado (antes de `add_file`).
    pub fn upload_path(&self, id: &str, file: &str) -> Result<PathBuf, String> {
        if !self.lib.lock().unwrap().songs.iter().any(|s| s.id == id) {
            return Err("Música não encontrada.".into());
        }
        let f = safe_file_name(file).ok_or("Arquivo não aceito. Use WAV, AIFF, FLAC ou MP3.")?;
        Ok(self.song_dir(id).join(f))
    }

    /// Lê o arquivo já gravado e o põe como faixa da música.
    pub fn add_file(&self, id: &str, file: &str) -> Result<TrackMeta, String> {
        let path = self.upload_path(id, file)?;
        let info = decode::probe(&path).inspect_err(|_| {
            let _ = std::fs::remove_file(&path);
        })?;
        let fname = path.file_name().and_then(|f| f.to_str()).unwrap_or(file).to_string();
        let name = track_name(&fname);
        let meta = TrackMeta {
            cue: looks_like_cue(&name, &self.lib.lock().unwrap().cue_words),
            name,
            file: fname.clone(),
            channels: info.channels,
            sample_rate: info.sample_rate,
            frames: info.frames,
            ..Default::default()
        };
        {
            let mut lib = self.lib.lock().unwrap();
            let song = lib.songs.iter_mut().find(|s| s.id == id).ok_or("Música não encontrada.")?;
            if let Some(t) = song.tracks.iter_mut().find(|t| t.file == fname) {
                t.channels = info.channels;
                t.sample_rate = info.sample_rate;
                t.frames = info.frames;
            } else {
                if song.tracks.len() >= PLAYER_TRACKS {
                    return Err(format!("Limite de {PLAYER_TRACKS} faixas por música."));
                }
                song.tracks.push(meta.clone());
                song.tracks.sort_by_key(|t| t.file.to_lowercase());
            }
        }
        self.save();
        if self.current.lock().unwrap().as_deref() == Some(id) && !self.sh.playing.load(Relaxed) {
            let _ = self.load(id);
        }
        Ok(meta)
    }

    pub fn delete_song(&self, id: &str) -> Result<(), String> {
        {
            let mut lib = self.lib.lock().unwrap();
            let before = lib.songs.len();
            lib.songs.retain(|s| s.id != id);
            if lib.songs.len() == before {
                return Err("Música não encontrada.".into());
            }
        }
        if self.current.lock().unwrap().as_deref() == Some(id) {
            self.pause();
            *self.current.lock().unwrap() = None;
            let _ = self.tx.lock().unwrap().send(Cmd::Load(Vec::new()));
            let first = self.lib.lock().unwrap().songs.first().map(|s| s.id.clone());
            if let Some(f) = first {
                let _ = self.load(&f);
            }
        }
        let _ = std::fs::remove_dir_all(self.song_dir(id));
        self.save();
        Ok(())
    }

    pub fn remove_track(&self, id: &str, file: &str) -> Result<(), String> {
        {
            let mut lib = self.lib.lock().unwrap();
            let song = lib.songs.iter_mut().find(|s| s.id == id).ok_or("Música não encontrada.")?;
            song.tracks.retain(|t| t.file != file);
        }
        if let Some(f) = safe_file_name(file) {
            let _ = std::fs::remove_file(self.song_dir(id).join(f));
        }
        self.save();
        if self.current.lock().unwrap().as_deref() == Some(id) {
            let _ = self.load(id);
        }
        Ok(())
    }

    /// Muda nome, BPM, tom e mix das faixas. A ordem das faixas não muda aqui.
    pub fn update_song(&self, id: &str, patch: &Value) -> Result<(), String> {
        let mut lib = self.lib.lock().unwrap();
        let np = lib.no_pitch_words.clone();
        let song = lib.songs.iter_mut().find(|s| s.id == id).ok_or("Música não encontrada.")?;
        if let Some(n) = patch["name"].as_str().map(str::trim).filter(|n| !n.is_empty()) {
            song.name = n.chars().take(80).collect();
        }
        let before = (song.key_shift, song.tracks.iter().map(|t| (t.transposes(&np), t.out.clone())).collect::<Vec<_>>());
        if let Some(k) = patch["key_shift"].as_i64() {
            song.key_shift = (k as i32).clamp(-pitch::MAX_SHIFT, pitch::MAX_SHIFT);
        }
        if patch.get("bpm").is_some() {
            song.bpm = patch["bpm"].as_f64().map(|b| b as f32).filter(|b| (20.0..=400.0).contains(b));
        }
        if let Some(k) = patch["key"].as_str() {
            song.key = k.trim().chars().take(12).collect();
        }
        if let Some(list) = patch["sections"].as_array() {
            let mut v: Vec<Section> = list
                .iter()
                .filter_map(|x| {
                    let name: String = x["name"].as_str()?.trim().chars().take(40).collect();
                    let at = x["at"].as_f64().filter(|a| a.is_finite() && *a >= 0.0)?;
                    (!name.is_empty()).then_some(Section { name, at })
                })
                .take(64)
                .collect();
            v.sort_by(|a, b| a.at.total_cmp(&b.at));
            song.sections = v;
        }
        if let Some(list) = patch["tracks"].as_array() {
            for tp in list {
                let Some(file) = tp["file"].as_str() else { continue };
                let Some(t) = song.tracks.iter_mut().find(|t| t.file == file) else { continue };
                if let Some(n) = tp["name"].as_str().map(str::trim).filter(|n| !n.is_empty()) {
                    t.name = n.chars().take(40).collect();
                }
                if let Some(v) = tp["gain_db"].as_f64() {
                    t.gain_db = (v as f32).clamp(-60.0, 10.0);
                }
                if let Some(v) = tp["mute"].as_bool() {
                    t.mute = v;
                }
                if let Some(v) = tp["solo"].as_bool() {
                    t.solo = v;
                }
                if let Some(v) = tp["cue"].as_bool() {
                    t.cue = v;
                }
                if let Some(v) = tp["out"].as_str() {
                    t.out = if ["fones", "player", "own"].contains(&v) { v.to_string() } else { String::new() };
                }
                if tp.get("transpose").is_some() {
                    t.transpose = tp["transpose"].as_bool();
                }
            }
        }
        let song = lib.songs.iter().find(|s| s.id == id).expect("existe");
        let after = (song.key_shift, song.tracks.iter().map(|t| (t.transposes(&np), t.out.clone())).collect::<Vec<_>>());
        drop(lib);
        self.apply_gains();
        self.save();
        // Tom ou marcas de tom mudaram na música atual: recarrega (renderiza o que falta).
        if before != after && self.current.lock().unwrap().as_deref() == Some(id) {
            let _ = self.load(id);
        }
        Ok(())
    }

    pub fn set_source(&self, id: &str, source: &str) {
        if let Some(s) = self.lib.lock().unwrap().songs.iter_mut().find(|s| s.id == id) {
            s.source = source.to_string();
        }
        self.save();
    }

    /// Troca as pastas da biblioteca (só as que existem).
    pub fn set_roots(&self, roots: &[String]) -> Result<(), String> {
        let mut clean = Vec::new();
        for r in roots {
            let p = std::fs::canonicalize(r.trim()).map_err(|_| format!("Pasta não encontrada: {r}"))?;
            if !p.is_dir() {
                return Err(format!("Isso não é uma pasta: {r}"));
            }
            let s = p.to_string_lossy().into_owned();
            if !clean.contains(&s) {
                clean.push(s);
            }
        }
        self.lib.lock().unwrap().roots = clean;
        self.save();
        Ok(())
    }

    pub fn reorder(&self, ids: &[String]) {
        let mut lib = self.lib.lock().unwrap();
        lib.songs.sort_by_key(|s| ids.iter().position(|i| *i == s.id).unwrap_or(usize::MAX));
        drop(lib);
        self.save();
    }

    pub fn set_settings(&self, v: &Value) {
        let mut lib = self.lib.lock().unwrap();
        if let Some(m) = v["mode"].as_str() {
            lib.mode = if m == "split" { Mode::Split } else { Mode::Simple };
        }
        if let Some(db) = v["master_db"].as_f64() {
            lib.master_db = (db as f32).clamp(-60.0, 10.0);
        }
        if let Some(b) = v["stop_at_end"].as_bool() {
            lib.stop_at_end = b;
        }
        if let Some(b) = v["master_mute"].as_bool() {
            lib.master_mute = b;
        }
        if let Some(w) = clean_words(&v["cue_words"]) {
            lib.cue_words = w;
        }
        if let Some(w) = clean_words(&v["no_pitch_words"]) {
            lib.no_pitch_words = w;
        }
        drop(lib);
        self.apply_gains();
        self.save();
    }

    pub fn position_seconds(&self) -> f64 {
        self.sh.position.load(Relaxed) as f64 / self.sample_rate.load(Relaxed).max(1) as f64
    }

    /// Estado para a tela.
    pub fn snapshot(&self) -> Value {
        let lib = self.lib.lock().unwrap().clone();
        let current = self.current.lock().unwrap().clone();
        let prep = {
            let p = self.prep.lock().unwrap();
            Prep { song: p.song.clone(), shift: p.shift, working: p.working, percent: p.percent, error: p.error.clone() }
        };
        let songs: Vec<Value> = lib
            .songs
            .iter()
            .map(|s| json!({ "id": s.id, "name": s.name, "bpm": s.bpm, "key": s.key, "seconds": s.seconds(), "tracks": s.tracks, "sections": s.sections, "key_shift": s.key_shift, "source": s.source }))
            .collect();
        json!({
            "songs": songs,
            "mode": lib.mode,
            "master_db": lib.master_db,
            "master_mute": lib.master_mute,
            "roots": lib.roots,
            "cue_words": lib.cue_words,
            "no_pitch_words": lib.no_pitch_words,
            "stop_at_end": lib.stop_at_end,
            "current": current,
            "playing": self.sh.playing.load(Relaxed),
            "position": self.position_seconds(),
            "underruns": self.sh.underruns.load(Relaxed),
            "errors": self.errors.lock().unwrap().clone(),
            "prep": { "song": prep.song, "shift": prep.shift, "working": prep.working, "percent": prep.percent, "error": prep.error },
        })
    }

    /// Posição e níveis por faixa (enviado a ~10 Hz).
    pub fn tick(&self) -> Value {
        let n = self.current_song().map(|s| s.tracks.len()).unwrap_or(0).min(PLAYER_TRACKS);
        let peaks: Vec<f64> = (0..n).map(|k| ((self.sh.take_peak(k) as f64) * 1000.0).round() / 1000.0).collect();
        json!({ "type": "player.tick", "position": self.position_seconds(), "playing": self.sh.playing.load(Relaxed), "peaks": peaks })
    }

    /// Canais que a mesa precisa para o modo atual: (nome, porta L, estéreo).
    pub fn channel_spec(&self) -> Vec<(String, usize, bool)> {
        use crate::audio::{PLAYER_CUE, PLAYER_SUM, PLAYER_TRACK_BASE};
        let lib = self.lib.lock().unwrap();
        if lib.songs.is_empty() {
            return Vec::new();
        }
        let mut v = vec![("Click + guia".to_string(), PLAYER_CUE, true)];
        let cur = self.current.lock().unwrap().clone();
        let tracks: &[TrackMeta] = cur.and_then(|id| lib.songs.iter().find(|s| s.id == id)).map(|s| s.tracks.as_slice()).unwrap_or(&[]);
        let tracks = &tracks[..tracks.len().min(PLAYER_TRACKS)];
        // A soma existe quando a saída padrão é a soma ou quando alguma faixa pediu a soma.
        if lib.mode == Mode::Simple || tracks.iter().any(|t| t.dest(lib.mode) == DEST_SUM) {
            v.insert(0, ("Player".to_string(), PLAYER_SUM, true));
        }
        for (k, t) in tracks.iter().enumerate() {
            if t.dest(lib.mode) == DEST_OWN {
                v.push((format!("MT {}", t.name), PLAYER_TRACK_BASE + 2 * k, t.channels > 1));
            }
        }
        v
    }
}

fn disk_worker(rx: mpsc::Receiver<Cmd>, sh: Arc<PlayerShared>, errors: Arc<Mutex<Vec<String>>>, mut rate: u32) {
    let mut prod: Option<rtrb::Producer<f32>> = None;
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut readers: Vec<Option<TrackReader>> = Vec::new();
    let mut written: u64 = 0;
    let mut total: u64 = 0;
    let mut tmp = vec![vec![0.0f32; 2 * CHUNK]; PLAYER_TRACKS];
    let mut frame_buf = vec![0.0f32; STRIDE * CHUNK];

    // Esvazia a fila no motor e espera ele confirmar (no máximo 300 ms: sem
    // motor rodando, ninguém confirma e a fila já não importa).
    let flush = |sh: &PlayerShared, to: u64| {
        sh.ready.store(false, Release);
        sh.seek_to.store(to, Relaxed);
        sh.eof_at.store(u64::MAX, Release);
        let req = sh.flush_req.fetch_add(1, Release) + 1;
        let t0 = Instant::now();
        while sh.flush_ack.load(Acquire) < req && t0.elapsed() < Duration::from_millis(300) {
            std::thread::sleep(Duration::from_millis(2));
        }
        if sh.flush_ack.load(Acquire) < req {
            sh.position.store(to, Relaxed);
        }
    };
    let open_all = |paths: &[PathBuf], rate: u32, errors: &Mutex<Vec<String>>| -> (Vec<Option<TrackReader>>, u64) {
        let mut errs = Vec::new();
        let rs: Vec<Option<TrackReader>> = paths
            .iter()
            .map(|p| match TrackReader::open(p, rate) {
                Ok(r) => Some(r),
                Err(e) => {
                    errs.push(format!("{}: {e}", p.file_name().and_then(|f| f.to_str()).unwrap_or("?")));
                    None
                }
            })
            .collect();
        let total = rs.iter().flatten().map(|r| r.out_frames()).max().unwrap_or(0);
        *errors.lock().unwrap() = errs;
        (rs, total)
    };

    loop {
        let full = prod.as_ref().is_none_or(|p| p.slots() < STRIDE * CHUNK) || written >= total;
        let cmd = if full { rx.recv_timeout(Duration::from_millis(5)) } else { rx.try_recv().map_err(|_| mpsc::RecvTimeoutError::Timeout) };
        match cmd {
            Ok(Cmd::Quit) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(Cmd::Load(p)) => {
                flush(&sh, 0);
                paths = p;
                let (rs, t) = open_all(&paths, rate, &errors);
                readers = rs;
                total = t;
                written = 0;
            }
            Ok(Cmd::Seek(f)) => {
                let f = f.min(total);
                flush(&sh, f);
                for r in readers.iter_mut().flatten() {
                    r.seek(f);
                }
                written = f;
            }
            Ok(Cmd::Attach(p, sr)) => {
                let pos = sh.position.load(Relaxed);
                if sr != rate {
                    // Taxa nova: reabre com a conversão certa, no mesmo instante.
                    let secs = pos as f64 / rate as f64;
                    rate = sr;
                    let (rs, t) = open_all(&paths, rate, &errors);
                    readers = rs;
                    total = t;
                    let f = (secs * rate as f64) as u64;
                    sh.position.store(f, Relaxed);
                }
                let pos = sh.position.load(Relaxed).min(total);
                for r in readers.iter_mut().flatten() {
                    r.seek(pos);
                }
                written = pos;
                sh.ready.store(false, Release);
                sh.eof_at.store(u64::MAX, Release);
                prod = Some(p);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if written >= total {
            // Nada mais a ler (música vazia, ou já no fim): o motor para sozinho.
            sh.eof_at.store(total, Release);
        }
        // Enche a fila.
        let Some(p) = prod.as_mut() else { continue };
        while written < total && p.slots() >= STRIDE * CHUNK {
            let n = CHUNK.min((total - written) as usize);
            for (k, buf) in tmp.iter_mut().enumerate() {
                match readers.get_mut(k).and_then(|r| r.as_mut()) {
                    Some(r) => {
                        r.read(&mut buf[..2 * n]);
                    }
                    None => buf[..2 * n].fill(0.0),
                }
            }
            for i in 0..n {
                for k in 0..PLAYER_TRACKS {
                    frame_buf[i * STRIDE + 2 * k] = tmp[k][2 * i];
                    frame_buf[i * STRIDE + 2 * k + 1] = tmp[k][2 * i + 1];
                }
            }
            if let Ok(mut chunk) = p.write_chunk_uninit(n * STRIDE) {
                let (a, b) = chunk.as_mut_slices();
                for (dst, src) in a.iter_mut().chain(b.iter_mut()).zip(&frame_buf[..n * STRIDE]) {
                    dst.write(*src);
                }
                // SAFETY: todos os elementos foram escritos acima.
                unsafe { chunk.commit_all() };
            }
            written += n as u64;
            sh.ready.store(true, Release);
            if written >= total {
                sh.eof_at.store(total, Release);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{PLAYER_CUE, PLAYER_SUM, PORTS};

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sona-player-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn palavras_editaveis_sao_limpas_e_valem_para_o_tom() {
        let v = serde_json::json!(["  Pad ", "pad", "", "CLICK"]);
        assert_eq!(clean_words(&v), Some(vec!["pad".to_string(), "click".to_string()]));
        assert_eq!(clean_words(&serde_json::json!("x")), None, "formato errado não apaga a lista");
        let t = TrackMeta { name: "Cordas".into(), ..Default::default() };
        assert!(t.transposes(&words(&DEFAULT_NO_PITCH_WORDS)));
        assert!(!t.transposes(&["corda".to_string()]), "palavra nova tira a faixa do tom");
    }

    #[test]
    fn nomes_e_click() {
        assert_eq!(track_name("03_Bateria-L.wav"), "03 Bateria L");
        let w = words(&DEFAULT_CUE_WORDS);
        assert!(looks_like_cue("Click", &w));
        assert!(looks_like_cue("Guia de voz", &w));
        assert!(!looks_like_cue("Baixo", &w));
        assert!(looks_like_cue("Pad ambiente", &["pad".to_string()]), "palavras editáveis");
        assert_eq!(safe_file_name("../x/Baixo.WAV").as_deref(), Some("Baixo.WAV"));
        assert!(safe_file_name("notas.txt").is_none());
        assert!(safe_file_name(".wav").is_none());
    }

    /// Fluxo completo sem motor real: cria a música, envia dois arquivos, toca
    /// e confere que a soma e o fone recebem áudio pelo lado de tempo real.
    #[test]
    fn toca_soma_e_fone() {
        let d = dir("fluxo");
        let p = Player::new(d.clone(), 48_000);
        let mut rt = p.attach(48_000);
        let id = p.create_song("Louvor 2").unwrap();
        assert_eq!(id, "louvor-2");
        for (f, freq) in [("Baixo.wav", 110.0), ("Click.wav", 1000.0)] {
            let path = p.upload_path(&id, f).unwrap();
            decode::tests::write_wav(&path, 44_100, 1, 0.5, freq);
            p.add_file(&id, f).unwrap();
        }
        let song = p.current_song().unwrap();
        assert_eq!(song.tracks.len(), 2);
        assert!(song.tracks[1].cue, "click vai para o fone");
        assert_eq!(p.channel_spec().len(), 2);
        // Espera o disco encher a fila.
        let t0 = Instant::now();
        let mut ins = vec![vec![0.0f32; 256]; PORTS];
        p.play();
        let (mut sum, mut cue) = (0.0f32, 0.0f32);
        while t0.elapsed() < Duration::from_secs(5) && p.sh.position.load(Relaxed) < 20_000 {
            rt.render(&mut ins, 256);
            sum = sum.max(ins[PLAYER_SUM][100].abs());
            cue = cue.max(ins[PLAYER_CUE][100].abs());
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(sum > 0.05 && cue > 0.05, "soma {sum}, fone {cue}");
        // Mute do baixo zera a soma.
        p.update_song(&id, &json!({"tracks": [{"file": "Baixo.wav", "mute": true}]})).unwrap();
        rt.render(&mut ins, 256);
        rt.render(&mut ins, 256);
        assert_eq!(ins[PLAYER_SUM][100], 0.0);
        // Biblioteca persiste.
        p.shutdown();
        let p2 = Player::new(d.clone(), 48_000);
        assert!(p2.lib.lock().unwrap().songs[0].tracks[0].mute);
        assert_eq!(p2.current.lock().unwrap().as_deref(), Some("louvor-2"));
        p2.shutdown();
        let _ = std::fs::remove_dir_all(d);
    }
}

#[cfg(test)]
mod dest_tests {
    use super::*;

    #[test]
    fn destino_automatico_e_escolhido() {
        let t = |cue: bool, out: &str| TrackMeta { cue, out: out.into(), ..Default::default() };
        assert_eq!(t(true, "").dest(Mode::Simple), DEST_CUE, "click vai para os fones");
        assert_eq!(t(false, "").dest(Mode::Simple), DEST_SUM);
        assert_eq!(t(false, "").dest(Mode::Split), DEST_OWN, "saída padrão: canal próprio");
        assert_eq!(t(true, "player").dest(Mode::Split), DEST_SUM, "escolha da faixa vence o automático");
        assert_eq!(t(false, "fones").dest(Mode::Simple), DEST_CUE);
        assert_eq!(t(false, "own").dest(Mode::Simple), DEST_OWN);
    }

    #[test]
    fn secoes_ordenadas_e_validas() {
        let dir = std::env::temp_dir().join(format!("sona-sec-{}", std::process::id()));
        let p = Player::new(dir.clone(), 48_000);
        let id = p.create_song("Teste").unwrap();
        p.update_song(&id, &json!({"sections": [{"name": "Refrão", "at": 60.0}, {"name": " ", "at": 1.0}, {"name": "Intro", "at": 0.0}, {"name": "Neg", "at": -3.0}]})).unwrap();
        let s = p.lib.lock().unwrap().songs[0].sections.clone();
        assert_eq!(s.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Intro", "Refrão"]);
        p.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn tom_prepara_em_segundo_plano_e_libera_o_play() {
        let dir = std::env::temp_dir().join(format!("sona-tom-{}", std::process::id()));
        let p = Player::new(dir.clone(), 48_000);
        let id = p.create_song("Tom").unwrap();
        for (nome, hz) in [("Teclas.wav", 440.0), ("Bateria.wav", 220.0), ("Click.wav", 1000.0)] {
            decode::tests::write_wav(&p.upload_path(&id, nome).unwrap(), 48_000, 2, 1.0, hz);
            p.add_file(&id, nome).unwrap();
        }
        p.load(&id).unwrap();
        p.update_song(&id, &json!({"key_shift": 2})).unwrap();
        assert!(p.prep.lock().unwrap().working, "começou a preparar");
        p.play();
        assert!(!p.sh.playing.load(Relaxed), "não toca enquanto prepara");
        let t0 = Instant::now();
        while p.prep.lock().unwrap().working {
            assert!(t0.elapsed() < Duration::from_secs(30), "preparo demorou demais");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(p.prep.lock().unwrap().error.is_none());
        let tom = dir.join(&id).join(".tom");
        let feitos: Vec<String> = std::fs::read_dir(&tom).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(feitos, ["Teclas.+2.48000.wav"], "só a faixa que acompanha o tom (bateria e click não)");
        p.play();
        assert!(p.sh.playing.load(Relaxed), "preparado: toca");
        // Voltar ao original não renderiza nada.
        p.update_song(&id, &json!({"key_shift": 0})).unwrap();
        assert!(!p.prep.lock().unwrap().working);
        p.shutdown();
        let _ = std::fs::remove_dir_all(dir);
    }
}
