//! Ícone na bandeja do sistema. Ganha um ponto vermelho enquanto transmitimos.

use crate::{
    mesa::Mesa,
    sala::{Evento, Painel},
};
use eframe::egui::{Context, ViewportCommand, ViewportId};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
        Arc, Mutex, OnceLock,
    },
    thread::JoinHandle,
    time::Duration,
};

#[cfg_attr(windows, path = "bandeja_windows.rs")]
#[cfg_attr(target_os = "linux", path = "bandeja_linux.rs")]
mod sistema;
pub use sistema::trazer_para_frente;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Pedido {
    Abrir,
    Pausar,
    Clipe,
    Microfone,
    Parar,
    Sair,
}

type Agir = Arc<dyn Fn(Pedido) + Send + Sync>;
type Ler = Box<dyn Fn() -> Estado + Send>;

#[derive(Clone, PartialEq, Debug, Default)]
struct Estado {
    no_ar: Option<String>,
    /// Há transmissão, nossa ou de outra pessoa, para salvar um clipe.
    clipa: bool,
    assistindo: usize,
    pausada: bool,
    /// `None` com ele desligado; senão, se está mudo.
    microfone: Option<bool>,
}

impl Estado {
    fn de(p: &Painel, m: &Mesa) -> Self {
        // O título da janela pode ser íntimo; aqui vai o mesmo que a sala vê.
        Self { clipa: p.no_ar.is_some() || p.transmissoes.iter().any(|t| t.vendo), no_ar: p.no_ar.as_ref().map(|j| j.nome().to_string()), assistindo: p.pessoas.iter().filter(|x| x.assistindo).count(), pausada: p.pausada, microfone: m.microfone() }
    }

    fn pausar(&self) -> &'static str {
        if self.pausada { "Retomar a transmissão" } else { "Pausar a transmissão" }
    }

    fn mic(&self) -> &'static str {
        if self.microfone == Some(true) { "Reativar o microfone" } else { "Silenciar o microfone" }
    }

    fn texto(&self) -> String {
        match (&self.no_ar, self.assistindo) {
            (Some(a), _) if self.pausada => format!("Transmissão de {a} pausada"),
            (None, _) => "Você não está transmitindo".into(),
            (Some(a), 0) => format!("Transmitindo {a}, ninguém assistindo"),
            (Some(a), 1) => format!("Transmitindo {a}, 1 pessoa assistindo"),
            (Some(a), n) => format!("Transmitindo {a}, {n} pessoas assistindo"),
        }
    }
}

/// O ícone do app em RGBA, com o ponto vermelho quando no ar.
fn icone(lado: usize, no_ar: bool) -> Vec<u8> {
    static ORIGINAL: OnceLock<eframe::egui::IconData> = OnceLock::new();
    let o = ORIGINAL.get_or_init(|| eframe::icon_data::from_png_bytes(include_bytes!("../linux/cyberstand.png")).unwrap_or_default());
    let k = o.width as usize / lado;
    let mut v = Vec::with_capacity(lado * lado * 4);
    for y in 0..lado {
        for x in 0..lado {
            let mut soma = [0u32; 4];
            for i in 0..k * k {
                let p = ((y * k + i / k) * o.width as usize + x * k + i % k) * 4;
                let a = o.rgba[p + 3] as u32;
                (0..3).for_each(|c| soma[c] += o.rgba[p + c] as u32 * a);
                soma[3] += a;
            }
            let cor = |c: usize| (soma[c] / soma[3].max(1)) as f32;
            let mut pixel = [cor(0), cor(1), cor(2), soma[3] as f32 / (k * k) as f32];
            if no_ar {
                let (l, r) = (lado as f32, lado as f32 * 0.23);
                let centro = l - r - 0.5;
                let d = (x as f32 + 0.5 - centro).hypot(y as f32 + 0.5 - centro);
                // Um vão em volta separa o ponto do desenho.
                pixel[3] *= (d - r - l * 0.06 + 0.5).clamp(0.0, 1.0);
                let dentro = (r - d + 0.5).clamp(0.0, 1.0);
                if dentro > 0.0 {
                    pixel = [0xf0 as f32, 0x35 as f32, 0x4b as f32, 255.0 * dentro];
                }
            }
            v.extend(pixel.map(|c| c.round() as u8));
        }
    }
    v
}

