//! Biblioteca do player: navegar nas pastas escolhidas, achar pastas multitrack
//! e importar uma pasta como música. Só anda dentro das pastas escolhidas
//! (`roots`): caminhos fora delas, com `..` ou por atalho (link) são recusados.

use super::{decode::TrackReader, safe_file_name, Player, AUDIO_EXT};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const MAX_ENTRIES: usize = 500;

fn is_audio(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| AUDIO_EXT.contains(&e.to_lowercase().as_str()))
}

fn hidden(name: &str) -> bool {
    name.starts_with('.') || name.starts_with('$')
}

/// Pastas escolhidas que existem, já resolvidas.
pub fn resolve_roots(roots: &[String]) -> Vec<PathBuf> {
    roots.iter().filter_map(|r| std::fs::canonicalize(r).ok()).filter(|p| p.is_dir()).collect()
}

/// `path` resolvido, se estiver dentro de alguma pasta escolhida.
fn inside(roots: &[PathBuf], path: &str) -> Result<PathBuf, String> {
    let p = std::fs::canonicalize(path).map_err(|_| "Pasta não encontrada.".to_string())?;
    roots.iter().any(|r| p.starts_with(r)).then_some(p).ok_or_else(|| "Essa pasta está fora das pastas da biblioteca.".to_string())
}

fn audio_files(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_audio(p) && !p.file_name().and_then(|n| n.to_str()).is_some_and(hidden))
        .collect();
    v.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    v
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned())
}

/// Lista a pasta `path` (vazio = as pastas escolhidas).
pub fn browse(roots: &[String], path: &str) -> Result<Value, String> {
    let roots = resolve_roots(roots);
    if path.trim().is_empty() {
        let entries: Vec<Value> = roots
            .iter()
            .map(|r| json!({ "kind": "dir", "name": name_of(r), "path": r, "audio": audio_files(r).len(), "multitrack": audio_files(r).len() >= 2 }))
            .collect();
        return Ok(json!({ "path": "", "parent": null, "entries": entries }));
    }
    let dir = inside(&roots, path)?;
    if !dir.is_dir() {
        return Err("Isso não é uma pasta.".into());
    }
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for e in std::fs::read_dir(&dir).map_err(|e| format!("Não consegui abrir a pasta: {e}"))?.flatten() {
        let p = e.path();
        let name = name_of(&p);
        if hidden(&name) {
            continue;
        }
        // Atalhos que saem das pastas escolhidas não aparecem.
        let Ok(real) = std::fs::canonicalize(&p) else { continue };
        if !roots.iter().any(|r| real.starts_with(r)) {
            continue;
        }
        if real.is_dir() {
            let n = audio_files(&real).len();
            dirs.push(json!({ "kind": "dir", "name": name, "path": real, "audio": n, "multitrack": n >= 2 }));
        } else if is_audio(&real) {
            files.push(json!({ "kind": "file", "name": name, "path": real, "bytes": real.metadata().map(|m| m.len()).unwrap_or(0) }));
        }
    }
    let key = |v: &Value| v["name"].as_str().unwrap_or("").to_lowercase();
    dirs.sort_by_key(key);
    files.sort_by_key(key);
    dirs.append(&mut files);
    dirs.truncate(MAX_ENTRIES);
    let parent = dir.parent().filter(|p| roots.iter().any(|r| p.starts_with(r))).map(|p| p.to_path_buf());
    Ok(json!({ "path": dir, "parent": parent, "entries": dirs }))
}

/// Decodifica o arquivo inteiro e confere o tamanho: pega arquivo truncado ou corrompido.
pub fn scan(path: &Path) -> Result<u64, String> {
    let info = super::decode::probe(path)?;
    let mut r = TrackReader::open(path, info.sample_rate)?;
    let mut buf = vec![0.0f32; 8192];
    let (mut total, mut reads) = (0u64, 0u32);
    loop {
        let n = r.read(&mut buf);
        total += n as u64;
        reads += 1;
        // Deixa CPU para o motor de áudio.
        if reads.is_multiple_of(4) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        if n < buf.len() / 2 {
            break;
        }
    }
    if info.frames > 0 && (total as f64) < info.frames as f64 * 0.995 {
        return Err(format!("o arquivo está incompleto ou corrompido (lidos {total} de {} quadros)", info.frames));
    }
    if total == 0 {
        return Err("o arquivo não tem áudio legível".into());
    }
    Ok(total)
}

