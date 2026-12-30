//! Deixa todas as transmissões com um volume parecido: levanta o jogo que chega
//! baixo e segura o que chega alto demais. Age em quem ouve, então vale também
//! para amigos com versões antigas.
//!
//! O volume é medido como o ouvido o percebe (a ponderação K da ITU-R BS.1770) e
//! o ganho anda devagar, para o jogo não perder a diferença entre um sussurro e
//! uma explosão. O silêncio não conta: subiria o chiado.

use std::sync::atomic::{AtomicBool, Ordering};

pub static LIGADO: AtomicBool = AtomicBool::new(true);

/// A taxa em que os filtros abaixo foram calculados.
pub const TAXA: usize = 48_000;
const BLOCO: usize = TAXA / 100;
/// Volume percebido a que tudo é levado, em LUFS.
const ALVO: f64 = -20.0;
/// Abaixo disto é silêncio.
const SILENCIO: f64 = -65.0;
/// Um trecho tão abaixo da média é uma pausa do jogo, e só pesa se durar.
const PAUSA: f64 = 20.0;
const MEMORIA: f64 = 3.0;
const MEMORIA_NA_PAUSA: f64 = 24.0;
const MENOR: f64 = -12.0;
const MAIOR: f64 = 30.0;
const SOBE: f64 = 6.0;
const DESCE: f64 = 20.0;
const TETO: f32 = 0.89;

#[derive(Clone, Copy, Default)]
struct Filtro {
    a: f64,
    b: f64,
}

impl Filtro {
    fn passar(&mut self, [b0, b1, b2, a1, a2]: [f64; 5], x: f64) -> f64 {
        let y = b0 * x + self.a;
        self.a = b1 * x - a1 * y + self.b;
        self.b = b2 * x - a2 * y;
        y
    }
}

const AGUDOS: [f64; 5] = [1.53512485958697, -2.69169618940638, 1.19839281085285, -1.69065929318241, 0.73248077421585];
const GRAVES: [f64; 5] = [1.0, -2.0, 1.0, -1.99004745483398, 0.99007225036621];

fn db(energia: f64) -> f64 {
    10.0 * energia.max(1e-12).log10() - 0.691
}

pub struct Nivelador {
    canais: usize,
    filtros: Vec<[Filtro; 2]>,
    soma: f64,
    contadas: usize,
    /// Energia média do que não é silêncio, e quantos segundos ela já viu.
    media: f64,
    ouvido: f64,
    /// Em dB, no começo e no fim do bloco atual.
    antes: f64,
    ganho: f64,
    limite: f32,
}

impl Nivelador {
    pub fn novo(canais: usize) -> Self {
        let canais = canais.max(1);
        Self { canais, filtros: vec![Default::default(); canais], soma: 0.0, contadas: 0, media: 0.0, ouvido: 0.0, antes: 0.0, ganho: 0.0, limite: 1.0 }
    }

    pub fn canais(&self) -> usize {
        self.canais
    }

    /// Amostras intercaladas, a `TAXA` por segundo.
    pub fn passar(&mut self, som: &mut [f32], ligado: bool) {
        // De volta ao volume original, não há mais o que fazer.
        if !ligado && self.ganho == 0.0 && self.antes == 0.0 && self.limite > 0.999 {
            (self.media, self.ouvido) = (0.0, 0.0);
            return;
        }
        let solta = 1.0 - (-1.0 / (0.1 * TAXA as f32)).exp();
        for quadro in som.chunks_exact_mut(self.canais) {
            for (x, f) in quadro.iter().zip(&mut self.filtros) {
                let x = if x.is_finite() { *x as f64 } else { 0.0 };
                let alto = f[0].passar(AGUDOS, x);
                self.soma += f[1].passar(GRAVES, alto).powi(2);
            }
            let t = self.contadas as f64 / BLOCO as f64;
            let g = 10f64.powf((self.antes + (self.ganho - self.antes) * t) / 20.0) as f32;
            let pico = quadro.iter().fold(0f32, |p, x| p.max((x * g).abs()));
            let cabe = if ligado && pico > TETO { TETO / pico } else { 1.0 };
            self.limite = if cabe < self.limite { cabe } else { self.limite + (cabe - self.limite) * solta };
            for x in quadro {
                *x *= g * self.limite;
            }
            self.contadas += 1;
            if self.contadas == BLOCO {
                self.fechar_bloco(ligado);
            }
        }
    }

