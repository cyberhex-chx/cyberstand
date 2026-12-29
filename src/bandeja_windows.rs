use super::{icone, Agir, Estado, Ler, Pedido};
use anyhow::Result;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MsgWaitForMultipleObjects, PeekMessageW, TranslateMessage, MSG, PM_REMOVE, QS_ALLINPUT};

struct Icone {
    bandeja: TrayIcon,
    texto: MenuItem,
    pausar: MenuItem,
    microfone: MenuItem,
    clipe: MenuItem,
    parar: MenuItem,
}

impl Icone {
    fn novo(e: &Estado) -> Result<Self> {
        let texto = MenuItem::new(e.texto(), false, None);
        let parar = MenuItem::with_id("parar", "Parar de transmitir", e.no_ar.is_some(), None);
        let pausar = MenuItem::with_id("pausar", e.pausar(), e.no_ar.is_some(), None);
        let microfone = MenuItem::with_id("microfone", e.mic(), e.microfone.is_some(), None);
        let clipe = MenuItem::with_id("clipe", "Salvar os últimos 30 segundos", e.no_ar.is_some(), None);
        let menu = Menu::with_items(&[
            &texto,
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id("abrir", "Abrir", true, None),
            &pausar,
            &microfone,
            &clipe,
            &parar,
            &MenuItem::with_id("sair", "Sair", true, None),
        ])?;
        let bandeja = TrayIconBuilder::new().with_menu(Box::new(menu)).with_menu_on_left_click(false).with_icon(desenho(e)?).with_tooltip(dica(e)).build()?;
        Ok(Self { bandeja, texto, pausar, microfone, clipe, parar })
    }

    fn mudar(&self, e: &Estado) -> Result<()> {
        // No menu, um & sozinho viraria sublinhado.
        self.texto.set_text(e.texto().replace('&', "&&"));
        self.pausar.set_text(e.pausar());
        self.pausar.set_enabled(e.no_ar.is_some());
        self.microfone.set_text(e.mic());
        self.microfone.set_enabled(e.microfone.is_some());
        self.clipe.set_enabled(e.no_ar.is_some());
        self.parar.set_enabled(e.no_ar.is_some());
        self.bandeja.set_icon(Some(desenho(e)?))?;
        self.bandeja.set_tooltip(Some(dica(e)))?;
        Ok(())
    }
}

fn desenho(e: &Estado) -> Result<Icon> {
    Ok(Icon::from_rgba(icone(32, e.no_ar.is_some()), 32, 32)?)
}

fn dica(e: &Estado) -> String {
    format!("cyberstand.\n{}", e.texto())
}

/// Os cliques chegam como mensagens à thread que criou o ícone.
fn mensagens(espera: Duration) {
    unsafe {
        MsgWaitForMultipleObjects(None, false, espera.as_millis() as u32, QS_ALLINPUT);
        let mut m = MSG::default();
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

pub fn rodar(ler: &Ler, agir: Agir, parar: &AtomicBool) -> Result<()> {
    let mut atual = ler();
    let mut tentativas = 0;
    let icone = loop {
        match Icone::novo(&atual) {
            Ok(i) => break i,
            // Logo depois de ligar o computador a barra ainda pode não existir.
            Err(e) if tentativas >= 60 => return Err(e),
            Err(_) => tentativas += 1,
        }
        for _ in 0..8 {
            if parar.load(Ordering::Relaxed) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    };
    while !parar.load(Ordering::Relaxed) {
        mensagens(Duration::from_millis(250));
        while let Ok(e) = MenuEvent::receiver().try_recv() {
            match e.id.0.as_str() {
                "abrir" => agir(Pedido::Abrir),
                "pausar" => agir(Pedido::Pausar),
                "microfone" => agir(Pedido::Microfone),
                "clipe" => agir(Pedido::Clipe),
                "parar" => agir(Pedido::Parar),
                "sair" => agir(Pedido::Sair),
                _ => {}
            }
        }
        while let Ok(e) = TrayIconEvent::receiver().try_recv() {
            if matches!(e, TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }) {
                agir(Pedido::Abrir);
            }
        }
        let novo = ler();
        if novo != atual {
            icone.mudar(&novo)?;
            atual = novo;
        }
    }
    Ok(())
}

/// O clique na bandeja já dá ao app o direito de vir para a frente.
pub fn trazer_para_frente() {}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn icone_entra_na_bandeja_e_muda() {
        let i = Icone::novo(&Estado::default()).unwrap();
        mensagens(Duration::from_millis(300));
        assert!(i.bandeja.rect().is_some(), "o Windows não conhece o ícone");
        assert!(!i.parar.is_enabled());
        i.mudar(&Estado { no_ar: Some("Dungeons & Dragons".into()), assistindo: 1, microfone: Some(true), ..Default::default() }).unwrap();
        assert!(i.pausar.is_enabled() && i.microfone.text().contains("Reativar"));
        assert!(i.parar.is_enabled() && i.texto.text().contains("1 pessoa"));
    }
}
