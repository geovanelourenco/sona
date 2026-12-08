//! Testes com um "Google" de mentira em 127.0.0.1: nada aqui fala com a internet.

use super::*;
use crate::player::decode::tests::write_wav;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

type Handler = dyn Fn(&str, &str, &str) -> (u16, String, Vec<u8>) + Send + Sync;

struct Fake {
    base: String,
    log: Arc<Mutex<Vec<String>>>,
}

fn fake(handler: Box<Handler>) -> Fake {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let log = Arc::new(Mutex::new(Vec::new()));
    let log2 = log.clone();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            if r.read_line(&mut line).unwrap_or(0) == 0 {
                continue;
            }
            let mut parts = line.split_whitespace();
            let (method, target) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string());
            let mut len = 0usize;
            loop {
                let mut h = String::new();
                r.read_line(&mut h).unwrap();
                if h.trim().is_empty() {
                    break;
                }
                if let Some(v) = h.to_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; len];
            std::io::Read::read_exact(&mut r, &mut body).unwrap();
            let body = String::from_utf8_lossy(&body).into_owned();
            log2.lock().unwrap().push(format!("{method} {target}"));
            let (status, ctype, data) = handler(&method, &target, &body);
            let mut s = s;
            let _ =
                write!(s, "HTTP/1.1 {status} X\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", data.len());
            let _ = s.write_all(&data);
        }
    });
    Fake { base, log }
}

fn json_resp(v: Value) -> (u16, String, Vec<u8>) {
    (200, "application/json".into(), v.to_string().into_bytes())
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sona-cloud-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn endpoints(f: &Fake) -> Endpoints {
    Endpoints { auth: format!("{}/auth", f.base), token: format!("{}/token", f.base), api: format!("{}/drive", f.base) }
}

fn unpct(v: &str) -> String {
    let b = v.replace('+', " ").into_bytes();
    let mut o = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            o.push(u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap(), 16).unwrap());
            i += 3;
        } else {
            o.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(o).unwrap()
}

fn query_of<'a>(url: &'a str, key: &str) -> Option<&'a str> {
    url.split('?').nth(1)?.split('&').find_map(|kv| kv.strip_prefix(&format!("{key}=")))
}