    fn fechar_bloco(&mut self, ligado: bool) {
        let e = self.soma / BLOCO as f64;
        (self.soma, self.contadas) = (0.0, 0);
        let dt = BLOCO as f64 / TAXA as f64;
        if db(e) > SILENCIO {
            let memoria = if self.ouvido > 1.0 && db(e) < db(self.media) - PAUSA { MEMORIA_NA_PAUSA } else { MEMORIA };
            self.ouvido += dt;
            // No começo é a média simples, que acerta logo.
            self.media += (e - self.media) * (dt / memoria.min(self.ouvido)).min(1.0);
        }
        // Meio segundo de som antes de decidir: um estalo não é o jogo.
        let quer = match (ligado, self.ouvido > 0.5) {
            (false, _) => 0.0,
            (_, true) => (ALVO - db(self.media)).clamp(MENOR, MAIOR),
            _ => self.ganho,
        };
        self.antes = self.ganho;
        // No silêncio o ganho fica onde está.
        if !ligado || db(e) > SILENCIO {
            self.ganho += (quer - self.ganho).clamp(-DESCE * dt, SOBE * dt * if ligado { 1.0 } else { 4.0 });
        }
    }
}

/// Nivela o que passa por `pad`, em F32 intercalado.
pub fn instalar(pad: &gst::Pad) {
    use gst::prelude::*;
    let mut n = Nivelador::novo(2);
    let n = std::sync::Mutex::new(move |canais: usize, som: &mut [f32]| {
        if n.canais() != canais {
            n = Nivelador::novo(canais);
        }
        n.passar(som, LIGADO.load(Ordering::Relaxed));
    });
    pad.add_probe(gst::PadProbeType::BUFFER, move |pad, i| {
        let canais = pad.current_caps().and_then(|c| c.structure(0)?.get::<i32>("channels").ok()).unwrap_or(2);
        if let Some(b) = i.buffer_mut() {
            if let Ok(mut m) = b.make_mut().map_writable() {
                // As amostras ficam alinhadas na prática; se não, passam como vieram.
                if let (&mut [], som, _) = unsafe { m.as_mut_slice().align_to_mut::<f32>() } {
                    (n.lock().unwrap())(canais.max(1) as usize, som);
                }
            }
        }
        gst::PadProbeReturn::Ok
    });
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Um ruído com a energia espalhada como a de um jogo, a `nivel` dBFS de pico.
    fn som(nivel: f64, segundos: f64, semente: &mut u32) -> Vec<f32> {
        let g = 10f64.powf(nivel / 20.0) as f32;
        let mut baixo = 0f32;
        (0..(segundos * TAXA as f64) as usize)
            .flat_map(|_| {
                *semente ^= *semente << 13;
                *semente ^= *semente >> 17;
                *semente ^= *semente << 5;
                baixo += ((*semente as f32 / u32::MAX as f32) * 2.0 - 1.0 - baixo) * 0.3;
                [baixo * g; 2]
            })
            .collect()
    }

    fn volume(s: &[f32]) -> f64 {
        let mut f = [Filtro::default(); 2];
        let e: f64 = s.iter().step_by(2).map(|x| { let a = f[0].passar(AGUDOS, *x as f64); 2.0 * f[1].passar(GRAVES, a).powi(2) }).sum();
        db(e / (s.len() / 2) as f64)
    }

    fn passar(n: &mut Nivelador, mut s: Vec<f32>, ligado: bool) -> Vec<f32> {
        // Em pedaços de 20 ms, como os que chegam da rede.
        s.chunks_mut(1920).for_each(|p| n.passar(p, ligado));
        s
    }

    fn fim(s: &[f32]) -> &[f32] {
        &s[s.len() - 2 * TAXA..]
    }

    #[test]
    fn baixo_e_alto_chegam_ao_mesmo_volume() {
        let mut r = 7;
        for nivel in [-30.0, -18.0, 0.0] {
            let entrou = som(nivel, 8.0, &mut r);
            let saiu = passar(&mut Nivelador::novo(2), entrou.clone(), true);
            println!("{:.1} LUFS -> {:.1}", volume(fim(&entrou)), volume(fim(&saiu)));
            assert!((volume(fim(&saiu)) - ALVO).abs() < 1.5, "{nivel}: {}", volume(fim(&saiu)));
            assert!(saiu.iter().all(|x| x.abs() <= TETO + 0.001));
        }
    }

    #[test]
    fn silencio_nao_vira_chiado_e_estouro_e_segurado() {
        let (mut r, mut n) = (9, Nivelador::novo(2));
        passar(&mut n, som(-30.0, 8.0, &mut r), true);
        let g = n.ganho;
        assert!(g > 10.0);
        let chiado = passar(&mut n, som(-75.0, 5.0, &mut r), true);
        assert_eq!(n.ganho, g, "no silêncio o ganho não muda");
        assert!(volume(&chiado) < -40.0);
        // O jogo baixo de repente explode: nada passa do teto, e logo volta a caber.
        let estouro = passar(&mut n, som(0.0, 3.0, &mut r), true);
        assert!(estouro.iter().all(|x| x.abs() <= TETO + 0.001));
        assert!(n.ganho < g - 15.0, "{}", n.ganho);
    }

    #[test]
    fn uma_pausa_curta_nao_levanta_o_volume_mas_uma_mudanca_de_verdade_sim() {
        let (mut r, mut n) = (11, Nivelador::novo(2));
        passar(&mut n, som(-10.0, 8.0, &mut r), true);
        let g = n.ganho;
        passar(&mut n, som(-38.0, 3.0, &mut r), true);
        assert!(n.ganho - g < 1.5, "uma cena calma continua calma: {g} -> {}", n.ganho);
        passar(&mut n, som(-38.0, 100.0, &mut r), true);
        assert!(n.ganho - g > 15.0, "o amigo abaixou o jogo: {g} -> {}", n.ganho);
    }

    #[test]
    fn desligado_devolve_o_som_como_veio() {
        let (mut r, mut n) = (13, Nivelador::novo(2));
        let s = som(-30.0, 1.0, &mut r);
        assert_eq!(passar(&mut n, s.clone(), false), s);
        passar(&mut n, som(-30.0, 8.0, &mut r), true);
        passar(&mut n, som(-30.0, 3.0, &mut r), false);
        assert_eq!(passar(&mut n, s.clone(), false), s, "e volta ao original aos poucos");
    }

    #[test]
    fn nivela_dentro_do_gstreamer() {
        use gst::prelude::*;
        gst::init().unwrap();
        let p = gst::parse::launch("audiotestsrc wave=pink-noise volume=0.02 num-buffers=400 samplesperbuffer=960 ! audio/x-raw,format=S16LE,rate=48000,channels=2 ! audioconvert ! capsfilter name=plano caps=audio/x-raw,format=F32LE,rate=48000,layout=interleaved ! appsink name=fim sync=false").unwrap().downcast::<gst::Pipeline>().unwrap();
        instalar(&p.by_name("plano").unwrap().static_pad("src").unwrap());
        p.set_state(gst::State::Playing).unwrap();
        let fim = p.by_name("fim").unwrap().downcast::<gst_app::AppSink>().unwrap();
        let mut v = vec![];
        while let Ok(s) = fim.pull_sample() {
            v.push(s.buffer().unwrap().map_readable().unwrap().chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap()).abs()).fold(0.0, f32::max));
        }
        p.set_state(gst::State::Null).unwrap();
        let media = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
        assert_eq!(v.len(), 400);
        assert!(media(&v[300..]) > media(&v[..20]) * 3.0, "{} {}", media(&v[..20]), media(&v[300..]));
    }
}
