//! Troca de tom por renderização antes de tocar. Cada faixa que acompanha o
//! tom é processada uma vez com o Signalsmith Stretch (MIT) e guardada em
//! `<pasta da música>/.tom/`; o motor de tempo real só lê o arquivo pronto.
//! Nada disso roda na thread de áudio.

use super::decode::TrackReader;
use signalsmith_stretch::Stretch;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Limite do tom, em semitons, para cima e para baixo.
pub const MAX_SHIFT: i32 = 6;
const CHUNK: usize = 4096;

/// Arquivo de cache da faixa no tom pedido.
pub fn cache_path(song_dir: &Path, file: &str, semitones: i32, rate: u32) -> PathBuf {
    let stem = Path::new(file).file_stem().and_then(|s| s.to_str()).unwrap_or("faixa");
    song_dir.join(".tom").join(format!("{stem}.{semitones:+}.{rate}.wav"))
}

/// Grava WAV float32 estéreo (cabeçalho de 44 bytes).
fn write_wav(path: &Path, rate: u32, data: &[f32]) -> Result<(), String> {
    let bytes = (data.len() * 4) as u32;
    let mut h = Vec::with_capacity(44);
    h.extend_from_slice(b"RIFF");
    h.extend_from_slice(&(36 + bytes).to_le_bytes());
    h.extend_from_slice(b"WAVEfmt ");
    h.extend_from_slice(&16u32.to_le_bytes());
    h.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    h.extend_from_slice(&2u16.to_le_bytes());
    h.extend_from_slice(&rate.to_le_bytes());
    h.extend_from_slice(&(rate * 8).to_le_bytes());
    h.extend_from_slice(&8u16.to_le_bytes());
    h.extend_from_slice(&32u16.to_le_bytes());
    h.extend_from_slice(b"data");
    h.extend_from_slice(&bytes.to_le_bytes());
    let tmp = path.with_extension("tmp");
    let io = |e: std::io::Error| format!("Não consegui gravar o tom: {e}");
    let mut f = std::fs::File::create(&tmp).map_err(io)?;
    f.write_all(&h).map_err(io)?;
    for s in data {
        f.write_all(&s.to_le_bytes()).map_err(io)?;
    }
    f.sync_all().map_err(io)?;
    std::fs::rename(&tmp, path).map_err(io)
}

/// Renderiza `src` transposta em `semitones` para `dst` (mesma duração, mesma taxa).
/// `progress` recebe de 0 a 1. Quem chama decide a thread.
pub fn render(src: &Path, dst: &Path, semitones: i32, rate: u32, progress: &dyn Fn(f32)) -> Result<(), String> {
    if semitones == 0 || semitones.abs() > MAX_SHIFT {
        return Err(format!("Tom fora do limite (±{MAX_SHIFT})."));
    }
    let mut reader = TrackReader::open(src, rate)?;
    let total = reader.out_frames() as usize;
    let mut st = Stretch::preset_default(2, rate);
    st.set_transpose_factor_semitones(semitones as f32, None);
    // A saída chega atrasada: alimenta silêncio no fim e descarta o começo.
    let lat = st.output_latency();
    let mut out: Vec<f32> = Vec::with_capacity((total + lat) * 2);
    let (mut inbuf, mut outbuf) = (vec![0.0f32; CHUNK * 2], vec![0.0f32; CHUNK * 2]);
    let mut fed = 0usize;
    while fed < total + lat {
        let n = CHUNK.min(total + lat - fed);
        let got = if fed < total { reader.read(&mut inbuf[..n * 2]) } else { 0 };
        inbuf[got * 2..n * 2].fill(0.0);
        st.process(&inbuf[..n * 2], &mut outbuf[..n * 2]);
        out.extend_from_slice(&outbuf[..n * 2]);
        fed += n;
        progress((fed as f32 / (total + lat).max(1) as f32).min(1.0));
        // Deixa CPU para o motor de áudio: o preparo não tem pressa.
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let data = &out[(lat * 2).min(out.len())..];
    let data = &data[..(total * 2).min(data.len())];
    if let Some(dir) = dst.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Não consegui criar a pasta do tom: {e}"))?;
    }
    write_wav(dst, rate, data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::decode::tests::write_wav as write_sine;

    fn crossings(v: &[f32]) -> usize {
        v.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count()
    }

    #[test]
    fn sobe_uma_oitava_e_mantem_a_duracao() {
        let dir = std::env::temp_dir().join(format!("sona-pitch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("seno.wav");
        write_sine(&src, 48_000, 2, 2.0, 440.0);
        let dst = cache_path(&dir, "seno.wav", 6, 48_000);
        render(&src, &dst, 6, 48_000, &|_| {}).unwrap();
        let mut r = TrackReader::open(&dst, 48_000).unwrap();
        assert_eq!(r.out_frames(), 96_000, "mesma duração");
        let mut buf = vec![0.0f32; 96_000 * 2];
        let n = r.read(&mut buf);
        assert_eq!(n, 96_000);
        // Miolo do arquivo (tira o começo e o fim): +6 semitons = 440 × 2^(6/12) ≈ 622 Hz.
        let mid: Vec<f32> = buf[2 * 24_000..2 * 72_000].iter().step_by(2).copied().collect();
        let hz = crossings(&mid) as f32 / 1.0;
        assert!((hz - 622.0).abs() < 15.0, "esperava ~622 Hz, deu {hz}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn recusa_tom_fora_do_limite() {
        let p = Path::new("x.wav");
        assert!(render(p, p, 0, 48_000, &|_| {}).is_err());
        assert!(render(p, p, 7, 48_000, &|_| {}).is_err());
    }
}
