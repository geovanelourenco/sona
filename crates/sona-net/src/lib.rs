//! Protocolo de áudio em rede do Sona (ver docs/adr/0003-transporte-de-rede.md).
//!
//! Pacote UDP, little-endian:
//!
//! ```text
//! 0   4  magic "SONA"
//! 4   1  versão (1)
//! 5   1  tipo (1 = áudio, 2 = sinal de vida)
//! 6   1  canais
//! 7   1  sinalizadores (bit 0: carga repete o pacote anterior, ver abaixo)
//! 8   4  sessão
//! 12  4  sequência
//! 16  8  instante (índice da amostra no relógio de quem envia)
//! 24  2  quadros
//! 26  2  reservado
//! 28  8  assinatura: HMAC-SHA256(chave da sessão, bytes 0..28 + carga) truncado
//! 36  …  carga: quadros × canais amostras PCM 24 bits com sinal, intercaladas
//!         (com redundância, logo depois vêm as do pacote anterior, mesmo
//!         tamanho: se o anterior se perdeu, este o devolve; custa 2× de banda)
//! ```
//!
//! A chave de 16 bytes é entregue pelo canal de controle autenticado
//! (WebSocket com token de sessão). Pacote sem assinatura válida é descartado.

pub mod discovery;

use sha2::{Digest, Sha256};

pub const MAGIC: &[u8; 4] = b"SONA";
pub const VERSION: u8 = 1;
pub const HEADER: usize = 36;
pub const KIND_AUDIO: u8 = 1;
pub const KIND_ALIVE: u8 = 2;
/// Quadros por pacote: 120 a 48 kHz = 2,5 ms.
pub const FRAMES: usize = 120;
pub const MAX_CHANNELS: usize = 8;
pub const MAX_PACKET: usize = HEADER + FRAMES * MAX_CHANNELS * 3 * 2;
/// Sinalizador do byte 7: a carga traz também o pacote anterior.
pub const FLAG_REDUNDANT: u8 = 1;

/// Fila de jitter por perfil de rede (0 cabo, 1 Wi-Fi bom, 2 Wi-Fi instável):
/// (alvo inicial, teto) em ms. Cresce sozinha até o teto se a fila esvaziar.
pub const NET_PROFILES: [(f64, f64); 3] = [(12.0, 80.0), (30.0, 120.0), (60.0, 200.0)];

pub fn net_queue(profile: u8) -> (f64, f64) {
    NET_PROFILES[(profile as usize).min(NET_PROFILES.len() - 1)]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub kind: u8,
    pub channels: u8,
    pub session: u32,
    pub seq: u32,
    pub timestamp: u64,
    pub frames: u16,
    /// A carga traz o pacote anterior depois do atual.
    pub redundant: bool,
}

pub type Key = [u8; 16];

/// HMAC-SHA256 (RFC 2104).
pub fn hmac(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(k.map(|b| b ^ 0x36));
    for p in parts {
        inner.update(p);
    }
    let ih = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(k.map(|b| b ^ 0x5c));
    outer.update(ih);
    outer.finalize().into()
}

