use super::{icone, Agir, Estado, Ler, Pedido};
use anyhow::Result;
use ksni::{blocking::TrayMethods, menu::StandardItem, Icon, MenuItem, ToolTip, Tray};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

struct Icone {
    estado: Estado,
    agir: Agir,
}

impl Tray for Icone {
    fn id(&self) -> String {
        "cyberstand".into()
    }
    fn title(&self) -> String {
        "cyberspace.".into()
    }
    fn icon_pixmap(&self) -> Vec<Icon> {
        [32, 64]
            .into_iter()
            .map(|l| {
                let mut data = icone(l, self.estado.no_ar.is_some());
                // O protocolo pede ARGB.
                data.chunks_exact_mut(4).for_each(|p| p.rotate_right(1));
                Icon { width: l as i32, height: l as i32, data }
            })
            .collect()
    }
    fn tool_tip(&self) -> ToolTip {
        ToolTip { title: "cyberspace.".into(), description: self.estado.texto(), ..Default::default() }
    }
    fn activate(&mut self, _x: i32, _y: i32, _token: Option<String>) {
        (self.agir)(Pedido::Abrir);
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let item = |label: &str, enabled, p| StandardItem { label: label.into(), enabled, activate: Box::new(move |t: &mut Self, _| (t.agir)(p)), ..Default::default() }.into();
        vec![
            StandardItem { label: self.estado.texto(), enabled: false, ..Default::default() }.into(),
            MenuItem::Separator,
            item("Abrir", true, Pedido::Abrir),
            item(self.estado.pausar(), self.estado.no_ar.is_some(), Pedido::Pausar),
            item(self.estado.mic(), self.estado.microfone.is_some(), Pedido::Microfone),
            item("Clipar últimos 30 segundos", self.estado.clipa, Pedido::Clipe),
            item("Parar de transmitir", self.estado.no_ar.is_some(), Pedido::Parar),
            item("Sair", true, Pedido::Sair),
        ]
    }
}

pub fn rodar(ler: &Ler, agir: Agir, parar: &AtomicBool) -> Result<()> {
    let mut atual = ler();
    // A barra pode abrir depois do app, no começo da sessão.
    let t = Icone { estado: atual.clone(), agir }.assume_sni_available(true).spawn()?;
    while !parar.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(250));
        let novo = ler();
        if novo != atual {
            atual = novo.clone();
            t.update(|i| i.estado = novo);
        }
    }
    t.shutdown().wait();
    Ok(())
}

/// No Wayland um programa não pode se colocar na frente; o Hyprland aceita pedidos.
pub fn trazer_para_frente(titulo: &str) {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
        return;
    }
    let titulo = titulo.to_string();
    std::thread::spawn(move || {
        // Pelo endereço: o processo tem mais de uma janela, e o título delas traz texto
        // de outra pessoa, que não pode ir num pedido.
        let Some(e) = crate::plataforma::nossa_janela(&titulo) else { return };
        let janela = format!("address:{e:#x}");
        let pedir = |a: &[&str]| std::process::Command::new("hyprctl").arg("dispatch").args(a).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "ok");
        // Quem configura em Lua usa a primeira forma.
        let _ = pedir(&[&format!("hl.dsp.focus({{ window = \"{janela}\" }})")]) || pedir(&["focuswindow", &janela]);
    });
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::{
        process::Command,
        sync::{Arc, Mutex},
        time::Instant,
    };

    /// Num barramento só do teste, para não aparecer na barra de ninguém.
    #[test]
    fn bandeja_responde_ao_sistema() {
        let r = Command::new("dbus-run-session")
            .arg("--")
            .arg(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "bandeja::sistema::testes::dentro_do_barramento", "--nocapture"])
            .env("BANDEJA_NO_TESTE", "1")
            .output()
            .expect("falta o dbus-run-session");
        assert!(r.status.success() && String::from_utf8_lossy(&r.stdout).contains("1 passed"), "{}{}", String::from_utf8_lossy(&r.stdout), String::from_utf8_lossy(&r.stderr));
    }

    #[test]
    #[ignore = "chamado por bandeja_responde_ao_sistema"]
    fn dentro_do_barramento() {
        if std::env::var_os("BANDEJA_NO_TESTE").is_none() {
            return;
        }
        let estado = Arc::new(Mutex::new(Estado::default()));
        let pedidos = Arc::new(Mutex::new(vec![]));
        let fim = Arc::new(AtomicBool::new(false));
        let (e, p, f) = (estado.clone(), pedidos.clone(), fim.clone());
        let fio = std::thread::spawn(move || {
            let ler: Ler = Box::new(move || e.lock().unwrap().clone());
            rodar(&ler, Arc::new(move |x| p.lock().unwrap().push(x)), &f).unwrap();
        });
        let nome = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
        let chamar = |caminho: &str, metodo: &str, args: &[&str]| {
            let r = Command::new("gdbus").args(["call", "--session", "--dest", &nome, "--object-path", caminho, "--method", metodo]).args(args).output().unwrap();
            String::from_utf8_lossy(&r.stdout).to_string()
        };
        let espera = |oque: &str, f: &dyn Fn() -> bool| {
            let t = Instant::now();
            while !f() {
                assert!(t.elapsed() < Duration::from_secs(10), "{oque}");
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        let item = "/StatusNotifierItem";
        let prop = |n: &str| chamar(item, "org.freedesktop.DBus.Properties.Get", &["org.kde.StatusNotifierItem", n]);
        espera("aparecer", &|| prop("ToolTip").contains("não está transmitindo"));
        let parado = prop("IconPixmap");
        *estado.lock().unwrap() = Estado { no_ar: Some("Elden Ring".into()), assistindo: 2, microfone: Some(false), ..Default::default() };
        espera("avisar que está no ar", &|| prop("ToolTip").contains("Transmitindo Elden Ring, 2 pessoas"));
        assert!(parado.len() > 1000 && prop("IconPixmap") != parado, "o desenho precisa mudar");
        chamar(item, "org.kde.StatusNotifierItem.Activate", &["0", "0"]);
        // O menu, item por item, como a barra o clica.
        let menu = chamar("/MenuBar", "com.canonical.dbusmenu.GetLayout", &["0", "--", "-1", "[]"]);
        assert!(menu.contains("Parar de transmitir") && menu.contains("Sair") && menu.contains("Pausar") && menu.contains("Silenciar"), "{menu}");
        for id in 1..=9 {
            chamar("/MenuBar", "com.canonical.dbusmenu.Event", &[&id.to_string(), "clicked", "<0>", "0"]);
        }
        espera("os pedidos", &|| *pedidos.lock().unwrap() == [Pedido::Abrir, Pedido::Abrir, Pedido::Pausar, Pedido::Microfone, Pedido::Clipe, Pedido::Parar, Pedido::Sair]);
        fim.store(true, Ordering::Relaxed);
        fio.join().unwrap();
        assert!(prop("ToolTip").is_empty(), "o ícone precisa sumir");
    }
}