pub struct Bandeja {
    parar: Arc<AtomicBool>,
    fio: Option<JoinHandle<()>>,
}

impl Bandeja {
    pub fn abrir(painel: Arc<Mutex<Painel>>, tela: Arc<OnceLock<Context>>, tx: Sender<Evento>, mesa: Arc<Mesa>) -> Self {
        let parar = Arc::new(AtomicBool::new(false));
        let (tx, fim, p, m) = (Mutex::new(tx), parar.clone(), painel.clone(), mesa.clone());
        let agir: Agir = Arc::new(move |pedido| match (pedido, tela.get()) {
            (Pedido::Parar, _) => {
                let _ = tx.lock().unwrap().send(Evento::Parar);
            }
            (Pedido::Pausar, _) => {
                let pausada = p.lock().unwrap().pausada;
                let _ = tx.lock().unwrap().send(Evento::Pausar(!pausada));
            }
            (Pedido::Clipe, _) => {
                let _ = tx.lock().unwrap().send(Evento::Clipe(None));
            }
            (Pedido::Microfone, _) => m.mudar(|e| e.mic_mudo = !e.mic_mudo),
            (Pedido::Abrir, Some(c)) => {
                c.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Minimized(false));
                c.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
                c.request_repaint_of(ViewportId::ROOT);
                sistema::trazer_para_frente(crate::ui::NOME);
            }
            (Pedido::Sair, c) => {
                if let Some(c) = c {
                    c.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
                    c.request_repaint_of(ViewportId::ROOT);
                }
                // Escondida em outra área de trabalho, a janela pode não
                // responder. Se ela fechou, `fim` já vale e nada disto acontece.
                let (tx, fim) = (tx.lock().unwrap().clone(), fim.clone());
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(4));
                    if !fim.swap(true, Ordering::Relaxed) {
                        crate::anotar!("a janela não fechou sozinha; encerrando");
                        let _ = tx.send(Evento::Sair);
                        std::thread::sleep(Duration::from_millis(1500));
                        std::process::exit(0);
                    }
                });
            }
            _ => {}
        });
        let (p, ler_fim) = (painel, parar.clone());
        let ler: Ler = Box::new(move || Estado::de(&p.lock().unwrap(), &mesa));
        let fio = std::thread::Builder::new().name("bandeja".into()).spawn(move || {
            if let Err(e) = sistema::rodar(&ler, agir, &ler_fim) {
                crate::anotar!("ícone na bandeja: {e:#}");
            }
        });
        Self { parar, fio: fio.ok() }
    }
}

impl Drop for Bandeja {
    fn drop(&mut self) {
        // No Windows, sem isto o ícone ficaria lá depois de o app fechar.
        self.parar.store(true, Ordering::Relaxed);
        if let Some(f) = self.fio.take() {
            let _ = f.join();
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn ponto_vermelho_so_no_ar() {
        let vermelhos = |v: &[u8]| v.chunks(4).filter(|p| p[0] > 200 && p[1] < 90 && p[2] < 110 && p[3] > 200).count();
        for lado in [32, 64] {
            let (parado, no_ar) = (icone(lado, false), icone(lado, true));
            assert_eq!((parado.len(), no_ar.len()), (lado * lado * 4, lado * lado * 4));
            assert!(vermelhos(&parado) == 0 && vermelhos(&no_ar) > lado * lado / 10);
            if let Ok(d) = std::env::var("ARQ_IMAGENS") {
                for (n, v) in [("parado", parado), ("no-ar", no_ar)] {
                    image::save_buffer(format!("{d}/bandeja-{n}-{lado}.png"), &v, lado as u32, lado as u32, image::ColorType::Rgba8).unwrap();
                }
            }
        }
    }

    #[test]
    fn texto_conta_quem_assiste() {
        let e = |n| Estado { no_ar: Some("Elden Ring".into()), assistindo: n, ..Default::default() }.texto();
        assert_eq!((e(1).as_str(), e(2).as_str()), ("Transmitindo Elden Ring, 1 pessoa assistindo", "Transmitindo Elden Ring, 2 pessoas assistindo"));
    }
}
