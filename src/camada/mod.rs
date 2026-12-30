//! A camada transparente em que quem transmite vê os rabiscos dos outros, por cima
//! do que está na tela dele.
//!
//! Só existe enquanto a pessoa permite rabiscos e está no ar, e só ocupa a tela
//! enquanto há algum: um jogo em tela cheia não a paga à toa. Cliques e teclas
//! passam por ela.

use crate::{
    plataforma::{Janela, TESTE},
    riscos::Lousa,
};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc,
};
use std::time::Duration;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as sistema;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use self::windows as sistema;

/// Uns 30 desenhos por segundo.
const PASSO: Duration = Duration::from_millis(33);

/// O tamanho do vídeo no ar, para os riscos caírem no lugar certo.
#[derive(Default)]
pub struct Tamanho(AtomicU64);

impl Tamanho {
    pub fn guardar(&self, l: u32, a: u32) {
        self.0.store((l as u64) << 32 | a as u64, Ordering::Relaxed);
    }

    pub fn ler(&self) -> (u32, u32) {
        let v = self.0.load(Ordering::Relaxed);
        ((v >> 32) as u32, v as u32)
    }
}

pub struct Camada {
    /// O que está sendo transmitido.
    pub alvo: String,
    parar: Arc<AtomicBool>,
}

impl Camada {
    /// `None` quando o que se transmite não está na tela.
    pub fn abrir(j: &Janela, lousa: Lousa, video: Arc<Tamanho>) -> Option<Self> {
        if j.id == TESTE || j.e_camera() {
            return None;
        }
        let parar = Arc::new(AtomicBool::new(false));
        let (p, janela) = (parar.clone(), j.clone());
        let fio = std::thread::Builder::new().name("rabiscos".into()).spawn(move || {
            if let Err(e) = sistema::rodar(&janela, &lousa, &video, &p) {
                crate::anotar!("rabiscos na própria tela: {e:#}");
            }
        });
        fio.ok().map(|_| Self { alvo: j.id.clone(), parar })
    }
}

impl Drop for Camada {
    fn drop(&mut self) {
        self.parar.store(true, Ordering::Relaxed);
    }
}

/// O que mudou desde o último desenho.
enum Mudou {
    Vazia,
    Nada,
    Sim,
}

fn olhar(lousa: &Lousa, versao: &mut u64) -> Mudou {
    let mut q = lousa.lock().unwrap();
    q.caducar();
    let nova = std::mem::replace(versao, q.versao) != q.versao;
    match () {
        _ if q.riscos.is_empty() => Mudou::Vazia,
        _ if nova || q.sumindo() => Mudou::Sim,
        _ => Mudou::Nada,
    }
}
