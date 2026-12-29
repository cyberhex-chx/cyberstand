//! Atalhos que funcionam com o jogo na frente. No Windows o próprio app reserva
//! as teclas; no Wayland quem manda nelas é o compositor, então ele chama
//! `cyberstand --atalho <ação>`, que fala com a cópia aberta.

use crate::sala::Evento;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{mpsc::Sender, Mutex},
};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Acao {
    Transmitir,
    Pausar,
    Microfone,
    Clipe,
}

pub const TODAS: [Acao; 4] = [Acao::Transmitir, Acao::Pausar, Acao::Microfone, Acao::Clipe];

impl Acao {
    pub fn palavra(self) -> &'static str {
        match self {
            Self::Transmitir => "transmitir",
            Self::Pausar => "pausar",
            Self::Microfone => "microfone",
            Self::Clipe => "clipe",
        }
    }

    pub fn da_palavra(p: &str) -> Option<Self> {
        TODAS.into_iter().find(|a| a.palavra() == p.trim())
    }

    pub fn nome(self) -> &'static str {
        match self {
            Self::Transmitir => "Transmitir ou parar",
            Self::Pausar => "Pausar ou retomar",
            Self::Microfone => "Silenciar ou reativar o microfone",
            Self::Clipe => "Salvar os últimos 30 segundos",
        }
    }
}

/// Uma combinação, com a tecla pelo nome que a interface dá a ela.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Tecla {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub tecla: String,
}

pub type Teclas = BTreeMap<Acao, Tecla>;

/// Ctrl+Shift com as teclas de função: não digitam nada em teclado nenhum. No
/// brasileiro, Ctrl+Alt é o AltGr.
pub fn padrao() -> Teclas {
    TODAS.into_iter().zip(9..).map(|(a, n)| (a, Tecla { ctrl: true, alt: false, shift: true, tecla: format!("F{n}") })).collect()
}

impl Tecla {
    /// Uma letra sozinha tiraria dela o uso em todos os outros programas.
    pub fn serve(&self) -> bool {
        let funcao = self.tecla.strip_prefix('F').is_some_and(|n| n.parse::<u32>().is_ok());
        codigo(&self.tecla).is_some() && (self.ctrl || self.alt || funcao)
    }

    fn partes(&self) -> Vec<&str> {
        [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift")].into_iter().filter(|x| x.0).map(|x| x.1).chain([self.tecla.as_str()]).collect()
    }

    pub fn texto(&self) -> String {
        self.partes().join("+")
    }
}

/// Código da tecla no Windows; também diz quais aceitamos.
fn codigo(nome: &str) -> Option<u32> {
    let mut c = nome.chars();
    if let (Some(l), None) = (c.next(), c.next()) {
        return l.is_ascii_alphanumeric().then(|| l.to_ascii_uppercase() as u32);
    }
    if let Some(n) = nome.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        // A F12 sozinha é do depurador do Windows, mas com Ctrl ou Shift vale.
        return (1..=24).contains(&n).then(|| 0x6f + n);
    }
    Some(match nome {
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "End" => 0x23,
        "Home" => 0x24,
        "Insert" => 0x2d,
        "Delete" => 0x2e,
        _ => return None,
    })
}

static DESTINO: Mutex<Option<Sender<Evento>>> = Mutex::new(None);

pub fn entregar_a(tx: Sender<Evento>) {
    *DESTINO.lock().unwrap() = Some(tx);
}

/// Falso se não há sala aberta para obedecer.
pub fn agir(a: Acao) -> bool {
    crate::anotar!("atalho: {}", a.palavra());
    DESTINO.lock().unwrap().as_ref().is_some_and(|t| t.send(Evento::Atalho(a)).is_ok())
}

/// Linha para a configuração do Hyprland.
#[cfg_attr(windows, allow(dead_code))]
pub fn para_o_hyprland(a: Acao, t: &Tecla, app: &str, lua: bool) -> String {
    let partes: Vec<String> = t.partes().iter().map(|p| p.to_uppercase()).collect();
    let (tecla, mods) = partes.split_last().unwrap();
    // O nome das duas no xkb.
    let tecla = match tecla.as_str() {
        "PAGEUP" => "Prior",
        "PAGEDOWN" => "Next",
        t => t,
    };
    if lua {
        let combinacao = mods.iter().map(String::as_str).chain([tecla]).collect::<Vec<_>>().join(" + ");
        let comando = format!("'{}' --atalho {}", app.replace('\'', "'\\''"), a.palavra()).replace('\\', "\\\\").replace('"', "\\\"");
        format!("hl.bind(\"{combinacao}\", hl.dsp.exec_cmd(\"{comando}\"))")
    } else {
        format!("bind = {}, {tecla}, exec, '{}' --atalho {}", mods.join(" "), app.replace('\'', "'\\''").replace('#', "##"), a.palavra())
    }
}

#[cfg(windows)]
pub use reserva::{ocupadas, reservar};