#[test]
fn base64url_e_pkce_batem_com_o_exemplo_da_rfc_7636() {
    assert_eq!(b64url(&Sha256::digest(b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk")), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    assert_eq!(b64url(b"ab"), "YWI");
    assert_eq!(pct("a b&c/é"), "a%20b%26c%2F%C3%A9");
}

#[test]
fn login_usa_pkce_state_de_uso_unico_e_nao_vaza_segredos() {
    let f = fake(Box::new(|_, path, body| {
        assert!(path.starts_with("/token"));
        assert!(body.contains("grant_type=authorization_code") && body.contains("code_verifier="), "{body}");
        json_resp(json!({ "access_token": "A1", "refresh_token": "R1", "expires_in": 3600 }))
    }));
    let dir = tmp("login");
    let g = Gdrive::with_endpoints(dir.clone(), endpoints(&f));
    assert!(g.begin("http://127.0.0.1:1/cb").is_err(), "sem credenciais");
    g.set_credentials("meu-id", "meu-segredo").unwrap();
    assert_eq!(g.status()["configured"], true);
    assert_eq!(g.status()["connected"], false);

    let url = g.begin("http://127.0.0.1:7340/api/cloud/gdrive/callback").unwrap();
    assert!(url.starts_with(&format!("{}/auth?", f.base)));
    assert_eq!(query_of(&url, "code_challenge_method"), Some("S256"));
    assert_eq!(query_of(&url, "client_id"), Some("meu-id"));
    assert_eq!(query_of(&url, "access_type"), Some("offline"));
    assert!(query_of(&url, "scope").unwrap().contains("drive.readonly"));
    let state = query_of(&url, "state").unwrap().to_string();
    // O desafio é o SHA-256 do verificador guardado.
    let verifier = g.inner.lock().unwrap().pending[&state].verifier.clone();
    assert_eq!(query_of(&url, "code_challenge").unwrap(), b64url(&Sha256::digest(verifier.as_bytes())));

    assert!(g.finish("state-falso", "cod").is_err(), "state desconhecido");
    g.finish(&state, "cod").unwrap();
    assert!(g.finish(&state, "cod").is_err(), "state só vale uma vez");
    assert_eq!(g.status()["connected"], true);
    assert!(!g.status().to_string().contains("meu-segredo"));
    // Persistiu: outra instância já nasce conectada.
    assert_eq!(Gdrive::with_endpoints(dir.clone(), endpoints(&f)).status()["connected"], true);
    g.disconnect().unwrap();
    assert_eq!(g.status()["connected"], false);
    assert_eq!(g.status()["configured"], true);
    g.set_credentials("outro-id", "x").unwrap();
    assert!(g.access_token(false).is_err());
}

#[test]
fn sem_refresh_token_o_login_falha_com_mensagem_clara() {
    let f = fake(Box::new(|_, _, _| json_resp(json!({ "access_token": "A", "expires_in": 3600 }))));
    let g = Gdrive::with_endpoints(tmp("norefresh"), endpoints(&f));
    g.set_credentials("i", "s").unwrap();
    let url = g.begin("http://127.0.0.1:1/cb").unwrap();
    let err = g.finish(query_of(&url, "state").unwrap(), "c").unwrap_err();
    assert!(err.contains("permissões") || err.contains("uso contínuo"), "{err}");
    assert_eq!(g.status()["connected"], false);
}

#[test]
fn erro_do_google_vira_mensagem_em_portugues() {
    let f = fake(Box::new(|_, _, _| (400, "application/json".into(), br#"{"error":"invalid_client"}"#.to_vec())));
    let g = Gdrive::with_endpoints(tmp("badclient"), endpoints(&f));
    g.set_credentials("i", "s").unwrap();
    let url = g.begin("http://127.0.0.1:1/cb").unwrap();
    let err = g.finish(query_of(&url, "state").unwrap(), "c").unwrap_err();
    assert!(err.contains("ID de cliente"), "{err}");
}

fn drive_handler(token_calls: Arc<Mutex<u32>>) -> Box<Handler> {
    // Pasta "musica1" com 2 WAVs e uma subpasta "vazia"; raiz com "musica1".
    let wav = {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("sona-cloud-src-{}-{n}.wav", std::process::id()));
        write_wav(&p, 48_000, 2, 0.2, 440.0);
        std::fs::read(&p).unwrap()
    };
    Box::new(move |_m, target, _body| {
        if target.starts_with("/token") {
            let mut n = token_calls.lock().unwrap();
            *n += 1;
            return json_resp(json!({ "access_token": format!("T{n}"), "refresh_token": "R", "expires_in": 3600 }));
        }
        // Só aceita o token mais novo: o primeiro (T1) "venceu".
        let fresh = *token_calls.lock().unwrap() >= 2;
        if !fresh && target.starts_with("/drive/files") {
            return (401, "application/json".into(), br#"{"error":{"message":"expirou"}}"#.to_vec());
        }
        let q = |k: &str| query_of(target, k).map(unpct).unwrap_or_default();
        if target.starts_with("/drive/files/ARQ") {
            return (200, "audio/wav".into(), wav.clone());
        }
        if target.starts_with("/drive/files/musica1") {
            return json_resp(json!({ "name": "Aleluia" }));
        }
        if target.starts_with("/drive/files?") {
            let parent = q("q");
            let files = if parent.contains("'root' in parents") {
                json!([{ "id": "musica1", "name": "Aleluia", "mimeType": FOLDER_MIME }, { "id": "doc1", "name": "letra.docx", "mimeType": "x" }])
            } else if parent.contains("'musica1' in parents") {
                json!([
                    { "id": "ARQ1", "name": "Click.wav", "mimeType": "audio/wav", "size": wav.len().to_string() },
                    { "id": "ARQ2", "name": "Baixo.wav", "mimeType": "audio/wav", "size": wav.len().to_string() },
                    { "id": "ARQ3", "name": "notas.txt", "mimeType": "text/plain" },
                    { "id": "sub1", "name": "Extras", "mimeType": FOLDER_MIME }
                ])
            } else {
                json!([])
            };
            return json_resp(json!({ "files": files }));
        }
        (404, "application/json".into(), br#"{"error":{"message":"nope"}}"#.to_vec())
    })
}

fn connected(f: &Fake, tag: &str) -> Arc<Gdrive> {
    let g = Gdrive::with_endpoints(tmp(tag), endpoints(f));
    g.set_credentials("i", "s").unwrap();
    let url = g.begin("http://127.0.0.1:1/cb").unwrap();
    g.finish(query_of(&url, "state").unwrap(), "c").unwrap();
    g
}

#[test]
fn navega_renova_o_token_no_401_e_marca_pastas_multitrack() {
    let calls = Arc::new(Mutex::new(0));
    let f = fake(drive_handler(calls.clone()));
    let g = connected(&f, "browse");
    // finish já pediu T1; o Drive de mentira recusa T1 e exige a renovação.
    let root = g.browse("root").unwrap();
    assert_eq!(*calls.lock().unwrap(), 2, "uma troca de código + uma renovação");
    assert_eq!(root["name"], "Meu Drive");
    let log = f.log.lock().unwrap().clone();
    assert_eq!(log.iter().filter(|l| l.starts_with("POST /token")).count(), 2);
    assert!(log.iter().any(|l| l.contains("/drive/files?")), "{log:?}");
    let e = &root["entries"].as_array().unwrap();
    assert_eq!(e.len(), 1, "o .docx não aparece");
    assert_eq!(e[0]["name"], "Aleluia");
    assert_eq!(e[0]["multitrack"], true);
    assert_eq!(e[0]["audio"], 2);
    let inside = g.browse("musica1").unwrap();
    assert_eq!(inside["multitrack"], true);
    assert_eq!(inside["entries"].as_array().unwrap().len(), 3, "subpasta + 2 áudios; txt fora");
    assert!(g.browse("a'b").is_err(), "id com aspas é recusado antes de ir ao Google");
}

#[test]
fn baixa_e_importa_a_pasta_em_segundo_plano_sem_duplicar() {
    let f = fake(drive_handler(Arc::new(Mutex::new(0))));
    let g = connected(&f, "import");
    let dir = tmp("import-player");
    let player = Player::new(dir.join("multitrack"), 48_000);
    let (tx, rx) = std::sync::mpsc::channel();
    let id = g.start_import(player.clone(), "musica1", "Aleluia", move || tx.send(()).unwrap()).unwrap();
    rx.recv_timeout(Duration::from_secs(30)).expect("terminou");
    let job = g.jobs.lock().unwrap().iter().find(|j| j.id == id).cloned().unwrap();
    assert_eq!(job.state, "pronto", "{:?}", job.error);
    assert_eq!((job.done, job.total), (2, 2));
    assert!(job.failed.is_empty());
    {
        let lib = player.lib.lock().unwrap();
        assert_eq!(lib.songs.len(), 1);
        assert_eq!(lib.songs[0].source, "gdrive:musica1");
        assert_eq!(lib.songs[0].tracks.len(), 2);
    }
    assert!(!g.tmp.join(format!("job-{id}")).exists(), "temporários apagados");
    assert!(g.start_import(player, "musica1", "Aleluia", || {}).unwrap_err().contains("já está"));
}

#[test]
fn importacao_com_pasta_pequena_demais_termina_em_erro_legivel() {
    let f = fake(drive_handler(Arc::new(Mutex::new(0))));
    let g = connected(&f, "pequena");
    let player = Player::new(tmp("pequena-player").join("multitrack"), 48_000);
    let (tx, rx) = std::sync::mpsc::channel();
    let id = g.start_import(player, "sub1", "Extras", move || tx.send(()).unwrap()).unwrap();
    rx.recv_timeout(Duration::from_secs(30)).unwrap();
    let job = g.jobs.lock().unwrap().iter().find(|j| j.id == id).cloned().unwrap();
    assert_eq!(job.state, "erro");
    assert!(job.error.unwrap().contains("pelo menos 2"));
}
