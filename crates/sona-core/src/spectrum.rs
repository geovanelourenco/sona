//! Analisador de espectro (RTA) de um canal por vez.
//!
//! Banco de 32 filtros passa-faixa em terços de oitava (25 Hz a 16 kHz). Cada
//! bloco gera um nível RMS por faixa, guardado como pico em [`crate::Meters`]
//! e lido pelo servidor a 20 Hz. Toda a memória é reservada na criação:
//! processar não aloca nem trava. O motor só alimenta o analisador do canal
//! que a interface está olhando (`Meters::watch`), então o custo é de 64
//! biquads por amostra em um canal só.

use crate::level::flush;

/// Quantas faixas de frequência.
pub const BANDS: usize = 32;
/// Frequência central da primeira e da última faixa.
pub const F_MIN: f32 = 25.0;
pub const F_MAX: f32 = 16_000.0;

/// Frequência central (Hz) da faixa `i`.
pub fn band_freq(i: usize) -> f32 {
    F_MIN * (F_MAX / F_MIN).powf(i as f32 / (BANDS - 1) as f32)
}

#[derive(Clone, Copy, Default)]
struct Band {
    b0: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
    /// Faixa acima de Nyquist: fica zerada.
    off: bool,
}

/// Um banco de filtros. O analisador tem dois: antes e depois do EQ.
#[derive(Clone)]
pub struct Bank {
    bands: [Band; BANDS],
}

impl Bank {
    pub fn new(sample_rate: f32) -> Bank {
        // Largura de um passo, em oitavas, e o Q correspondente.
        let oct = (F_MAX / F_MIN).log2() / (BANDS - 1) as f32;
        let q = 1.0 / (2.0 * (std::f32::consts::LN_2 / 2.0 * oct).sinh());
        let mut bands = [Band::default(); BANDS];
        for (i, b) in bands.iter_mut().enumerate() {
            let f = band_freq(i);
            if f >= sample_rate * 0.45 {
                b.off = true;
                continue;
            }
            // Passa-faixa de ganho de pico 0 dB (RBJ).
            let w = 2.0 * std::f32::consts::PI * f / sample_rate;
            let alpha = w.sin() / (2.0 * q);
            let a0 = 1.0 + alpha;
            b.b0 = alpha / a0;
            b.a1 = -2.0 * w.cos() / a0;
            b.a2 = (1.0 - alpha) / a0;
        }
        Bank { bands }
    }

    /// Filtra `x` e devolve, em `out`, o RMS de cada faixa neste bloco.
    pub fn analyze(&mut self, x: &[f32], out: &mut [f32; BANDS]) {
        let n = x.len().max(1) as f32;
        for (b, o) in self.bands.iter_mut().zip(out.iter_mut()) {
            if b.off {
                *o = 0.0;
                continue;
            }
            let (mut z1, mut z2, mut sum) = (b.z1, b.z2, 0.0f32);
            for &s in x {
                // Forma direta transposta II com b1 = 0 e b2 = -b0.
                let y = b.b0 * s + z1;
                z1 = flush(z2 - b.a1 * y);
                z2 = flush(-b.b0 * s - b.a2 * y);
                sum += y * y;
            }
            b.z1 = z1;
            b.z2 = z2;
            *o = (sum / n).sqrt();
        }
    }
}

/// Os dois bancos e a memória de trabalho do analisador de um canal.
pub struct Analyzer {
    pub pre: Bank,
    pub post: Bank,
    /// Amostras do canal (mono) antes e depois do EQ, preenchidas pelo motor.
    pub tap_pre: Vec<f32>,
    pub tap_post: Vec<f32>,
}

impl Analyzer {
    pub fn new(sample_rate: f32, max_block: usize) -> Analyzer {
        Analyzer {
            pre: Bank::new(sample_rate),
            post: Bank::new(sample_rate),
            tap_pre: vec![0.0; max_block],
            tap_post: vec![0.0; max_block],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peak_band(freq: f32) -> usize {
        let sr = 48_000.0;
        let mut bank = Bank::new(sr);
        let x: Vec<f32> = (0..4800).map(|i| 0.5 * (2.0 * std::f32::consts::PI * freq * i as f32 / sr).sin()).collect();
        let mut out = [0.0; BANDS];
        for chunk in x.chunks(256) {
            bank.analyze(chunk, &mut out);
        }
        out.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0
    }

    #[test]
    fn senoide_acende_a_faixa_mais_proxima() {
        for f in [100.0, 1000.0, 5000.0] {
            let i = peak_band(f);
            let ratio = band_freq(i) / f;
            assert!((0.88..1.13).contains(&ratio), "{f} Hz caiu na faixa de {} Hz", band_freq(i));
        }
    }

    #[test]
    fn silencio_da_zero() {
        let mut bank = Bank::new(48_000.0);
        let mut out = [1.0; BANDS];
        bank.analyze(&[0.0; 256], &mut out);
        assert!(out.iter().all(|v| *v == 0.0));
    }
}
