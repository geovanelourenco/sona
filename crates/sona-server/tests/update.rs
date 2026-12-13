//! Atualização automática pelo servidor: aviso, instalar só no computador local
//! e nada instalado sem atualização pronta.
use sha2::{Digest, Sha256};
use sona_server::auth::Scope;
use sona_server::{start, Options, UpdateHook};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;

/// Publicação falsa: descrição e instalador.
fn feed(exe: &'static [u8]) -> String {
    let json = serde_json::json!({"version": "9.9.9", "build": "novo", "sha256": hex::encode(Sha256::digest(exe))}).to_string();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut s in l.incoming().flatten() {
            let mut line = String::new();
            BufReader::new(s.try_clone().unwrap()).read_line(&mut line).unwrap();
            let body: Vec<u8> = if line.contains(".json") { json.clone().into_bytes() } else { exe.to_vec() };
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(&body);
        }
    });
    format!("http://127.0.0.1:{port}")
}

fn get(url: &str, token: &str) -> serde_json::Value {
    let mut r = ureq::get(url).header("Authorization", &format!("Bearer {token}")).call().unwrap();
    serde_json::from_str(&r.body_mut().read_to_string().unwrap()).unwrap()
}

fn post(url: &str, token: &str) -> Result<u16, u16> {
    match ureq::post(url).header("Authorization", &format!("Bearer {token}")).send_empty() {
        Ok(r) => Ok(r.status().as_u16()),
        Err(ureq::Error::StatusCode(c)) => Err(c),
        Err(e) => panic!("{e}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn aviso_de_atualizacao_e_instalacao_so_com_atualizacao_pronta() {
    let base = feed(b"instalador-novo");
    let dir = std::env::temp_dir().join(format!("sona-update-api-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let updater = sona_update::Updater::new(sona_update::Config {
        base_url: base,
        asset: "Sona-Setup".into(),
        dir: dir.join("updates"),
        current_build: "antigo".into(),
    });
    let installed = Arc::new(AtomicBool::new(false));
    let flag = installed.clone();
    let hook = UpdateHook { updater: updater.clone(), install: Some(Arc::new(move || flag.store(true, SeqCst))) };
    let opts =
        Options { data: dir.clone(), bind: Some("127.0.0.1:0".into()), port: 0, web: None, update: Some(hook), ..Default::default() };
    let running = start(opts).await.expect("servidor");
    let url = running.local_url.clone();
    let token = running.app.auth.lock().unwrap().issue("teste", Scope::Local);
    tokio::spawn(running.serve(std::future::pending()));

    let (u, t) = (url.clone(), token.clone());
    tokio::task::spawn_blocking(move || {
        // Sem token: recusado.
        assert!(matches!(ureq::get(&format!("{u}/api/update")).call(), Err(ureq::Error::StatusCode(401))));
        // Nada pronto ainda: instalar é recusado (409) e nada roda.
        let s = get(&format!("{u}/api/update"), &t);
        assert_eq!(s["enabled"], true);
        assert!(s["ready"].is_null());
        assert_eq!(s["can_install"], true);
        assert_eq!(post(&format!("{u}/api/update/install"), &t), Err(409));
        // Conferir agora baixa e valida.
        assert_eq!(post(&format!("{u}/api/update/check"), &t), Ok(200));
        let s = get(&format!("{u}/api/update"), &t);
        assert_eq!(s["ready"]["version"], "9.9.9");
        assert_eq!(s["ready"]["build"], "novo");
    })
    .await
    .unwrap();
    assert!(!installed.load(SeqCst), "só instala quando o operador pede");

    let (u, t) = (url, token);
    tokio::task::spawn_blocking(move || assert_eq!(post(&format!("{u}/api/update/install"), &t), Ok(200))).await.unwrap();
    for _ in 0..30 {
        if installed.load(SeqCst) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(installed.load(SeqCst), "o instalador foi acionado");
    let _ = std::fs::remove_dir_all(&dir);
}
