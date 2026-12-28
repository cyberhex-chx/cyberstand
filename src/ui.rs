use crate::{
    config::{novo_segredo, Config},
    plataforma::{self, Janela, Qualidade},
    sala::{Evento, Painel, Sala},
};
use anyhow::{anyhow, Result};
use eframe::egui::{self, Color32, CornerRadius, Frame, Margin, RichText, Sense, Stroke};
use std::{
    sync::{mpsc::Sender, Arc, Mutex},
    time::{Duration, Instant},
};

const NOITE: Color32 = Color32::from_rgb(0x10, 0x23, 0x1f);
const GRADE: Color32 = Color32::from_rgb(0x1d, 0x3a, 0x33);
const GRADE_CLARA: Color32 = Color32::from_rgb(0x29, 0x4d, 0x44);
const GIZ: Color32 = Color32::from_rgb(0xe9, 0xef, 0xe4);
const APAGADO: Color32 = Color32::from_rgb(0x8a, 0xa6, 0x9b);
const CAMISA: Color32 = Color32::from_rgb(0xff, 0x6b, 0x3d);
const PLACAR: Color32 = Color32::from_rgb(0xff, 0xd2, 0x4a);

type Lista = Arc<Mutex<Result<Vec<Janela>, String>>>;

struct App {
    cfg: Config,
    porta: u16,
    tx: Sender<Evento>,
    painel: Arc<Mutex<Painel>>,
    janelas: Lista,
    copiado: Option<Instant>,
    trocar_link: bool,
    _sala: Option<Sala>,
}

pub fn abrir(cfg: Config, porta: u16) -> Result<()> {
    let sala = Sala::abrir(cfg.clone())?;
    let janelas: Lista = Arc::new(Mutex::new(Ok(vec![])));
    let l = janelas.clone();
    std::thread::spawn(move || loop {
        let r = plataforma::listar().map_err(|e| format!("{e:#}"));
        *l.lock().unwrap() = r;
        std::thread::sleep(Duration::from_secs(2));
    });
    let app = App {
        cfg,
        porta,
        tx: sala.tx.clone(),
        painel: sala.painel.clone(),
        janelas,
        copiado: None,
        trocar_link: false,
        _sala: Some(sala),
    };
    let opcoes = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([560.0, 720.0]).with_min_inner_size([420.0, 480.0]).with_app_id("arquibancada"),
        ..Default::default()
    };
    eframe::run_native(
        "Arquibancada",
        opcoes,
        Box::new(|cc| {
            vestir(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow!("interface: {e}"))
}

fn vestir(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = NOITE;
    v.window_fill = GRADE;
    v.extreme_bg_color = GRADE;
    v.override_text_color = Some(GIZ);
    v.selection.bg_fill = CAMISA;
    v.selection.stroke = Stroke::new(1.0, NOITE);
    let canto = CornerRadius::same(6);
    for (w, cor) in [(&mut v.widgets.inactive, GRADE), (&mut v.widgets.hovered, GRADE_CLARA), (&mut v.widgets.active, GRADE_CLARA), (&mut v.widgets.open, GRADE_CLARA)] {
        w.bg_fill = cor;
        w.weak_bg_fill = cor;
        w.corner_radius = canto;
        w.bg_stroke = Stroke::NONE;
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, APAGADO);
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 7.0);
        s.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(15.0));
        s.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(15.0));
        s.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(12.5));
    });
}

fn principal(t: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(t).color(NOITE).strong()).fill(CAMISA)
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.desenhar(ui);
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }
}

impl App {
    fn qualidade(&self) -> Qualidade {
        Qualidade { altura_max: self.cfg.altura_max, fps: self.cfg.fps, kbps: self.cfg.kbps }
    }

    fn salvar(&self) {
        if let Err(e) = self.cfg.salvar() {
            self.painel.lock().unwrap().aviso = Some(format!("não consegui salvar os ajustes: {e}"));
        }
    }

