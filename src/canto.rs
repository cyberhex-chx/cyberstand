//! A câmera num canto da transmissão, por cima do jogo ou da tela. Ela tem o
//! próprio pipeline e só entrega a imagem mais recente: se a câmera falhar ou for
//! desligada, a transmissão continua.

use crate::plataforma::{self, Janela};
use gst::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex,
};

#[derive(Clone, Copy, PartialEq, Default, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lado {
    CimaEsquerda,
    CimaDireita,
    BaixoEsquerda,
    #[default]
    BaixoDireita,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Lugar {
    pub lado: Lado,
    /// Altura, em porcentagem da altura da imagem.
    pub tamanho: u32,
}

pub const TAMANHOS: std::ops::RangeInclusive<u32> = 12..=45;

impl Default for Lugar {
    fn default() -> Self {
        Self { lado: Lado::default(), tamanho: 25 }
    }
}

/// Imagem da câmera em BGRA, já do tamanho em que aparece.
pub struct Quadro {
    #[cfg_attr(not(windows), allow(dead_code))]
    pub pixels: Vec<u8>,
    pub largura: u32,
    pub altura: u32,
    /// Os mesmos pixels, prontos para o GStreamer desenhar.
    pub camada: gst_video::VideoOverlayRectangle,
}

#[derive(Default)]
struct Atual {
    camera: Option<Janela>,
    pipeline: Option<gst::Pipeline>,
    quadro: Option<Arc<Quadro>>,
    /// Tamanho pedido à câmera.
    pedido: (u32, u32),
    problema: Option<String>,
}

#[derive(Default)]
pub struct Canto {
    atual: Arc<Mutex<Atual>>,
    lugar: Mutex<Lugar>,
    ligado: AtomicBool,
    /// Muda a cada vez que ligamos: o que sobrou da câmera anterior é ignorado.
    vez: Arc<AtomicU64>,
}

fn encerrar(p: Option<gst::Pipeline>) {
    // Soltar a câmera pode demorar; a tela não espera.
    if let Some(p) = p {
        std::thread::spawn(move || p.set_state(gst::State::Null));
    }
}

impl Canto {
    pub fn ligado(&self) -> bool {
        self.ligado.load(Ordering::Relaxed)
    }

    pub fn camera(&self) -> Option<Janela> {
        self.atual.lock().unwrap().camera.clone()
    }

    pub fn problema(&self) -> Option<String> {
        self.atual.lock().unwrap().problema.clone()
    }

    pub fn lugar(&self) -> Lugar {
        *self.lugar.lock().unwrap()
    }

    pub fn mudar_lugar(&self, l: Lugar) {
        *self.lugar.lock().unwrap() = Lugar { tamanho: l.tamanho.clamp(*TAMANHOS.start(), *TAMANHOS.end()), ..l };
    }

    pub fn desligar(&self) {
        self.ligado.store(false, Ordering::Relaxed);
        self.vez.fetch_add(1, Ordering::Relaxed);
        let antes = std::mem::take(&mut *self.atual.lock().unwrap());
        encerrar(antes.pipeline);
    }

    /// Abre a câmera noutra thread. Um problema aparece em `problema`.
    pub fn ligar(&self, camera: &Janela) {
        self.desligar();
        let vez = self.vez.load(Ordering::Relaxed);
        *self.atual.lock().unwrap() = Atual { camera: Some(camera.clone()), ..Default::default() };
        self.ligado.store(true, Ordering::Relaxed);
        let (atual, contador, camera) = (self.atual.clone(), self.vez.clone(), camera.clone());
        std::thread::spawn(move || {
            let (a, c) = (atual.clone(), contador.clone());
            let chegou = move |q: Quadro| {
                let mut a = a.lock().unwrap();
                if c.load(Ordering::Relaxed) == vez {
                    (a.quadro, a.problema) = (Some(Arc::new(q)), None);
                }
            };
            let (a, c) = (atual.clone(), contador.clone());
            let falhou = move |m: String| {
                crate::anotar!("câmera no canto: {m}");
                let mut a = a.lock().unwrap();
                if c.load(Ordering::Relaxed) == vez {
                    (a.quadro, a.problema) = (None, Some("a câmera parou ou não abriu; veja se outro programa a está usando".into()));
                }
            };
            match plataforma::camera_do_canto(&camera, chegou, falhou.clone()) {
                Ok(p) => {
                    let mut a = atual.lock().unwrap();
                    if contador.load(Ordering::Relaxed) == vez {
                        a.pipeline = Some(p);
                    } else {
                        encerrar(Some(p));
                    }
                }
                Err(e) => falhou(format!("{e:#}")),
            }
        });
    }

