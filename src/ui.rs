use crate::{
    atualizar::{self, Atualizador, Estado},
    config::{novo_segredo, Config},
    discord,
    palco::{self, Pintor},
    plataforma::{self, Janela, Qualidade},
    sala::{Evento, Painel, Sala, Transmissao},
};
use anyhow::{anyhow, Result};
use eframe::egui::{self, Color32, CornerRadius, Frame, Margin, RichText, Sense, Stroke};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender},
        Arc, Mutex, OnceLock,
    },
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
    /// Links abertos no navegador ou no Discord.
    convites: Receiver<String>,
    /// Convite que chegou durante a nossa transmissão, à espera de resposta.
    convite: Option<String>,
    /// Link de amigo sendo digitado.
    convidado: String,
    pintor: Arc<Mutex<Pintor>>,
    /// Transmissão que ocupa o palco inteiro.
    ampliada: Option<String>,
    painel_oculto: bool,
    tela_cheia: bool,
    /// Última vez que o ponteiro andou sobre o palco.
    mexeu: Instant,
    assistia: bool,
    atualizacao: Arc<Mutex<Estado>>,
    atualizador: Option<Atualizador>,
    /// A thread de atualização lê daqui, porque os ajustes são só da tela.
    atualiza_sozinho: Arc<AtomicBool>,
    reabrir: Arc<AtomicBool>,
    no_discord: Arc<Mutex<discord::Escolha>>,
    _sala: Option<Sala>,
}

pub fn abrir(cfg: Config, porta: u16, convites: Receiver<String>) -> Result<()> {
    let tela: Arc<OnceLock<egui::Context>> = Default::default();
    let sala = {
        // A janela só existe depois; até lá não há o que redesenhar.
        let t = tela.clone();
        Sala::abrir(cfg.clone(), Arc::new(move || {
            if let Some(c) = t.get() {
                c.request_repaint();
            }
        }))?
    };
    let janelas: Lista = Arc::new(Mutex::new(Ok(vec![])));
    let l = janelas.clone();
    std::thread::spawn(move || loop {
        let r = plataforma::listar().map_err(|e| format!("{e:#}"));
        *l.lock().unwrap() = r;
        std::thread::sleep(Duration::from_secs(2));
    });
    let atualiza_sozinho = Arc::new(AtomicBool::new(cfg.atualizar));
    let atualizador = {
        let (s, p, t) = (atualiza_sozinho.clone(), sala.painel.clone(), tela.clone());
        Atualizador::novo(
            move || s.load(Ordering::Relaxed),
            move || {
                let p = p.lock().unwrap();
                p.no_ar.is_some() || p.transmissoes.iter().any(|t| t.vendo)
            },
            move || {
                if let Some(c) = t.get() {
                    c.request_repaint();
                }
            },
        )
    };
    let (pronto, reabrir) = (atualizador.pronto(), Arc::new(AtomicBool::new(false)));
    let reabrir_app = reabrir.clone();
    let no_discord = Arc::new(Mutex::new(escolha_do_discord(&cfg, porta)));
    discord::iniciar(no_discord.clone(), sala.painel.clone());
    let app = App {
        cfg,
        porta,
        tx: sala.tx.clone(),
        painel: sala.painel.clone(),
        janelas,
        copiado: None,
        mago: None,
        trocar_link: false,
        convites,
        convite: None,
        convidado: String::new(),
        pintor: Default::default(),
        ampliada: None,
        painel_oculto: false,
        tela_cheia: false,
        mexeu: Instant::now(),
        assistia: false,
        atualizacao: atualizador.estado.clone(),
        atualizador: Some(atualizador),
        atualiza_sozinho,
        reabrir: reabrir_app,
        no_discord,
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
        Box::new(move |cc| {
            vestir(&cc.egui_ctx);
            let _ = tela.set(cc.egui_ctx.clone());
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow!("interface: {e}"))?;
    // A janela já fechou e a sala já foi encerrada.
    let pronto = pronto.lock().unwrap().take();
    Atualizador::concluir(pronto, reabrir.load(Ordering::Relaxed))
}

fn escolha_do_discord(cfg: &Config, porta: u16) -> discord::Escolha {
    discord::Escolha { mostrar: cfg.discord, link: cfg.discord_entrar.then(|| crate::convite::que_prefere_o_app(&cfg.link(porta))) }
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
    // Só aparece nos campos de texto: nos botões tem a cor do fundo deles.
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, GRAFITE);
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

/// Botão que fica roxo enquanto a opção está ligada.
fn alternavel(ui: &mut egui::Ui, ligado: bool, t: &str) -> egui::Response {
    let r = ui.add(egui::Button::new(t).fill(if ligado { ROXO } else { GRAFITE }));
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, ligado, t));
    r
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
    fn ui(&mut self, ui: &mut egui::Ui, quadro: &mut eframe::Frame) {
        self.desenhar(ui);
        if let Some(gl) = quadro.gl() {
            let p = self.painel.lock().unwrap();
            let vivas: Vec<&str> = p.transmissoes.iter().filter(|t| t.imagem.is_some()).map(|t| t.id.as_str()).collect();
            palco::limpar(gl, &self.pintor, &vivas);
        }
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }
}