#[derive(Debug, Default)]
pub struct Imported {
    pub id: String,
    pub tracks: usize,
    /// (arquivo, motivo)
    pub failed: Vec<(String, String)>,
    /// Partes lidas dos marcadores do arquivo.
    pub sections: usize,
}

/// Importa a pasta como música: copia as faixas para a biblioteca e confere cada uma.
pub fn import_folder(player: &Player, roots: &[String], path: &str) -> Result<Imported, String> {
    let roots = resolve_roots(roots);
    let dir = inside(&roots, path)?;
    if !dir.is_dir() {
        return Err("Isso não é uma pasta.".into());
    }
    let source = dir.to_string_lossy().into_owned();
    import_files(player, &name_of(&dir), &source, &audio_files(&dir))
}

/// Núcleo da importação: `files` (já no disco) viram as faixas de uma música
/// nova. `source` identifica a origem (pasta ou `gdrive:<id>`) e evita duplicata.
pub fn import_files(player: &Player, name: &str, source: &str, files: &[PathBuf]) -> Result<Imported, String> {
    if player.lib.lock().unwrap().songs.iter().any(|s| s.source == source) {
        return Err("Esta pasta já está na biblioteca.".into());
    }
    if files.len() < 2 {
        return Err("A pasta precisa de pelo menos 2 arquivos de áudio para ser uma música multitrack.".into());
    }
    if files.len() > crate::audio::PLAYER_TRACKS {
        return Err(format!("A pasta tem {} arquivos; o limite é {} faixas por música.", files.len(), crate::audio::PLAYER_TRACKS));
    }
    let id = player.create_song(name)?;
    let mut out = Imported { id: id.clone(), ..Default::default() };
    for f in files {
        let fname = name_of(f);
        let result = (|| -> Result<(), String> {
            let safe = safe_file_name(&fname).ok_or("nome de arquivo não aceito")?;
            let dst = player.upload_path(&id, &safe)?;
            std::fs::copy(f, &dst).map_err(|e| format!("não consegui copiar: {e}"))?;
            if let Err(e) = scan(&dst) {
                let _ = std::fs::remove_file(&dst);
                return Err(e);
            }
            player.add_file(&id, &safe).map(|_| ())
        })();
        match result {
            Ok(()) => out.tracks += 1,
            Err(e) => out.failed.push((fname, e)),
        }
    }
    if out.tracks == 0 {
        let _ = player.delete_song(&id);
        return Err(format!(
            "Nenhuma faixa pôde ser importada: {}",
            out.failed.first().map(|f| f.1.as_str()).unwrap_or("erro desconhecido")
        ));
    }
    // Partes gravadas dentro do arquivo (marcadores do WAV): a primeira faixa que tiver.
    let marks = files.iter().map(|f| super::markers::read_wav_markers(f)).find(|m| !m.is_empty()).unwrap_or_default();
    if !marks.is_empty() {
        let sections: Vec<serde_json::Value> = marks.iter().map(|(at, name)| serde_json::json!({ "name": name, "at": at })).collect();
        let _ = player.update_song(&id, &serde_json::json!({ "sections": sections }));
        out.sections = marks.len();
    }
    player.set_source(&id, source);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::decode::tests::write_wav;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sona-lib-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn navega_so_dentro_das_pastas_escolhidas() {
        let base = tmp("nav");
        let root = base.join("Cultos");
        std::fs::create_dir_all(root.join("Aleluia")).unwrap();
        std::fs::create_dir_all(base.join("Segredo")).unwrap();
        write_wav(&root.join("Aleluia/Click.wav"), 48_000, 2, 0.2, 1000.0);
        write_wav(&root.join("Aleluia/Baixo.wav"), 48_000, 2, 0.2, 100.0);
        let roots = vec![root.to_string_lossy().into_owned()];
        let top = browse(&roots, "").unwrap();
        assert_eq!(top["entries"][0]["name"], "Cultos");
        let r = browse(&roots, root.to_str().unwrap()).unwrap();
        assert_eq!(r["entries"][0]["name"], "Aleluia");
        assert_eq!(r["entries"][0]["multitrack"], true);
        assert_eq!(r["entries"][0]["audio"], 2);
        assert!(browse(&roots, base.join("Segredo").to_str().unwrap()).is_err(), "fora das pastas");
        let sneaky = format!("{}/../Segredo", root.display());
        assert!(browse(&roots, &sneaky).is_err(), "volta com .. recusada");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(base.join("Segredo"), root.join("atalho")).unwrap();
            let r = browse(&roots, root.to_str().unwrap()).unwrap();
            assert!(r["entries"].as_array().unwrap().iter().all(|e| e["name"] != "atalho"), "atalho para fora não aparece");
        }
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn varredura_pega_arquivo_cortado() {
        let d = tmp("scan");
        let ok = d.join("ok.wav");
        write_wav(&ok, 48_000, 2, 1.0, 440.0);
        assert!(scan(&ok).is_ok());
        let bytes = std::fs::read(&ok).unwrap();
        let cut = d.join("cortado.wav");
        std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
        assert!(scan(&cut).is_err(), "metade do arquivo falta");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn importa_a_pasta_e_recusa_duplicata_e_arquivo_ruim() {
        let base = tmp("imp");
        let root = base.join("Cultos");
        let song = root.join("Louvor");
        std::fs::create_dir_all(&song).unwrap();
        write_wav(&song.join("01 Click.wav"), 48_000, 2, 0.5, 1000.0);
        write_wav(&song.join("02 Baixo.wav"), 48_000, 2, 0.5, 100.0);
        write_wav(&song.join("03 Ruim.wav"), 48_000, 2, 1.0, 100.0);
        let ruim = std::fs::read(song.join("03 Ruim.wav")).unwrap();
        std::fs::write(song.join("03 Ruim.wav"), &ruim[..ruim.len() / 3]).unwrap();
        let player = Player::new(base.join("dados"), 48_000);
        let roots = vec![root.to_string_lossy().into_owned()];
        let r = import_folder(&player, &roots, song.to_str().unwrap()).unwrap();
        assert_eq!(r.tracks, 2);
        assert_eq!(r.failed.len(), 1);
        assert_eq!(r.failed[0].0, "03 Ruim.wav");
        let s = player.lib.lock().unwrap().songs[0].clone();
        assert_eq!(s.name, "Louvor");
        assert_eq!(s.tracks.len(), 2);
        assert!(s.tracks[0].cue, "click reconhecido pelo nome");
        assert!(import_folder(&player, &roots, song.to_str().unwrap()).is_err(), "mesma pasta duas vezes");
        assert!(import_folder(&player, &roots, base.to_str().unwrap()).is_err(), "fora das pastas");
        player.shutdown();
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn importa_as_partes_gravadas_no_arquivo() {
        let base = tmp("partes");
        let root = base.join("Cultos");
        let song = root.join("Graça");
        std::fs::create_dir_all(&song).unwrap();
        crate::player::markers::tests::wav_with_markers(&song.join("01 Click.wav"), &[(0, "Intro"), (24_000, "Refrão")]);
        write_wav(&song.join("02 Baixo.wav"), 48_000, 2, 1.0, 100.0);
        let player = Player::new(base.join("dados"), 48_000);
        let roots = vec![root.to_string_lossy().into_owned()];
        let r = import_folder(&player, &roots, song.to_str().unwrap()).unwrap();
        assert_eq!(r.sections, 2);
        let s = player.lib.lock().unwrap().songs[0].clone();
        assert_eq!(s.sections.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Intro", "Refrão"]);
        assert!((s.sections[1].at - 0.5).abs() < 1e-9);
        player.shutdown();
        let _ = std::fs::remove_dir_all(base);
    }
}