    /// A imagem de agora e onde ela fica numa transmissão de `l`×`a`.
    pub fn agora(&self, l: u32, a: u32) -> Option<(Arc<Quadro>, u32, u32)> {
        if !self.ligado() {
            return None;
        }
        let lugar = self.lugar();
        let mut atual = self.atual.lock().unwrap();
        let q = atual.quadro.clone()?;
        let par = |v: u32| (v & !1).max(2);
        let altura = par(a * lugar.tamanho / 100);
        // Numa janela estreita a largura é que manda.
        let largura = par((altura * q.largura / q.altura.max(1)).min(l * 6 / 10));
        // Refazer a conta a partir de uma imagem já arredondada a faria andar.
        if (q.altura.abs_diff(altura) > 1 || q.largura.abs_diff(largura) > 3) && atual.pedido != (largura, altura) {
            atual.pedido = (largura, altura);
            if let Some(t) = atual.pipeline.as_ref().and_then(|p| p.by_name("tamanho")) {
                t.set_property("caps", plataforma::formato_do_canto(Some((largura, altura))));
            }
        }
        // As primeiras imagens ainda vêm no tamanho da câmera.
        if q.altura > a * 6 / 10 || q.largura > l * 7 / 10 {
            return None;
        }
        let vao = par(a / 40);
        let (direita, baixo) = (par(l - q.largura - vao), par(a.saturating_sub(q.altura + vao)));
        let (x, y) = match lugar.lado {
            Lado::CimaEsquerda => (vao, vao),
            Lado::CimaDireita => (direita, vao),
            Lado::BaixoEsquerda => (vao, baixo),
            Lado::BaixoDireita => (direita, baixo),
        };
        Some((q, x, y))
    }

    /// A mesma imagem como camada do GStreamer.
    pub fn camada(&self, l: u32, a: u32) -> Option<gst_video::VideoOverlayComposition> {
        let (q, x, y) = self.agora(l, a)?;
        let mut r = q.camada.copy();
        r.get_mut()?.set_render_rectangle(x as i32, y as i32, q.largura, q.altura);
        gst_video::VideoOverlayComposition::new([&r]).ok()
    }
}

impl Quadro {
    /// `pixels` em BGRA. Ganha um contorno escuro, para se separar do jogo.
    pub fn novo(mut pixels: Vec<u8>, largura: u32, altura: u32) -> anyhow::Result<Self> {
        let (l, a) = (largura as usize, altura as usize);
        anyhow::ensure!(l > 0 && a > 0 && pixels.len() == l * a * 4, "imagem de câmera incompleta");
        for (i, p) in pixels.chunks_exact_mut(4).enumerate() {
            let (x, y) = (i % l, i / l);
            if x < 2 || y < 2 || x + 2 >= l || y + 2 >= a {
                p.copy_from_slice(&[0x14, 0x0d, 0x10, 0xff]);
            }
            p[3] = 0xff;
        }
        let mut b = gst::Buffer::from_slice(pixels.clone());
        gst_video::VideoMeta::add(b.get_mut().unwrap(), gst_video::VideoFrameFlags::empty(), gst_video::VideoFormat::Bgra, largura, altura)?;
        let camada = gst_video::VideoOverlayRectangle::new_raw(&b, 0, 0, largura, altura, gst_video::VideoOverlayFormatFlags::empty());
        Ok(Self { pixels, largura, altura, camada })
    }
}

#[cfg(test)]
pub mod testes {
    use super::*;
    use std::time::{Duration, Instant};

    /// Câmera verde, já aberta e no tamanho certo para uma imagem de `l`×`a`.
    pub fn verde(c: &Canto, l: u32, a: u32) {
        c.ligar(&Janela { id: plataforma::CAMERA_DE_TESTE.into(), ..Default::default() });
        let t = Instant::now();
        loop {
            if c.agora(l, a).is_some_and(|(q, ..)| q.altura.abs_diff(a / 4) <= 2) {
                return;
            }
            assert!(t.elapsed() < Duration::from_secs(10), "a câmera não chegou: {:?}", c.problema());
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn camera_vai_para_o_canto_escolhido_e_muda_na_hora() {
        gst::init().unwrap();
        let c = Canto::default();
        verde(&c, 1280, 720);
        let (q, x, y) = c.agora(1280, 720).unwrap();
        assert_eq!((q.largura, q.altura), (240, 180), "a câmera de teste é 4:3");
        assert_eq!((x, y), (1280 - 240 - 18, 720 - 180 - 18));
        c.mudar_lugar(Lugar { lado: Lado::CimaEsquerda, tamanho: 40 });
        let t = Instant::now();
        while c.agora(1280, 720).is_none_or(|(q, x, y)| (q.altura, x, y) != (288, 18, 18)) {
            assert!(t.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(20));
        }
        c.desligar();
        assert!(c.agora(1280, 720).is_none() && c.camera().is_none());
    }

    #[test]
    fn camera_que_nao_existe_so_deixa_um_aviso() {
        gst::init().unwrap();
        let c = Canto::default();
        c.ligar(&Janela { id: "camera:/dev/nenhuma".into(), ..Default::default() });
        let t = Instant::now();
        while c.problema().is_none() {
            assert!(t.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(c.agora(1280, 720).is_none());
    }
}