#[cfg(windows)]
mod reserva {
    use super::*;
    use windows::Win32::UI::{
        Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT},
        WindowsAndMessaging::{MsgWaitForMultipleObjects, PeekMessageW, MSG, PM_REMOVE, QS_ALLINPUT, WM_HOTKEY},
    };

    static QUERO: Mutex<Option<Teclas>> = Mutex::new(None);
    static OCUPADAS: Mutex<Vec<Acao>> = Mutex::new(vec![]);

    /// Teclas que outro programa já tinha reservado.
    pub fn ocupadas() -> Vec<Acao> {
        OCUPADAS.lock().unwrap().clone()
    }

    /// Troca o que está reservado; vazio solta tudo.
    pub fn reservar(t: Teclas) {
        static FIO: std::sync::Once = std::sync::Once::new();
        *QUERO.lock().unwrap() = Some(t);
        FIO.call_once(|| {
            let _ = std::thread::Builder::new().name("atalhos".into()).spawn(ouvir);
        });
    }

    /// As teclas pertencem à thread que as reservou, e é ela que recebe o aviso.
    fn ouvir() {
        let mut atuais: Vec<i32> = vec![];
        loop {
            if let Some(t) = QUERO.lock().unwrap().take() {
                atuais.drain(..).for_each(|id| drop(unsafe { UnregisterHotKey(None, id) }));
                let mut falhas = vec![];
                for (a, t) in t.iter().filter(|(_, t)| t.serve()) {
                    let mut m: HOT_KEY_MODIFIERS = MOD_NOREPEAT;
                    [(t.ctrl, MOD_CONTROL), (t.alt, MOD_ALT), (t.shift, MOD_SHIFT)].into_iter().filter(|x| x.0).for_each(|x| m |= x.1);
                    let id = *a as i32 + 1;
                    match unsafe { RegisterHotKey(None, id, m, codigo(&t.tecla).unwrap_or(0)) } {
                        Ok(()) => atuais.push(id),
                        Err(e) => {
                            crate::anotar!("atalho {} ocupado: {e}", t.texto());
                            falhas.push(*a);
                        }
                    }
                }
                *OCUPADAS.lock().unwrap() = falhas;
            }
            unsafe {
                MsgWaitForMultipleObjects(None, false, 200, QS_ALLINPUT);
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_HOTKEY {
                        if let Some(a) = TODAS.get((m.wParam.0 as usize).wrapping_sub(1)) {
                            agir(*a);
                        }
                    }
                }
            }
        }
    }

    #[cfg(test)]
    mod testes {
        use super::*;
        use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY};

        #[test]
        fn tecla_apertada_em_qualquer_lugar_chega_a_sala() {
            let (tx, rx) = std::sync::mpsc::channel();
            entregar_a(tx);
            reservar(padrao());
            std::thread::sleep(std::time::Duration::from_millis(600));
            assert!(ocupadas().is_empty(), "{:?}", ocupadas());
            // Ctrl, Shift e F10.
            let t = |vk: u16, f: KEYBD_EVENT_FLAGS| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), dwFlags: f, ..Default::default() } } };
            let v: Vec<INPUT> = [0x11, 0x10, 0x79].map(|k| t(k, KEYBD_EVENT_FLAGS(0))).into_iter().chain([0x79, 0x10, 0x11].map(|k| t(k, KEYEVENTF_KEYUP))).collect();
            assert_eq!(unsafe { SendInput(&v, size_of::<INPUT>() as i32) }, 6);
            assert!(matches!(rx.recv_timeout(std::time::Duration::from_secs(3)), Ok(Evento::Atalho(Acao::Pausar))));
            reservar(Teclas::new());
            std::thread::sleep(std::time::Duration::from_millis(500));
            unsafe { SendInput(&v, size_of::<INPUT>() as i32) };
            assert!(rx.recv_timeout(std::time::Duration::from_millis(700)).is_err(), "desligados, a tecla volta a ser de todos");
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_aceita_combinacao_que_nao_atrapalha() {
        let t = |ctrl, tecla: &str| Tecla { ctrl, alt: false, shift: false, tecla: tecla.into() };
        assert!(t(true, "K").serve() && t(false, "F9").serve() && t(true, "PageUp").serve());
        assert!(!t(false, "K").serve() && !t(true, "Enter").serve() && !t(true, "F99").serve() && !t(true, "").serve());
        assert!(padrao().len() == 4 && padrao().values().all(Tecla::serve));
        assert_eq!(padrao()[&Acao::Clipe].texto(), "Ctrl+Shift+F12");
        assert_eq!((codigo("F9"), codigo("a"), codigo("7")), (Some(0x78), Some(0x41), Some(0x37)));
    }

    #[test]
    fn linha_do_hyprland_nos_dois_formatos() {
        let t = &padrao()[&Acao::Pausar];
        assert_eq!(para_o_hyprland(Acao::Pausar, t, "/a b/c", false), "bind = CTRL SHIFT, F10, exec, '/a b/c' --atalho pausar");
        assert_eq!(para_o_hyprland(Acao::Pausar, t, "/a b/c", true), "hl.bind(\"CTRL + SHIFT + F10\", hl.dsp.exec_cmd(\"'/a b/c' --atalho pausar\"))");
    }
}