impl App {
    fn qualidade(&self) -> Qualidade {
        Qualidade { altura_max: self.cfg.altura_max, fps: self.cfg.fps, kbps: self.cfg.kbps }
    }

    fn salvar(&self) {
        *self.no_discord.lock().unwrap() = escolha_do_discord(&self.cfg, self.porta);
        if let Err(e) = self.cfg.salvar() {
            self.painel.lock().unwrap().aviso = Some(format!("não consegui salvar os ajustes: {e}"));
        }
    }

    fn receber_convites(&mut self, ui: &egui::Ui, p: &Painel) {
        while let Ok(link) = self.convites.try_recv() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
            match self.cfg.ler_link(&link) {
                // O link da própria sala, vindo do nosso perfil.
                Ok((s, _)) if s == self.cfg.segredo && p.visita.is_none() => {}
                Ok((s, _)) if p.visita.as_ref() == Some(&s) => {}
                Ok(_) if p.no_ar.is_some() => {
                    self.convite = Some(link);
                    self.cheia(ui, false);
                    self.painel_oculto = false;
                }
                _ => {
                    let _ = self.tx.send(Evento::Entrar(Some(link)));
                }
            }
        }
    }

    /// Trocar de sala leva a nossa transmissão junto; isso a pessoa decide.
    fn convite_pendente(&mut self, ui: &mut egui::Ui, p: &Painel) {
        if self.convite.is_none() {
            return;
        }
        Frame::new().fill(CARVAO).stroke(Stroke::new(1.0, ROXO_VIVO)).inner_margin(Margin::same(14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(forte("Entrar na sala do convite?", 15.5));
            if p.no_ar.is_some() {
                ui.add(egui::Label::new(RichText::new("Você está transmitindo: a transmissão sai desta sala e passa a aparecer na outra.").color(CINZA).small()).wrap());
            }
            ui.horizontal(|ui| {
                if principal(ui, "Trocar de sala").clicked() {
                    let _ = self.tx.send(Evento::Entrar(self.convite.take()));
                }
                if ui.button("Ficar aqui").clicked() {
                    self.convite = None;
                }
            });
        });
        ui.add_space(4.0);
    }

    fn desenhar(&mut self, ui: &mut egui::Ui) {
        let p = self.painel.lock().unwrap().clone();
        self.receber_convites(ui, &p);
        let vendo: Vec<&Transmissao> = p.transmissoes.iter().filter(|t| t.vendo).collect();
        self.ampliada.take_if(|a| !vendo.iter().any(|t| t.id == *a));
        // Na primeira transmissão, a janela cresce para caber o vídeo.
        if vendo.is_empty() == self.assistia {
            self.assistia = !vendo.is_empty();
            if self.assistia && ui.ctx().content_rect().width() < 900.0 {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1360.0, 760.0)));
            }
            if !self.assistia {
                self.cheia(ui, false);
                self.painel_oculto = false;
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::F11)) && self.assistia {
            self.cheia(ui, !self.tela_cheia);
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && self.tela_cheia {
            self.cheia(ui, false);
        }
        let area = ui.available_rect_before_wrap();
        ui.painter().rect_filled(area, 0, PRETO);
        if vendo.is_empty() {
            return self.coluna(ui, &p);
        }
        if self.painel_oculto || self.tela_cheia {
            return self.palco(ui, area, &vendo);
        }
        // Janela estreita: vídeos em cima, sala embaixo.
        let (video, sala) = if area.width() >= 860.0 {
            let x = area.left() + 400.0;
            (area.with_min_x(x), area.with_max_x(x))
        } else {
            let y = area.top() + (area.width() * 9.0 / 16.0).min(area.height() * 0.5);
            (area.with_max_y(y), area.with_min_y(y))
        };
        self.palco(ui, video, &vendo);
        ui.scope_builder(egui::UiBuilder::new().max_rect(sala), |ui| self.coluna(ui, &p));
    }

    fn cheia(&mut self, ui: &egui::Ui, sim: bool) {
        if self.tela_cheia != sim {
            self.tela_cheia = sim;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(sim));
        }
    }

    fn coluna(&mut self, ui: &mut egui::Ui, p: &Painel) {
        Frame::new().fill(PRETO).inner_margin(Margin::same(20)).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                self.topo(ui, p);
                ui.add_space(12.0);
                self.placar(ui, p);
                self.convite_pendente(ui, p);
                self.novidade(ui, p);
                if let Some(a) = &p.aviso {
                    aviso(ui, a);
                }
                ui.add_space(4.0);
                self.convite(ui, p);
                self.na_sala(ui, p);
                ui.add_space(10.0);
                self.visitar(ui, p);
                ui.add_space(10.0);
                self.escolha(ui, p);
                ui.add_space(10.0);
                self.ajustes(ui, p);
            });
        });
    }

    /// Só aparece quando há versão nova.
    fn novidade(&mut self, ui: &mut egui::Ui, p: &Painel) {
        let e = self.atualizacao.lock().unwrap().clone();
        let (Estado::Pronta(v) | Estado::Manual(v)) = &e else { return };
        Frame::new().fill(CARVAO).stroke(Stroke::new(1.0, ROXO_VIVO)).inner_margin(Margin::same(14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(forte(format!("Versão {v} disponível"), 15.5));
            if matches!(e, Estado::Manual(_)) {
                if principal(ui, "Baixar").clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(atualizar::pagina_do_release()));
                }
                return;
            }
            let t = if p.no_ar.is_some() { "Já baixada. Entra quando você fechar o app; reiniciar agora interrompe a sua transmissão." } else { "Já baixada. Entra quando você fechar o app." };
            ui.add(egui::Label::new(RichText::new(t).color(CINZA).small()).wrap());
            if principal(ui, "Reiniciar e atualizar").clicked() {
                self.reabrir.store(true, Ordering::Relaxed);
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
        ui.add_space(4.0);
    }

    /// Transmissões da sala que ainda não estamos vendo.
    fn na_sala(&mut self, ui: &mut egui::Ui, p: &Painel) {
        let resto: Vec<&Transmissao> = p.transmissoes.iter().filter(|t| !t.vendo).collect();
        if resto.is_empty() {
            return;
        }
        ui.add_space(10.0);
        ui.label(forte("Ao vivo na sala", 18.0));
        for t in resto {
            Frame::new().fill(CARVAO).corner_radius(2).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 42.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if principal(ui, "Assistir").clicked() {
                        let _ = self.tx.send(Evento::Assistir(t.id.clone(), true));
                    }
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add(egui::Label::new(forte(&t.quem, 15.5)).truncate());
                        ui.add(egui::Label::new(RichText::new(t.problema.as_deref().unwrap_or(&t.app)).color(CINZA).small()).truncate());
                    });
                });
            });
        }
    }

    fn visitar(&mut self, ui: &mut egui::Ui, p: &Painel) {
        ui.label(forte(if p.visita.is_some() { "Você está na sala de um amigo" } else { "Entrar na sala de um amigo" }, 18.0));
        if p.visita.is_some() {
            ui.label(RichText::new("O que você transmitir aparece para todos nela.").color(CINZA).small());
            if ui.button("Voltar para a minha sala").clicked() {
                let _ = self.tx.send(Evento::Entrar(None));
            }
            return;
        }
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.convidado).hint_text("Cole o link da sala").desired_width(ui.available_width() - 90.0));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Link da sala do amigo"));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (principal(ui, "Entrar").clicked() || enter) && !self.convidado.trim().is_empty() {
                let _ = self.tx.send(Evento::Entrar(Some(std::mem::take(&mut self.convidado))));
            }
        });
    }

    fn palco(&mut self, ui: &mut egui::Ui, area: egui::Rect, vendo: &[&Transmissao]) {
        ui.painter().rect_filled(area, 0, Color32::BLACK);
        let andou = ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO || i.pointer.any_down());
        if andou || ui.memory(|m| m.focused().is_some()) {
            self.mexeu = Instant::now();
        }
        let acordado = self.mexeu.elapsed() < Duration::from_millis(2500);
        if !acordado && self.tela_cheia {
            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
        }
        let mostrar: Vec<&&Transmissao> = vendo.iter().filter(|t| self.ampliada.as_ref().is_none_or(|a| *a == t.id)).collect();
        for (t, r) in mostrar.iter().zip(palco::grade(area, mostrar.len(), 4.0)) {
            let ponteiro = ui.rect_contains_pointer(r);
            let fundo = ui.interact(r, egui::Id::unique(("fonte", &t.id)), Sense::click());
            if let Some(i) = &t.imagem {
                palco::desenhar(ui, r, &t.id, i, &self.pintor);
            }
            if let Some(x) = t.problema.as_deref().or((!t.ligada).then_some("Conectando")) {
                let g = ui.painter().layout(x.into(), egui::FontId::proportional(15.5), CINZA, (r.width() - 40.0).max(60.0));
                ui.painter().galley(r.center() - g.size() / 2.0, g, CINZA);
            }
            if fundo.double_clicked() {
                self.cheia(ui, !self.tela_cheia);
            }
            if acordado && (ponteiro || !t.ligada || ui.memory(|m| m.focused().is_some())) {
                self.controles(ui, r, t);
            }
        }
    }

    fn controles(&mut self, ui: &mut egui::Ui, r: egui::Rect, t: &Transmissao) {
        let estreita = r.width() < 620.0;
        let altura = if estreita { 78.0 } else { 46.0 };
        let faixa = r.with_min_y(r.bottom() - altura);
        ui.painter().rect_filled(faixa, 0, Color32::from_black_alpha(205));
        ui.scope_builder(egui::UiBuilder::new().max_rect(faixa.shrink2(egui::vec2(12.0, 6.0))).id_salt(("controles", &t.id)), |ui| {
            let titulo = |ui: &mut egui::Ui| {
                ui.horizontal(|ui| {
                    ui.label(forte(&t.quem, 15.5));
                    ui.add(egui::Label::new(RichText::new(&t.app).color(CINZA)).truncate());
                });
            };
            if estreita {
                titulo(ui);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().button_padding = egui::vec2(9.0, 5.0);
                if ui.button("Parar de ver").clicked() {
                    let _ = self.tx.send(Evento::Assistir(t.id.clone(), false));
                }
                if ui.button("Tela cheia").on_hover_text("Também com F11 ou dois cliques no vídeo").clicked() {
                    self.cheia(ui, !self.tela_cheia);
                }
                let ampliada = self.ampliada.is_some();
                if alternavel(ui, ampliada, "Ampliar").clicked() {
                    self.ampliada = (!ampliada).then(|| t.id.clone());
                }
                if !self.tela_cheia && !estreita && alternavel(ui, self.painel_oculto, "Só vídeo").clicked() {
                    self.painel_oculto = !self.painel_oculto;
                }
                let mut v = (t.volume * 100.0) as f32;
                ui.spacing_mut().slider_width = if estreita { 70.0 } else { 110.0 };
                let s = ui.add(egui::Slider::new(&mut v, 0.0..=300.0).step_by(5.0).trailing_fill(true).show_value(false));
                s.widget_info(|| egui::WidgetInfo::slider(true, v as f64, format!("Volume de {}", t.quem)));
                if s.double_clicked() {
                    v = 100.0;
                }
                if s.changed() || s.double_clicked() {
                    let _ = self.tx.send(Evento::Volume(t.id.clone(), v as f64 / 100.0));
                }
                let texto = if t.mudo { "mudo".into() } else { format!("{v:.0}%") };
                ui.add_sized([42.0, 18.0], egui::Label::new(RichText::new(texto).small().color(if v > 100.0 && !t.mudo { LILAS } else { BRANCO })));
                if alternavel(ui, t.mudo, if t.mudo { "Ouvir" } else { "Silenciar" }).clicked() {
                    let _ = self.tx.send(Evento::Mudo(t.id.clone(), !t.mudo));
                }
                if !estreita {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), titulo);
                }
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
                ui.label(RichText::new(match (p.sinal_ok, &p.visita) {
                    (true, None) => "Sala aberta",
                    (true, _) => "Na sala do amigo",
                    (false, None) => "Abrindo a sala…",
                    _ => "Entrando…",
                }).color(CINZA));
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
                let mut c = self.cfg.clone();
                if let Some(s) = &p.visita {
                    c.segredo = s.clone();
                }
                ui.ctx().copy_text(c.link(self.porta));
                self.copiado = Some(Instant::now());
            }
            if self.cfg.pagina.trim() == "local" {
                aviso(ui, "Com a página \"local\", o link só abre neste computador. Apague o endereço em Ajustes para convidar amigos.");
            }
            ui.horizontal(|ui| {
                let nome = ui.label(RichText::new("Seu nome na sala").color(CINZA).small()).id;
                let r = ui.add(egui::TextEdit::singleline(&mut self.cfg.nome).char_limit(24).hint_text("Alguém").desired_width(160.0));
                if r.labelled_by(nome).lost_focus() {
                    self.salvar();
                    let _ = self.tx.send(Evento::Nome(self.cfg.nome.clone()));
                }
            });
            // Lugares: cheio nos assiste, vazado está na sala, apagado está livre.
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                for i in 0..self.cfg.max_espectadores.max(p.pessoas.len()).min(16) {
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
                    } else {
                        // Pode estar só vendo a transmissão de outra pessoa.
                        "na sala".into()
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
        let n = p.pessoas.iter().filter(|x| x.assistindo).count().max(1) as u32;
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
            if discord::aplicativo().is_some() {
                let mut mudou = ui.checkbox(&mut self.cfg.discord, "Mostrar no Discord o que estou transmitindo ou vendo").changed();
                if self.cfg.discord {
                    ui.indent("discord", |ui| {
                        mudou |= ui.checkbox(&mut self.cfg.discord_entrar, "Com botão para entrar na minha sala").changed();
                        ui.add(egui::Label::new(RichText::new("Quem puder ver a sua atividade no Discord pode entrar, e quem entra pode ver o seu endereço IP. Para barrar depois, troque o link da sala.").color(CINZA).small()).wrap());
                    });
                }
                if mudou {
                    self.salvar();
                }
            }
            if ui.checkbox(&mut self.cfg.atualizar, "Atualizar sozinho").on_hover_text("Baixa a versão nova e instala quando você fechar o app").changed() {
                self.atualiza_sozinho.store(self.cfg.atualizar, Ordering::Relaxed);
                self.salvar();
            }
            ui.horizontal(|ui| {
                let e = self.atualizacao.lock().unwrap().clone();
                let parado = matches!(e, Estado::EmDia | Estado::Falhou(_));
                if ui.add_enabled(parado, egui::Button::new("Procurar atualização")).clicked() {
                    if let Some(a) = &self.atualizador {
                        a.procurar_agora();
                    }
                }
                let t = match e {
                    Estado::Procurando => "Procurando…".into(),
                    Estado::Baixando(v) => format!("Baixando a {v}…"),
                    Estado::Falhou(e) => format!("Não consegui procurar: {e}"),
                    _ => format!("Versão {}", atualizar::VERSAO),
                };
                ui.add(egui::Label::new(RichText::new(t).color(CINZA).small()).wrap());
            });
            ui.horizontal(|ui| {
                if ui.button("Transmissão de teste").on_hover_text("Envia uma imagem animada e um tom baixo, sem capturar nada").clicked() {
                    let _ = self.tx.send(Evento::Transmitir(Janela::de_teste(), self.qualidade()));
                }
                if p.visita.is_some() {
                    // Só a própria sala tem o link trocado aqui.
                } else if !self.trocar_link {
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
        convites: std::sync::mpsc::channel().1,
        convite: None,
        convidado: String::new(),
        pintor: Default::default(),
        ampliada: None,
        painel_oculto: false,
        tela_cheia: false,
        mexeu: Instant::now(),
        assistia: false,
            atualizacao: Default::default(),
            atualizador: None,
            atualiza_sozinho: Default::default(),
            reabrir: Default::default(),
            no_discord: Default::default(),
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

    fn fonte(id: &str, quem: &str, vendo: bool) -> Transmissao {
        Transmissao { id: id.into(), quem: quem.into(), app: "Elden Ring".into(), vendo, volume: 1.0, ..Default::default() }
    }

    #[test]
    fn entra_na_sala_do_link_colado() {
        let (mut a, rx) = app(Painel::default());
        a.convidado = " https://x/#abc ".into();
        let mut h = janela(Harness::builder().with_size([560.0, 900.0]), a);
        h.run();
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Entrar").click();
        h.run();
        assert!(matches!(rx.try_recv(), Ok(Evento::Entrar(Some(l))) if l.contains("#abc")));
    }

    #[test]
    fn cada_transmissao_tem_os_proprios_controles() {
        use egui::accesskit::Role::Button;
        let p = Painel { transmissoes: vec![fonte("a", "Bia", true), fonte("b", "Caio", false)], ..Default::default() };
        let (a, rx) = app(p);
        let mut h = janela(Harness::builder().with_size([1360.0, 900.0]), a);
        h.run_steps(3);
        h.get_by_role_and_label(Button, "Assistir").click();
        h.run_steps(3);
        assert!(matches!(rx.try_recv(), Ok(Evento::Assistir(id, true)) if id == "b"));
        h.get_by_role_and_label(Button, "Silenciar").click();
        h.run_steps(3);
        assert!(matches!(rx.try_recv(), Ok(Evento::Mudo(id, true)) if id == "a"));
        h.get_by_role_and_label(Button, "Parar de ver").click();
        h.run_steps(3);
        assert!(matches!(rx.try_recv(), Ok(Evento::Assistir(id, false)) if id == "a"));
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

    #[test]
    fn discord_so_liga_com_um_clique_e_avisa() {
        let (mut a, _rx) = app(Painel::default());
        assert!(!a.cfg.discord && !escolha_do_discord(&a.cfg, 1).mostrar);
        a.cfg.discord = true;
        assert!(escolha_do_discord(&a.cfg, 1).link.is_some());
        a.cfg.discord_entrar = false;
        assert!(escolha_do_discord(&a.cfg, 1).link.is_none());
    }

    #[test]
    fn convite_entra_direto_mas_pergunta_a_quem_transmite() {
        let link = "cyberstand://sala/AAECAwQFBgcICQoLDA0ODw";
        let abrir = |p: Painel| {
            let (mut a, rx) = app(p);
            let (tx, convites) = std::sync::mpsc::channel();
            a.convites = convites;
            tx.send(link.to_string()).unwrap();
            let mut h = janela(Harness::builder().with_size([560.0, 900.0]), a);
            h.run_steps(4);
            (h, rx)
        };
        let (_h, rx) = abrir(Painel::default());
        assert!(matches!(rx.try_recv(), Ok(Evento::Entrar(Some(l))) if l == link));
        let (mut h, rx) = abrir(Painel { no_ar: Some(Janela::de_teste()), ..Default::default() });
        assert!(rx.try_recv().is_err(), "não troca de sala sem perguntar");
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Trocar de sala").click();
        h.run_steps(3);
        assert!(matches!(rx.try_recv(), Ok(Evento::Entrar(Some(l))) if l == link));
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
            ..Default::default()
        };
        let com_aviso = Painel { aviso: Some("falha na captura: a janela foi fechada".into()), ..Default::default() };
        for (nome, p, tam) in [
            ("parado", Painel { sinal_ok: true, ..Default::default() }, [560.0, 720.0]),
            ("ao-vivo", ao_vivo.clone(), [560.0, 720.0]),
            ("tela", Painel { no_ar: Some(Janela::de_tela("DP-2", "Tela inteira (DP-2)".into(), 1920, 1080)), ..ao_vivo.clone() }, [560.0, 720.0]),
            ("visita", Painel { visita: Some("x".into()), sinal_ok: true, transmissoes: vec![fonte("a", "Bia", true), fonte("b", "Caio", true), fonte("c", "Duda", false)], ..Default::default() }, [1360.0, 760.0]),
            ("estreita", Painel { visita: Some("x".into()), sinal_ok: true, transmissoes: vec![fonte("a", "Bia", true)], ..Default::default() }, [560.0, 760.0]),
            ("ajustes", Painel { sinal_ok: true, ..Default::default() }, [560.0, 1150.0]),
            ("novidade", Painel { sinal_ok: true, ..Default::default() }, [560.0, 720.0]),
            ("aviso", com_aviso, [560.0, 720.0]),
            ("minima", ao_vivo, [420.0, 720.0]),
        ] {
            let (mut a, _rx) = app(p);
            if nome == "ajustes" {
                a.cfg.discord = true;
            }
            if nome == "novidade" {
                *a.atualizacao.lock().unwrap() = Estado::Pronta("9.0.0".into());
            }
            let mut h = janela(Harness::builder().with_size(tam).wgpu(), a);
            h.run_steps(4);
            if nome == "ajustes" {
                h.get_by_label("Ajustes").click();
                h.run_steps(30);
            }
            h.render().unwrap().save(std::path::Path::new(&pasta).join(format!("{nome}.png"))).unwrap();
        }
    }
}
