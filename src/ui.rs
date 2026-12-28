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

// Tirada do logotipo da cyberhex: roxo do chapéu, cinzas da barba, contorno branco.
const PRETO: Color32 = Color32::from_rgb(0x0a, 0x08, 0x0d);
const CARVAO: Color32 = Color32::from_rgb(0x17, 0x14, 0x1c);
const GRAFITE: Color32 = Color32::from_rgb(0x2b, 0x26, 0x33);
const CINZA: Color32 = Color32::from_rgb(0xaa, 0xa4, 0xb3);
const BRANCO: Color32 = Color32::from_rgb(0xf5, 0xf3, 0xf7);
const ROXO: Color32 = Color32::from_rgb(0x70, 0x20, 0x90);
const ROXO_VIVO: Color32 = Color32::from_rgb(0x86, 0x30, 0xaa);
const LILAS: Color32 = Color32::from_rgb(0xc1, 0x8a, 0xe0);

const FORTE: &str = "forte";

type Lista = Arc<Mutex<Result<Vec<Janela>, String>>>;

struct App {
    cfg: Config,
    porta: u16,
    tx: Sender<Evento>,
    painel: Arc<Mutex<Painel>>,
    janelas: Lista,
    copiado: Option<Instant>,
    mago: Option<egui::TextureHandle>,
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
        mago: None,
        trocar_link: false,
        _sala: Some(sala),
    };
    let icone = eframe::icon_data::from_png_bytes(include_bytes!("../linux/cyberstand.png")).unwrap_or_default();
    let opcoes = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([560.0, 720.0]).with_min_inner_size([420.0, 480.0]).with_app_id("cyberstand").with_icon(icone),
        ..Default::default()
    };
    eframe::run_native(
        "cyberstand.",
        opcoes,
        Box::new(|cc| {
            vestir(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow!("interface: {e}"))
}

fn forte(t: impl Into<String>, tamanho: f32) -> RichText {
    RichText::new(t).font(egui::FontId::new(tamanho, egui::FontFamily::Name(FORTE.into())))
}

fn vestir(ctx: &egui::Context) {
    let mut fontes = egui::FontDefinitions::default();
    let texto: &[u8] = include_bytes!("../marca/fontes/Saira-Texto.ttf");
    let titulo: &[u8] = include_bytes!("../marca/fontes/Saira-Forte.ttf");
    fontes.font_data.insert("texto".into(), Arc::new(egui::FontData::from_static(texto)));
    fontes.font_data.insert(FORTE.into(), Arc::new(egui::FontData::from_static(titulo)));
    let comum = fontes.families.entry(egui::FontFamily::Proportional).or_default();
    // As fontes padrão ficam de reserva para títulos de janela em outras escritas.
    let reserva = comum.clone();
    comum.insert(0, "texto".into());
    fontes.families.insert(egui::FontFamily::Name(FORTE.into()), [vec![FORTE.to_string()], reserva].concat());
    ctx.set_fonts(fontes);

    let mut v = egui::Visuals::dark();
    v.panel_fill = PRETO;
    v.window_fill = CARVAO;
    v.window_stroke = Stroke::new(1.0, GRAFITE);
    v.extreme_bg_color = PRETO;
    v.override_text_color = Some(BRANCO);
    v.selection.bg_fill = ROXO;
    v.selection.stroke = Stroke::new(1.5, LILAS);
    v.hyperlink_color = LILAS;
    for (w, cor) in [(&mut v.widgets.inactive, GRAFITE), (&mut v.widgets.hovered, GRAFITE), (&mut v.widgets.active, ROXO), (&mut v.widgets.open, GRAFITE)] {
        w.bg_fill = cor;
        w.weak_bg_fill = cor;
        w.corner_radius = CornerRadius::same(2);
        w.bg_stroke = Stroke::NONE;
        w.expansion = 0.0;
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, LILAS);
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 7.0);
        s.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(15.5));
        s.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(15.5));
        s.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(13.5));
    });
}