    fn desenhar(&mut self, ui: &mut egui::Ui) {
        let p = self.painel.lock().unwrap().clone();
        Frame::new().fill(NOITE).inner_margin(Margin::same(20)).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                self.placar(ui, &p);
                if let Some(a) = &p.aviso {
                    ui.label(RichText::new(a).color(PLACAR));
                }
                ui.add_space(6.0);
                self.convite(ui, &p);
                ui.add_space(10.0);
                self.escolha(ui, &p);
                ui.add_space(10.0);
                self.ajustes(ui, &p);
            });
        });
    }

    fn placar(&mut self, ui: &mut egui::Ui, p: &Painel) {
        let Some(j) = &p.no_ar else {
            ui.label(RichText::new("O que vamos assistir?").size(28.0).strong());
            return;
        };
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(principal("Parar")).clicked() {
                    let _ = self.tx.send(Evento::Parar);
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(&j.app).size(28.0).strong()).truncate());
                });
            });
        });
        let som = if p.com_audio { "com o som do app" } else { "sem som" };
        ui.label(RichText::new(format!("No ar {som} · {:.0} fps · {:.1} Mbps por pessoa", p.fps, p.kbps as f32 / 1000.0)).color(APAGADO));
    }

    fn convite(&mut self, ui: &mut egui::Ui, p: &Painel) {
        Frame::new().fill(GRADE).corner_radius(8).inner_margin(Margin::same(14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let recente = self.copiado.is_some_and(|t| t.elapsed() < Duration::from_secs(2));
            ui.horizontal(|ui| {
                if ui.add(principal(if recente { "Link copiado" } else { "Copiar link da sala" })).clicked() {
                    ui.ctx().copy_text(self.cfg.link(self.porta));
                    self.copiado = Some(Instant::now());
                }
                let (cor, t) = if p.sinal_ok { (APAGADO, "sala aberta") } else { (PLACAR, "conectando a sala…") };
                ui.label(RichText::new(t).color(cor));
            });
            if self.cfg.pagina.trim() == "local" {
                ui.label(RichText::new("Com a página \"local\", o link só abre neste computador. Apague o endereço em Ajustes para convidar amigos.").color(PLACAR).small());
            }
            // A fileira de lugares: ocupados à esquerda, livres à direita.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for i in 0..self.cfg.max_espectadores {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(24.0, 18.0), Sense::hover());
                    let cor = match p.pessoas.get(i) {
                        Some(x) if x.assistindo => CAMISA,
                        Some(_) => PLACAR,
                        None => GRADE_CLARA,
                    };
                    ui.painter().rect_filled(r, CornerRadius { nw: 5, ne: 5, sw: 2, se: 2 }, cor);
                }
            });
            if p.pessoas.is_empty() {
                ui.label(RichText::new("Ninguém chegou ainda.").color(APAGADO).small());
            }
            for x in &p.pessoas {
                ui.horizontal(|ui| {
                    ui.label(&x.nome);
                    let t = if x.assistindo {
                        format!("{:.0} ms · {:.1}% de perda", x.medicao.rtt_ms, x.medicao.perda * 100.0)
                    } else if p.no_ar.is_some() {
                        "conectando".into()
                    } else {
                        "esperando começar".into()
                    };
                    ui.label(RichText::new(t).color(APAGADO).small());
                });
            }
        });
    }

    fn escolha(&mut self, ui: &mut egui::Ui, p: &Painel) {
        ui.label(RichText::new(if p.no_ar.is_some() { "Trocar para" } else { "Escolha uma janela" }).size(17.0).strong());
        let lista = self.janelas.lock().unwrap().clone();
        let janelas = match lista {
            Ok(v) => v,
            Err(e) => {
                ui.label(RichText::new(format!("Não consegui listar as janelas: {e}")).color(PLACAR));
                return;
            }
        };
        if janelas.is_empty() {
            ui.label(RichText::new("Nenhuma janela aberta. Abra o jogo e ele aparece aqui.").color(APAGADO));
        }
        for j in &janelas {
            let atual = p.no_ar.as_ref().is_some_and(|a| a.id == j.id);
            let r = Frame::new()
                .fill(if atual { GRADE_CLARA } else { GRADE })
                .corner_radius(6)
                .inner_margin(Margin::symmetric(14, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(egui::Label::new(RichText::new(&j.titulo).strong()).truncate().selectable(false));
                    ui.add(egui::Label::new(RichText::new(&j.app).color(APAGADO).small()).truncate().selectable(false));
                })
                .response
                .interact(Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &j.titulo));
            if r.hovered() || r.has_focus() || atual {
                ui.painter().rect_stroke(r.rect, 6, Stroke::new(1.5, if atual { CAMISA } else { APAGADO }), egui::StrokeKind::Inside);
            }
            if r.clicked() && !atual {
                let _ = self.tx.send(Evento::Transmitir(j.clone(), self.qualidade()));
            }
        }
    }

    fn ajustes(&mut self, ui: &mut egui::Ui, p: &Painel) {
        let antes = self.qualidade();
        ui.horizontal_wrapped(|ui| {
            let nome = ui.label(RichText::new("Resolução").color(APAGADO)).id;
            let c = egui::ComboBox::from_id_salt("altura").width(64.0).selected_text(format!("{}p", self.cfg.altura_max)).show_ui(ui, |ui| {
                for a in [720, 1080, 1440, 2160] {
                    ui.selectable_value(&mut self.cfg.altura_max, a, format!("{a}p"));
                }
            });
            c.response.labelled_by(nome);
            let nome = ui.label(RichText::new("Quadros").color(APAGADO)).id;
            let c = egui::ComboBox::from_id_salt("fps").width(64.0).selected_text(format!("{} fps", self.cfg.fps)).show_ui(ui, |ui| {
                for f in [30, 60, 120] {
                    ui.selectable_value(&mut self.cfg.fps, f, format!("{f} fps"));
                }
            });
            c.response.labelled_by(nome);
            let nome = ui.label(RichText::new("Qualidade").color(APAGADO)).id;
            let c = egui::ComboBox::from_id_salt("kbps").width(74.0).selected_text(format!("{} Mbps", self.cfg.kbps / 1000)).show_ui(ui, |ui| {
                for m in [3, 5, 8, 10, 15, 20, 30] {
                    ui.selectable_value(&mut self.cfg.kbps, m * 1000, format!("{m} Mbps"));
                }
            });
            c.response.labelled_by(nome);
        });
        let n = p.pessoas.len().max(1) as u32;
        ui.label(RichText::new(format!("Com {n} assistindo, usa até {} Mbps do seu upload.", n * self.cfg.kbps / 1000)).color(APAGADO).small());
        if self.qualidade() != antes {
            self.salvar();
            if let Some(j) = &p.no_ar {
                let _ = self.tx.send(Evento::Transmitir(j.clone(), self.qualidade()));
            }
        }
        ui.collapsing("Ajustes", |ui| {
            let nome = ui.label("Endereço da página publicada").id;
            let r = ui.add(egui::TextEdit::singleline(&mut self.cfg.pagina).hint_text(crate::config::PAGINA).desired_width(f32::INFINITY));
            if r.labelled_by(nome).lost_focus() {
                self.salvar();
            }
            ui.horizontal(|ui| {
                if ui.button("Transmissão de teste").on_hover_text("Envia uma imagem animada e um tom baixo, sem capturar nada").clicked() {
                    let _ = self.tx.send(Evento::Transmitir(Janela::de_teste(), self.qualidade()));
                }
                if !self.trocar_link {
                    self.trocar_link = ui.button("Trocar o link da sala").clicked();
                } else if ui.add(principal("Trocar e desconectar todos")).clicked() {
                    self.trocar_link = false;
                    self.cfg.segredo = novo_segredo();
                    self.salvar();
                    let _ = self.tx.send(Evento::NovoLink(self.cfg.clone()));
                } else if ui.button("Cancelar").clicked() {
                    self.trocar_link = false;
                }
            });
        });
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::{espectador::Medicao, sala::Pessoa};
    use egui_kittest::{kittest::Queryable, Harness};

    fn app(painel: Painel) -> (App, std::sync::mpsc::Receiver<Evento>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let j = |i: &str, t: &str, a: &str| Janela { id: i.into(), titulo: t.into(), app: a.into(), pid: 1 };
        let app = App {
            cfg: Config { segredo: "x".into(), ..Default::default() },
            porta: 1,
            tx,
            painel: Arc::new(Mutex::new(painel)),
            janelas: Arc::new(Mutex::new(Ok(vec![j("1", "Team Fortress 2", "gamescope"), j("2", "Elden Ring", "steam_app_1245620")]))),
            copiado: None,
            trocar_link: false,
            _sala: None,
        };
        (app, rx)
    }

    #[test]
    fn um_clique_transmite_a_janela() {
        let (a, rx) = app(Painel::default());
        let mut h = Harness::builder().with_size([560.0, 720.0]).build_ui_state(|ui, a: &mut App| a.desenhar(ui), a);
        vestir(&h.ctx);
        h.run();
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Elden Ring").click();
        h.run();
        assert!(matches!(rx.try_recv(), Ok(Evento::Transmitir(j, _)) if j.id == "2"));
    }

    #[test]
    fn botao_copia_o_link() {
        let (a, _rx) = app(Painel::default());
        let link = a.cfg.link(1);
        let mut h = Harness::builder().with_size([560.0, 720.0]).build_ui_state(|ui, a: &mut App| a.desenhar(ui), a);
        vestir(&h.ctx);
        h.run();
        h.get_by_label("Copiar link da sala").click();
        let mut copiou = false;
        for _ in 0..4 {
            h.step();
            copiou |= h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(t) if *t == link));
        }
        assert!(copiou);
    }

    /// Gera imagens da interface sem abrir janela: ARQ_IMAGENS=/pasta cargo test
    #[test]
    fn imagens() {
        let Some(pasta) = std::env::var_os("ARQ_IMAGENS") else { return };
        let pes = |n: &str, a| Pessoa { nome: n.into(), assistindo: a, medicao: Medicao { perda: 0.002, rtt_ms: 24.0 } };
        let ao_vivo = Painel {
            no_ar: Some(Janela { id: "1".into(), titulo: "Team Fortress 2".into(), app: "gamescope".into(), pid: 1 }),
            com_audio: true,
            pessoas: vec![pes("Bia", true), pes("Caio", true), pes("Duda", false)],
            kbps: 10_000,
            fps: 60.0,
            sinal_ok: true,
            aviso: None,
        };
        for (nome, p) in [("parado", Painel::default()), ("ao-vivo", ao_vivo)] {
            let (a, _rx) = app(p);
            let mut h = Harness::builder().with_size([560.0, 720.0]).wgpu().build_ui_state(|ui, a: &mut App| a.desenhar(ui), a);
            vestir(&h.ctx);
            h.run();
            h.render().unwrap().save(std::path::Path::new(&pasta).join(format!("{nome}.png"))).unwrap();
        }
    }
}
