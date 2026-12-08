//! Partes da música gravadas dentro do arquivo WAV: marcadores `cue ` com
//! rótulos `labl` (é como o Reaper, o Ableton e o Logic exportam). Só leitura.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Marcadores do arquivo, em segundos, ordenados. Sem rótulo, "Parte n".
/// Arquivo que não é WAV, sem marcadores ou ilegível: lista vazia.
pub fn read_wav_markers(path: &Path) -> Vec<(f64, String)> {
    read(path).unwrap_or_default()
}

fn read(path: &Path) -> Option<Vec<(f64, String)>> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut head = [0u8; 12];
    f.read_exact(&mut head).ok()?;
    if &head[0..4] != b"RIFF" || &head[8..12] != b"WAVE" {
        return None;
    }
    let mut rate = 0u32;
    let mut cues: Vec<(u32, u32)> = Vec::new();
    let mut labels: Vec<(u32, String)> = Vec::new();
    loop {
        let mut ch = [0u8; 8];
        if f.read_exact(&mut ch).is_err() {
            break;
        }
        let size = u32::from_le_bytes(ch[4..8].try_into().ok()?) as u64;
        let id = [ch[0], ch[1], ch[2], ch[3]];
        let pad = size % 2;
        match &id {
            b"fmt " if size >= 16 => {
                let mut b = vec![0u8; size as usize];
                f.read_exact(&mut b).ok()?;
                rate = u32::from_le_bytes(b[4..8].try_into().ok()?);
                f.seek(SeekFrom::Current(pad as i64)).ok()?;
            }
            b"cue " if size <= 1 << 20 => {
                let mut b = vec![0u8; size as usize];
                f.read_exact(&mut b).ok()?;
                let n = u32::from_le_bytes(b.get(0..4)?.try_into().ok()?) as usize;
                for i in 0..n.min(512) {
                    let e = b.get(4 + i * 24..4 + (i + 1) * 24)?;
                    let cue_id = u32::from_le_bytes(e[0..4].try_into().ok()?);
                    let sample = u32::from_le_bytes(e[20..24].try_into().ok()?);
                    cues.push((cue_id, sample));
                }
                f.seek(SeekFrom::Current(pad as i64)).ok()?;
            }
            b"LIST" if size <= 1 << 20 => {
                let mut b = vec![0u8; size as usize];
                f.read_exact(&mut b).ok()?;
                if b.get(0..4) == Some(b"adtl") {
                    let mut at = 4;
                    while at + 8 <= b.len() {
                        let sid = &b[at..at + 4];
                        let ssz = u32::from_le_bytes(b[at + 4..at + 8].try_into().ok()?) as usize;
                        let body = b.get(at + 8..at + 8 + ssz)?;
                        if sid == b"labl" && body.len() >= 4 {
                            let cue_id = u32::from_le_bytes(body[0..4].try_into().ok()?);
                            let text = String::from_utf8_lossy(&body[4..]).trim_end_matches('\0').trim().to_string();
                            labels.push((cue_id, text));
                        }
                        at += 8 + ssz + (ssz % 2);
                    }
                }
                f.seek(SeekFrom::Current(pad as i64)).ok()?;
            }
            _ => {
                f.seek(SeekFrom::Current((size + pad) as i64)).ok()?;
            }
        }
    }
    if rate == 0 || cues.is_empty() {
        return None;
    }
    let mut out: Vec<(f64, String)> = cues
        .iter()
        .enumerate()
        .map(|(i, (id, sample))| {
            let name = labels
                .iter()
                .find(|(l, _)| l == id)
                .map(|(_, t)| t.clone())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| format!("Parte {}", i + 1));
            (*sample as f64 / rate as f64, name)
        })
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    Some(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// WAV mono de 1 s a 48 kHz com marcadores `(amostra, rótulo)`.
    pub fn wav_with_markers(path: &Path, marks: &[(u32, &str)]) {
        let rate = 48_000u32;
        let mut data = Vec::new();
        for _ in 0..rate {
            data.extend_from_slice(&0i16.to_le_bytes());
        }
        let mut cue = (marks.len() as u32).to_le_bytes().to_vec();
        for (i, (s, _)) in marks.iter().enumerate() {
            cue.extend_from_slice(&(i as u32 + 1).to_le_bytes());
            cue.extend_from_slice(&0u32.to_le_bytes());
            cue.extend_from_slice(b"data");
            cue.extend_from_slice(&0u32.to_le_bytes());
            cue.extend_from_slice(&0u32.to_le_bytes());
            cue.extend_from_slice(&s.to_le_bytes());
        }
        let mut list = b"adtl".to_vec();
        for (i, (_, name)) in marks.iter().enumerate() {
            let mut body = (i as u32 + 1).to_le_bytes().to_vec();
            body.extend_from_slice(name.as_bytes());
            body.push(0);
            list.extend_from_slice(b"labl");
            list.extend_from_slice(&(body.len() as u32).to_le_bytes());
            list.extend_from_slice(&body);
            if body.len() % 2 == 1 {
                list.push(0);
            }
        }
        let mut fmt = Vec::new();
        fmt.extend_from_slice(&1u16.to_le_bytes());
        fmt.extend_from_slice(&1u16.to_le_bytes());
        fmt.extend_from_slice(&rate.to_le_bytes());
        fmt.extend_from_slice(&(rate * 2).to_le_bytes());
        fmt.extend_from_slice(&2u16.to_le_bytes());
        fmt.extend_from_slice(&16u16.to_le_bytes());
        let chunk = |id: &[u8; 4], body: &[u8]| {
            let mut c = id.to_vec();
            c.extend_from_slice(&(body.len() as u32).to_le_bytes());
            c.extend_from_slice(body);
            if body.len() % 2 == 1 {
                c.push(0);
            }
            c
        };
        let mut body = b"WAVE".to_vec();
        body.extend(chunk(b"fmt ", &fmt));
        body.extend(chunk(b"data", &data));
        if !marks.is_empty() {
            body.extend(chunk(b"cue ", &cue));
            body.extend(chunk(b"LIST", &list));
        }
        let mut file = b"RIFF".to_vec();
        file.extend_from_slice(&(body.len() as u32).to_le_bytes());
        file.extend(body);
        std::fs::write(path, file).unwrap();
    }

    #[test]
    fn le_marcadores_com_rotulo_em_ordem() {
        let p = std::env::temp_dir().join(format!("sona-mk-{}.wav", std::process::id()));
        wav_with_markers(&p, &[(24_000, "Refrão"), (0, "Intro"), (36_000, "")]);
        let m = read_wav_markers(&p);
        assert_eq!(m, vec![(0.0, "Intro".to_string()), (0.5, "Refrão".to_string()), (0.75, "Parte 3".to_string())]);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn sem_marcadores_ou_sem_wav_e_lista_vazia() {
        let p = std::env::temp_dir().join(format!("sona-mk0-{}.wav", std::process::id()));
        wav_with_markers(&p, &[]);
        assert!(read_wav_markers(&p).is_empty());
        std::fs::write(&p, b"nao sou wav").unwrap();
        assert!(read_wav_markers(&p).is_empty());
        assert!(read_wav_markers(Path::new("/nao/existe.wav")).is_empty());
        let _ = std::fs::remove_file(&p);
    }
}