fn eq_ct(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[inline]
fn to_i24(v: f32) -> [u8; 3] {
    let i = (v.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32;
    let b = i.to_le_bytes();
    [b[0], b[1], b[2]]
}

#[inline]
fn from_i24(b: &[u8]) -> f32 {
    let i = i32::from_le_bytes([b[0], b[1], b[2], if b[2] & 0x80 != 0 { 0xff } else { 0 }]);
    i as f32 / 8_388_607.0
}

/// Monta um pacote em `out` (sem alocar). `samples`: intercaladas, `frames × channels`.
/// Devolve o tamanho.
pub fn encode(out: &mut [u8], key: &Key, h: &Header, samples: &[f32]) -> usize {
    encode_with_prev(out, key, h, samples, None)
}

/// Como [`encode`], mas com `prev` (as amostras do pacote anterior) repetidas no
/// fim da carga. `h.redundant` é ajustado sozinho.
pub fn encode_with_prev(out: &mut [u8], key: &Key, h: &Header, samples: &[f32], prev: Option<&[f32]>) -> usize {
    let n = h.frames as usize * h.channels as usize;
    let copies = if prev.is_some() { 2 } else { 1 };
    let len = HEADER + n * 3 * copies;
    assert!(out.len() >= len && samples.len() >= n && prev.is_none_or(|p| p.len() >= n), "buffer de pacote pequeno");
    out[0..4].copy_from_slice(MAGIC);
    out[4] = VERSION;
    out[5] = h.kind;
    out[6] = h.channels;
    out[7] = if prev.is_some() { FLAG_REDUNDANT } else { 0 };
    out[8..12].copy_from_slice(&h.session.to_le_bytes());
    out[12..16].copy_from_slice(&h.seq.to_le_bytes());
    out[16..24].copy_from_slice(&h.timestamp.to_le_bytes());
    out[24..26].copy_from_slice(&h.frames.to_le_bytes());
    out[26..28].copy_from_slice(&[0, 0]);
    for (i, s) in samples[..n].iter().enumerate() {
        out[HEADER + 3 * i..HEADER + 3 * i + 3].copy_from_slice(&to_i24(*s));
    }
    if let Some(prev) = prev {
        for (i, s) in prev[..n].iter().enumerate() {
            let at = HEADER + 3 * n + 3 * i;
            out[at..at + 3].copy_from_slice(&to_i24(*s));
        }
    }
    let tag = hmac(key, &[&out[..28], &out[HEADER..len]]);
    out[28..36].copy_from_slice(&tag[..8]);
    len
}

/// Lê só o cabeçalho, sem conferir a assinatura (para achar a sessão).
pub fn peek(pkt: &[u8]) -> Option<Header> {
    if pkt.len() < HEADER || &pkt[0..4] != MAGIC || pkt[4] != VERSION {
        return None;
    }
    let h = Header {
        kind: pkt[5],
        channels: pkt[6],
        session: u32::from_le_bytes(pkt[8..12].try_into().ok()?),
        seq: u32::from_le_bytes(pkt[12..16].try_into().ok()?),
        timestamp: u64::from_le_bytes(pkt[16..24].try_into().ok()?),
        frames: u16::from_le_bytes(pkt[24..26].try_into().ok()?),
        redundant: pkt[7] & FLAG_REDUNDANT != 0,
    };
    let n = h.frames as usize * h.channels as usize;
    let copies = if h.redundant { 2 } else { 1 };
    (h.channels as usize <= MAX_CHANNELS && h.frames as usize <= FRAMES * 4 && pkt.len() == HEADER + n * 3 * copies).then_some(h)
}

/// Confere a assinatura e decodifica as amostras em `out` (intercaladas). Com
/// redundância, as do pacote anterior vêm logo depois, em `out[n..2n]`.
/// Devolve o cabeçalho, ou `None` se o pacote for inválido ou forjado.
pub fn decode(pkt: &[u8], key: &Key, out: &mut [f32]) -> Option<Header> {
    let h = peek(pkt)?;
    let tag = hmac(key, &[&pkt[..28], &pkt[HEADER..]]);
    if !eq_ct(&tag[..8], &pkt[28..36]) {
        return None;
    }
    let n = h.frames as usize * h.channels as usize;
    let copies = if h.redundant { 2 } else { 1 };
    if out.len() < n * copies {
        return None;
    }
    for (i, o) in out[..n * copies].iter_mut().enumerate() {
        *o = from_i24(&pkt[HEADER + 3 * i..HEADER + 3 * i + 3]);
    }
    Some(h)
}

/// O que fazer quando o pacote `seq` chega e o esperado era `expected`.
#[derive(Debug, PartialEq, Eq)]
pub enum Gap {
    /// Chegou depois do seguinte: tarde demais, descartar.
    Late,
    /// `lost` pacotes perdidos de verdade; se `recover`, o último deles vem
    /// da cópia que este pacote trouxe.
    Ahead { lost: u32, recover: bool },
}

pub fn classify(expected: u32, seq: u32, redundant: bool) -> Gap {
    let ahead = seq.wrapping_sub(expected);
    if ahead > u32::MAX / 2 {
        return Gap::Late;
    }
    if ahead > 0 && redundant {
        Gap::Ahead { lost: ahead - 1, recover: true }
    } else {
        Gap::Ahead { lost: ahead, recover: false }
    }
}

/// Um pedaço de áudio na ordem certa, pronto para a fila de reprodução.
#[derive(Debug, PartialEq)]
pub enum Piece<'a> {
    /// Um pacote perdido: tocar silêncio do mesmo tamanho mantém o tempo.
    Silence,
    /// Amostras intercaladas (`frames × canais` do cabeçalho).
    Audio(&'a [f32]),
}

/// Remonta a sequência de pacotes de um sentido: recupera perdas com a cópia
/// que o pacote seguinte traz, preenche o resto com silêncio e conta tudo.
#[derive(Default, Debug)]
pub struct Rx {
    expected: Option<u32>,
    pub lost: u64,
    pub late: u64,
    pub recovered: u64,
}

impl Rx {
    /// `samples` é a saída de [`decode`] para `h`. `emit` recebe os pedaços em ordem.
    pub fn accept<'a>(&mut self, h: &Header, samples: &'a [f32], mut emit: impl FnMut(Piece<'a>)) {
        let n = h.frames as usize * h.channels as usize;
        if let Some(exp) = self.expected {
            match classify(exp, h.seq, h.redundant) {
                Gap::Late => {
                    self.late += 1;
                    return;
                }
                Gap::Ahead { lost, recover } => {
                    // Até 50 pacotes de silêncio: perda maior que isso é queda do enlace.
                    if lost > 0 {
                        self.lost += lost as u64;
                        for _ in 0..lost.min(50) {
                            emit(Piece::Silence);
                        }
                    }
                    if recover {
                        self.recovered += 1;
                        emit(Piece::Audio(&samples[n..2 * n]));
                    }
                }
            }
        }
        self.expected = Some(h.seq.wrapping_add(1));
        emit(Piece::Audio(&samples[..n]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_bate_com_o_vetor_da_rfc_4231() {
        // RFC 4231, caso 2.
        let tag = hmac(b"Jefe", &[b"what do ya want ", b"for nothing?"]);
        let hex: String = tag.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
    }

    #[test]
    fn ida_e_volta_com_24_bits() {
        let key = [7u8; 16];
        let samples: Vec<f32> = (0..FRAMES * 2).map(|i| ((i as f32) * 0.01).sin() * 0.9).collect();
        let h = Header { kind: KIND_AUDIO, channels: 2, session: 42, seq: 9, timestamp: 123_456, frames: FRAMES as u16, redundant: false };
        let mut pkt = [0u8; MAX_PACKET];
        let len = encode(&mut pkt, &key, &h, &samples);
        let mut out = vec![0.0f32; FRAMES * 2];
        assert_eq!(decode(&pkt[..len], &key, &mut out), Some(h));
        let err = samples.iter().zip(&out).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(err < 2.0 / 8_388_607.0, "erro de quantização {err}");
    }

    #[test]
    fn pacote_alterado_ou_com_outra_chave_e_recusado() {
        let key = [1u8; 16];
        let h = Header { kind: KIND_AUDIO, channels: 1, session: 1, seq: 1, timestamp: 0, frames: 4, redundant: false };
        let mut pkt = [0u8; MAX_PACKET];
        let len = encode(&mut pkt, &key, &h, &[0.1, 0.2, 0.3, 0.4]);
        let mut out = [0.0f32; 4];
        assert!(decode(&pkt[..len], &[2u8; 16], &mut out).is_none(), "outra chave");
        pkt[HEADER] ^= 1;
        assert!(decode(&pkt[..len], &key, &mut out).is_none(), "carga alterada");
        assert!(decode(&pkt[..len - 1], &key, &mut out).is_none(), "tamanho errado");
    }

    #[test]
    fn redundancia_leva_o_pacote_anterior() {
        let key = [3u8; 16];
        let cur: Vec<f32> = (0..FRAMES * 2).map(|i| (i as f32 * 0.02).sin() * 0.5).collect();
        let prev: Vec<f32> = (0..FRAMES * 2).map(|i| (i as f32 * 0.05).cos() * 0.4).collect();
        let h = Header { kind: KIND_AUDIO, channels: 2, session: 7, seq: 11, timestamp: 0, frames: FRAMES as u16, redundant: false };
        let mut pkt = [0u8; MAX_PACKET];
        let len = encode_with_prev(&mut pkt, &key, &h, &cur, Some(&prev));
        assert_eq!(len, HEADER + FRAMES * 2 * 3 * 2, "o dobro de carga");
        let mut out = vec![0.0f32; FRAMES * 4];
        let got = decode(&pkt[..len], &key, &mut out).expect("válido");
        assert!(got.redundant);
        let tol = 2.0 / 8_388_607.0;
        assert!(cur.iter().zip(&out[..FRAMES * 2]).all(|(a, b)| (a - b).abs() < tol));
        assert!(prev.iter().zip(&out[FRAMES * 2..]).all(|(a, b)| (a - b).abs() < tol));
        // a assinatura cobre o sinalizador: tirar a marca invalida o pacote
        pkt[7] = 0;
        assert!(decode(&pkt[..len], &key, &mut out).is_none());
    }

    #[test]
    fn pacote_comum_continua_igual() {
        let key = [3u8; 16];
        let h = Header { kind: KIND_AUDIO, channels: 1, session: 1, seq: 1, timestamp: 0, frames: 4, redundant: false };
        let mut pkt = [0u8; MAX_PACKET];
        let len = encode(&mut pkt, &key, &h, &[0.1; 4]);
        assert_eq!(len, HEADER + 12);
        assert!(!peek(&pkt[..len]).unwrap().redundant);
    }

    #[test]
    fn classifica_perdas_e_recuperacao() {
        assert_eq!(classify(5, 5, false), Gap::Ahead { lost: 0, recover: false });
        assert_eq!(classify(5, 6, false), Gap::Ahead { lost: 1, recover: false });
        assert_eq!(classify(5, 6, true), Gap::Ahead { lost: 0, recover: true });
        assert_eq!(classify(5, 8, true), Gap::Ahead { lost: 2, recover: true });
        assert_eq!(classify(5, 4, true), Gap::Late);
        assert_eq!(classify(u32::MAX, 0, true), Gap::Ahead { lost: 0, recover: true });
    }

    /// Envia 1000 pacotes por um canal que perde 10 % deles ao acaso; com a
    /// redundância, só perda de dois seguidos vira silêncio.
    #[test]
    fn redundancia_recupera_perdas_isoladas() {
        let key = [9u8; 16];
        let mut seed = 12345u32;
        let mut rnd = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as f32 / 65536.0
        };
        let run = |redundant: bool, drops: &[bool]| {
            let mut rx = Rx::default();
            let mut pkt = [0u8; MAX_PACKET];
            let mut out = vec![0.0f32; FRAMES * 4];
            let mut prev = vec![0.0f32; FRAMES];
            let (mut audio, mut silence) = (0usize, 0usize);
            for (seq, drop) in drops.iter().enumerate() {
                // cada pacote tem um valor constante = seq, para identificar
                let cur = vec![((seq % 100) as f32 + 1.0) / 200.0; FRAMES];
                let h = Header {
                    kind: KIND_AUDIO,
                    channels: 1,
                    session: 1,
                    seq: seq as u32,
                    timestamp: 0,
                    frames: FRAMES as u16,
                    redundant: false,
                };
                let len = encode_with_prev(&mut pkt, &key, &h, &cur, (redundant && seq > 0).then_some(&prev[..]));
                prev.copy_from_slice(&cur);
                if *drop {
                    continue;
                }
                let got = decode(&pkt[..len], &key, &mut out).unwrap();
                rx.accept(&got, &out, |p| match p {
                    Piece::Silence => silence += 1,
                    Piece::Audio(_) => audio += 1,
                });
            }
            (rx, audio, silence)
        };
        let drops: Vec<bool> = (0..1000).map(|i| i > 0 && i < 999 && rnd() < 0.10).collect();
        let n_drop = drops.iter().filter(|d| **d).count();
        assert!(n_drop > 50, "o sorteio perdeu {n_drop}");
        let (plain, a0, s0) = run(false, &drops);
        assert_eq!(plain.lost as usize, n_drop);
        assert_eq!(s0, n_drop, "sem redundância, cada perda vira silêncio");
        assert_eq!(a0, 1000 - n_drop);
        let (red, a1, s1) = run(true, &drops);
        let pairs = drops.windows(2).filter(|w| w[0] && w[1]).count();
        assert!(red.recovered > 0);
        assert!((red.lost as usize) < n_drop / 3, "perdas com redundância: {} de {n_drop}", red.lost);
        assert!(s1 <= pairs + 5, "silêncio {s1} para {pairs} pares perdidos");
        // o tempo se mantém: cada pacote enviado vira exatamente um pedaço (até o último chegar)
        assert_eq!(a1 + s1, 1000);
    }

    #[test]
    fn pacote_tardio_e_descartado_e_contado() {
        let mut rx = Rx::default();
        let h = |seq| Header { kind: KIND_AUDIO, channels: 1, session: 1, seq, timestamp: 0, frames: 2, redundant: false };
        let s = [0.0f32; 4];
        let mut n = 0;
        rx.accept(&h(5), &s, |_| n += 1);
        rx.accept(&h(7), &s, |_| n += 1); // 6 perdido: 1 silêncio + 1 áudio
        rx.accept(&h(6), &s, |_| n += 1); // atrasado
        assert_eq!((rx.lost, rx.late, n), (1, 1, 3)); // 1 + (silêncio + áudio) + 0
    }
}