/// Botão principal, com o canto cortado em lâmina como a aba do chapéu.
fn principal(ui: &mut egui::Ui, t: &str) -> egui::Response {
    let texto = ui.painter().layout_no_wrap(t.into(), egui::FontId::new(15.5, egui::FontFamily::Name(FORTE.into())), Color32::WHITE);
    let (r, resp) = ui.allocate_exact_size(texto.size() + egui::vec2(34.0, 16.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t));
    let c = 10.0;
    let forma = vec![r.left_top(), r.right_top(), r.right_bottom() - egui::vec2(0.0, c), r.right_bottom() - egui::vec2(c, 0.0), r.left_bottom()];
    let cor = if resp.hovered() || resp.has_focus() { ROXO_VIVO } else { ROXO };
    let borda = if resp.has_focus() { Stroke::new(2.0, BRANCO) } else { Stroke::NONE };
    ui.painter().add(egui::Shape::convex_polygon(forma, cor, borda));
    ui.painter().galley(r.center() - texto.size() / 2.0, texto, Color32::WHITE);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Marca inclinada que representa um lugar na sala.
fn lamina(ui: &egui::Ui, r: egui::Rect, cor: Color32, borda: Color32) {
    let d = r.height() * 0.45;
    let forma = vec![r.left_top() + egui::vec2(d, 0.0), r.right_top(), r.right_bottom() - egui::vec2(d, 0.0), r.left_bottom()];
    ui.painter().add(egui::Shape::convex_polygon(forma, cor, Stroke::new(1.5, borda)));
}

/// Aviso: quadro claro sobre o fundo escuro, sem depender de cor.
fn aviso(ui: &mut egui::Ui, t: &str) {
    Frame::new().fill(GRAFITE).stroke(Stroke::new(1.5, BRANCO)).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(forte("!", 18.0));
            ui.add(egui::Label::new(t).wrap());
        });
    });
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
        Frame::new().fill(PRETO).inner_margin(Margin::same(20)).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                self.topo(ui, &p);
                ui.add_space(12.0);
                self.placar(ui, &p);
                if let Some(a) = &p.aviso {
                    aviso(ui, a);
                }
                ui.add_space(4.0);
                self.convite(ui, &p);
                ui.add_space(10.0);
                self.escolha(ui, &p);
                ui.add_space(10.0);
                self.ajustes(ui, &p);
            });
        });
    }

    fn topo(&mut self, ui: &mut egui::Ui, p: &Painel) {
        let mago = self.mago.get_or_insert_with(|| {
            let i = eframe::icon_data::from_png_bytes(include_bytes!("../marca/mago.png")).unwrap_or_default();
            let img = egui::ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba);
            ui.ctx().load_texture("mago", img, egui::TextureOptions::LINEAR)
        });
        ui.horizontal(|ui| {
            let t = mago.resolution_vec2();
            ui.add(egui::Image::new((mago.id(), t * (62.0 / t.y))).alt_text("Mago, símbolo da cyberhex."));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(8.0);
                ui.label(forte("cyberstand.", 21.0));
                ui.label(RichText::new("Um projeto da cyberhex.").color(CINZA).small());
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Cheio quando os amigos já conseguem entrar, vazado enquanto não.
                ui.label(RichText::new(if p.sinal_ok { "Sala aberta" } else { "Abrindo a sala…" }).color(CINZA));
                let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 12.0), Sense::hover());
                lamina(ui, r, if p.sinal_ok { BRANCO } else { PRETO }, if p.sinal_ok { BRANCO } else { CINZA });
            });
        });
    }

    fn placar(&mut self, ui: &mut egui::Ui, p: &Painel) {
        let Some(j) = &p.no_ar else {
            ui.label(forte("O que vamos assistir?", 29.0));
            return;
        };
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Parar").clicked() {
                    let _ = self.tx.send(Evento::Parar);
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(forte(j.nome(), 29.0)).truncate());
                });
            });
        });
        let som = match (p.com_audio, j.tela()) {
            (false, _) => "sem som",
            (_, Some(_)) => "com o som do computador, menos o Discord",
            _ => "com o som do app",
        };
        ui.label(RichText::new(format!("No ar {som}, {:.0} fps e {:.1} Mbps por pessoa", p.fps, p.kbps as f32 / 1000.0)).color(CINZA));
    }

    fn convite(&mut self, ui: &mut egui::Ui, p: &Painel) {
        Frame::new().fill(CARVAO).inner_margin(Margin::same(14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let recente = self.copiado.is_some_and(|t| t.elapsed() < Duration::from_secs(2));
            if principal(ui, if recente { "Link copiado" } else { "Copiar link da sala" }).clicked() {
                ui.ctx().copy_text(self.cfg.link(self.porta));
                self.copiado = Some(Instant::now());
            }
            if self.cfg.pagina.trim() == "local" {
                aviso(ui, "Com a página \"local\", o link só abre neste computador. Apague o endereço em Ajustes para convidar amigos.");
            }
            // Lugares: cheio assiste, vazado está chegando, apagado está livre.
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                for i in 0..self.cfg.max_espectadores {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(26.0, 16.0), Sense::hover());
                    match p.pessoas.get(i) {
                        Some(x) if x.assistindo => lamina(ui, r, BRANCO, BRANCO),
                        Some(_) => lamina(ui, r, CARVAO, LILAS),
                        None => lamina(ui, r, GRAFITE, GRAFITE),
                    }
                }
            });
            if p.pessoas.is_empty() {
                ui.label(RichText::new("Ninguém chegou ainda.").color(CINZA).small());
            }
            for x in &p.pessoas {
                ui.horizontal(|ui| {
                    ui.label(&x.nome);
                    let t = if x.assistindo {
                        format!("{:.0} ms de rede, {:.1}% de perda", x.medicao.rtt_ms, x.medicao.perda * 100.0)
                    } else if p.no_ar.is_some() {
                        "conectando".into()
                    } else {
                        "esperando começar".into()
                    };
                    ui.label(RichText::new(t).color(CINZA).small());
                });
            }
        });
    }

    fn escolha(&mut self, ui: &mut egui::Ui, p: &Painel) {
        ui.label(forte(if p.no_ar.is_some() { "Trocar para" } else { "Escolha o que transmitir" }, 18.0));
        let lista = self.janelas.lock().unwrap().clone();
        let janelas = match lista {
            Ok(v) => v,
            Err(e) => {
                aviso(ui, &format!("Não consegui listar as janelas: {e}"));
                return;
            }
        };
        if janelas.iter().all(|j| j.tela().is_some()) {
            ui.label(RichText::new("Nenhuma janela aberta. Abra o jogo e ele aparece aqui.").color(CINZA));
        }
        for j in &janelas {
            let atual = p.no_ar.as_ref().is_some_and(|a| a.id == j.id);
            let r = Frame::new()
                .fill(if atual { GRAFITE } else { CARVAO })
                .corner_radius(2)
                .inner_margin(Margin::symmetric(14, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(egui::Label::new(forte(&j.titulo, 15.5)).truncate().selectable(false));
                    ui.add(egui::Label::new(RichText::new(&j.app).color(CINZA).small()).truncate().selectable(false));
                })
                .response
                .interact(Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &j.titulo));
            if r.hovered() || r.has_focus() || atual {
                ui.painter().rect_stroke(r.rect, 2, Stroke::new(1.5, if atual { LILAS } else { CINZA }), egui::StrokeKind::Inside);
            }
            if r.clicked() && !atual {
                let _ = self.tx.send(Evento::Transmitir(j.clone(), self.qualidade()));
            }
        }
    }

    fn ajustes(&mut self, ui: &mut egui::Ui, p: &Painel) {
        let antes = self.qualidade();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                let nome = ui.label(RichText::new("Resolução").color(CINZA).small()).id;
                let c = egui::ComboBox::from_id_salt("altura").width(84.0).selected_text(format!("{}p", self.cfg.altura_max)).show_ui(ui, |ui| {
                    for a in [720, 1080, 1440, 2160] {
                        ui.selectable_value(&mut self.cfg.altura_max, a, format!("{a}p"));
                    }
                });
                c.response.labelled_by(nome);
            });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                let nome = ui.label(RichText::new("Quadros").color(CINZA).small()).id;
                let c = egui::ComboBox::from_id_salt("fps").width(84.0).selected_text(format!("{} fps", self.cfg.fps)).show_ui(ui, |ui| {
                    for f in [30, 60, 120] {
                        ui.selectable_value(&mut self.cfg.fps, f, format!("{f} fps"));
                    }
                });
                c.response.labelled_by(nome);
            });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                let nome = ui.label(RichText::new("Qualidade").color(CINZA).small()).id;
                let c = egui::ComboBox::from_id_salt("kbps").width(84.0).selected_text(format!("{} Mbps", self.cfg.kbps / 1000)).show_ui(ui, |ui| {
                    for m in [3, 5, 8, 10, 15, 20, 30] {
                        ui.selectable_value(&mut self.cfg.kbps, m * 1000, format!("{m} Mbps"));
                    }
                });
                c.response.labelled_by(nome);
            });
        });
        let n = p.pessoas.len().max(1) as u32;
        ui.label(RichText::new(format!("Com {n} assistindo, usa até {} Mbps do seu upload.", n * self.cfg.kbps / 1000)).color(CINZA).small());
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
                } else if principal(ui, "Trocar e desconectar todos").clicked() {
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
            janelas: Arc::new(Mutex::new(Ok(vec![Janela::de_tela("DP-2", "Tela inteira (DP-2)".into(), 1920, 1080), j("1", "Team Fortress 2", "gamescope"), j("2", "Elden Ring", "steam_app_1245620")]))),
            copiado: None,
        mago: None,
            trocar_link: false,
            _sala: None,
        };
        (app, rx)
    }

    /// As fontes só valem no quadro seguinte ao que as instala.
    fn janela(b: egui_kittest::HarnessBuilder<App>, a: App) -> Harness<'static, App> {
        let mut vestida = false;
        b.build_ui_state(
            move |ui, a: &mut App| {
                if std::mem::replace(&mut vestida, true) {
                    a.desenhar(ui);
                } else {
                    vestir(ui.ctx());
                }
            },
            a,
        )
    }

    #[test]
    fn um_clique_transmite_a_janela() {
        let (a, rx) = app(Painel::default());
        let mut h = janela(Harness::builder().with_size([560.0, 720.0]), a);
        h.run();
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Elden Ring").click();
        h.run();
        assert!(matches!(rx.try_recv(), Ok(Evento::Transmitir(j, _)) if j.id == "2"));
    }

    #[test]
    fn botao_copia_o_link() {
        let (a, _rx) = app(Painel::default());
        let link = a.cfg.link(1);
        let mut h = janela(Harness::builder().with_size([560.0, 720.0]), a);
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
        let com_aviso = Painel { aviso: Some("falha na captura: a janela foi fechada".into()), ..Default::default() };
        for (nome, p, tam) in [
            ("parado", Painel { sinal_ok: true, ..Default::default() }, [560.0, 720.0]),
            ("ao-vivo", ao_vivo.clone(), [560.0, 720.0]),
            ("tela", Painel { no_ar: Some(Janela::de_tela("DP-2", "Tela inteira (DP-2)".into(), 1920, 1080)), ..ao_vivo.clone() }, [560.0, 720.0]),
            ("aviso", com_aviso, [560.0, 720.0]),
            ("minima", ao_vivo, [420.0, 720.0]),
        ] {
            let (a, _rx) = app(p);
            let mut h = janela(Harness::builder().with_size(tam).wgpu(), a);
            h.run();
            h.render().unwrap().save(std::path::Path::new(&pasta).join(format!("{nome}.png"))).unwrap();
        }
    }
}
