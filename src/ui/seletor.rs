//! Escolha do que transmitir: janelas ou telas, com miniaturas de verdade.

use super::{icones::Icone, pecas::*, App};
use crate::{
    aba,
    plataforma::{self, Janela},
    sala::{Evento, Painel},
};
use eframe::egui::{self, vec2, Align2, Color32, Frame, Margin, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

const LARGURA_DA_MINIATURA: usize = 480;

/// O que a thread de captura e a interface dividem.
pub struct Vitrine {
    /// Só fotografamos com o seletor aberto: copiar janelas custa GPU, e durante
    /// o jogo isso apareceria como engasgo.
    pub aberta: bool,
    /// `None` até a primeira leitura.
    pub janelas: Option<Result<Vec<Janela>, String>>,
    pub cameras: Vec<Janela>,
    /// `None` em quem não se deixa fotografar.
    pub fotos: HashMap<String, Option<TextureHandle>>,
}

impl Default for Vitrine {
    fn default() -> Self {
        Self { aberta: false, janelas: None, cameras: vec![], fotos: HashMap::new() }
    }
}

pub fn vigiar(v: Arc<Mutex<Vitrine>>, tela: Arc<OnceLock<egui::Context>>) {
    let mut consulta: Option<Instant> = None;
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(80));
        let aberta = || v.lock().unwrap().aberta;
        let (true, Some(ctx)) = (aberta(), tela.get()) else {
            consulta = None;
            continue;
        };
        if consulta.is_none_or(|c| c.elapsed() > Duration::from_secs(4)) {
            let c = plataforma::cameras();
            v.lock().unwrap().cameras = c;
            consulta = Some(Instant::now());
        }
        let lista = plataforma::listar().map_err(|e| format!("{e:#}"));
        {
            let mut v = v.lock().unwrap();
            if let Ok(l) = &lista {
                v.fotos.retain(|id, _| l.iter().any(|j| j.id == *id));
            }
            v.janelas = Some(lista.clone());
        }
        ctx.request_repaint_of(egui::ViewportId::ROOT);
        let r = plataforma::miniaturas(&lista.unwrap_or_default(), LARGURA_DA_MINIATURA, |j, m| {
            let nova = m.map(|m| ctx.load_texture("miniatura", egui::ColorImage::from_rgb([m.largura, m.altura], &m.rgb), egui::TextureOptions::LINEAR));
            let mut v = v.lock().unwrap();
            // Uma falha passageira não apaga a imagem boa que já temos.
            if nova.is_some() || !v.fotos.contains_key(&j.id) {
                v.fotos.insert(j.id.clone(), nova);
            }
            ctx.request_repaint_of(egui::ViewportId::ROOT);
            v.aberta
        });
        if let Err(e) = r {
            crate::anotar!("miniaturas: {e:#}");
        }
        for _ in 0..12 {
            if !aberta() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    });
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Aba {
    #[default]
    Janelas,
    Telas,
    Cameras,
}

impl Aba {
    fn de(j: &Janela) -> Self {
        if j.e_camera() {
            Self::Cameras
        } else if j.tela().is_some() {
            Self::Telas
        } else {
            Self::Janelas
        }
    }
}

impl App {
    pub(super) fn abrir_seletor(&mut self, p: &Painel) {
        self.escolhida = p.no_ar.clone();
        if let Some(j) = &p.no_ar {
            self.aba = Aba::de(j);
        }
        self.escolhendo = true;
        self.vitrine.lock().unwrap().aberta = true;
    }

    fn fechar_seletor(&mut self) {
        self.escolhendo = false;
        self.vitrine.lock().unwrap().aberta = false;
    }

    pub(super) fn seletor(&mut self, ui: &mut Ui, p: &Painel) {
        if !self.escolhendo {
            return;
        }
        let (mut lista, cameras, fotos) = {
            let v = self.vitrine.lock().unwrap();
            (v.janelas.clone(), v.cameras.clone(), v.fotos.clone())
        };
        if self.aba == Aba::Cameras {
            // Funciona até onde não dá para listar janelas.
            lista = lista.map(|_| Ok(vec![]));
        }
        let tela = ui.ctx().content_rect();
        let largura = (tela.width() - 48.0).clamp(300.0, 860.0);
        let altura = (tela.height() - 64.0).clamp(300.0, 640.0);
        let mut transmitir = None;
        let moldura = Frame::new().fill(CARVAO).stroke(Stroke::new(1.0, GRAFITE)).corner_radius(10).inner_margin(Margin::same(18));
        let m = egui::Modal::new(egui::Id::unique("seletor")).frame(moldura).backdrop_color(Color32::from_black_alpha(170)).show(ui.ctx(), |ui| {
            ui.set_width(largura - 36.0);
            ui.horizontal(|ui| {
                ui.label(forte(if p.no_ar.is_some() { "Trocar o que você transmite" } else { "O que você quer transmitir?" }, 21.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if so_icone(ui, Icone::Fechar, "Fechar", false).clicked() {
                        ui.close();
                    }
                });
            });
            ui.add_space(2.0);
            let todas = lista.as_ref().and_then(|l| l.as_ref().ok()).cloned().unwrap_or_default();
            let todas: Vec<Janela> = todas.into_iter().chain(cameras).collect();
            let cameras = todas.iter().filter(|j| j.e_camera()).count();
            let telas = todas.iter().filter(|j| j.tela().is_some()).count();
            let conta = |t: &str, n: usize| if n > 0 { format!("{t} ({n})") } else { t.to_string() };
            abas(ui, &mut self.aba, &[(Aba::Janelas, Icone::Janela, conta("Janelas", todas.len() - telas - cameras)), (Aba::Telas, Icone::Tela, conta("Telas", telas)), (Aba::Cameras, Icone::Camera, conta("Câmeras", cameras))]);
            ui.add_space(4.0);
            let mostrar: Vec<&Janela> = todas.iter().filter(|j| Aba::de(j) == self.aba).collect();
            let estreito = largura < 620.0;
            let grade = altura - 36.0 - if estreito { 288.0 } else { 242.0 };
            egui::ScrollArea::vertical().id_salt(self.aba as u8).max_height(grade).min_scrolled_height(grade).auto_shrink([false, false]).show(ui, |ui| {
                match &lista {
                    None => {
                        ui.centered_and_justified(|ui| ui.label(fraco("Procurando…")));
                        return;
                    }
                    Some(Err(e)) => return aviso(ui, &format!("Não consegui listar as janelas: {e}")),
                    Some(Ok(_)) if mostrar.is_empty() => {
                        ui.centered_and_justified(|ui| ui.label(fraco(if self.aba == Aba::Cameras { "Nenhuma câmera encontrada. Conecte uma e ela aparece aqui." } else { "Nenhuma janela aberta. Abra o jogo e ele aparece aqui." })));
                        return;
                    }
                    _ => {}
                }
                let vao = 12.0;
                let util = ui.available_width() - 10.0;
                // Telas são poucas: cartões maiores.
                let minimo = if self.aba == Aba::Telas { 300.0 } else if estreito { 180.0 } else { 220.0 };
                let colunas = ((util + vao) / (minimo + vao)).floor().max(1.0) as usize;
                let l = ((util + vao) / colunas as f32 - vao).floor();
                ui.spacing_mut().item_spacing = vec2(vao, vao);
                for linha in mostrar.chunks(colunas) {
                    ui.horizontal(|ui| {
                        for j in linha {
                            let marcada = self.escolhida.as_ref().is_some_and(|e| e.id == j.id);
                            let r = cartao(ui, l, j, fotos.get(&j.id), marcada);
                            if r.clicked() {
                                self.escolhida = Some((*j).clone());
                            }
                            if r.double_clicked() {
                                transmitir = Some((*j).clone());
                            }
                        }
                    });
                }
            });
            ui.add_space(4.0);
            let navegador = self.escolhida.as_ref().filter(|_| self.aba == Aba::Janelas).and_then(aba::navegador);
            let som = match self.aba {
                Aba::Janelas if navegador == Some(false) => "Vai com o som de todas as janelas e abas do Firefox, que não deixa separá-las.",
                Aba::Janelas if navegador.is_some() && self.cfg.som_da_aba => "Ao transmitir, uma janelinha do navegador pergunta qual aba tem o som.",
                Aba::Janelas if navegador.is_some() => "Vai com o som de todas as janelas e abas deste navegador.",
                Aba::Telas => "Vai com todo o som do computador, menos o do Discord.",
                Aba::Janelas => "Vai só com o som da janela escolhida.",
                Aba::Cameras => "Vai só a imagem, no lugar do jogo ou da tela. O microfone não é usado.",
            };
            ui.horizontal(|ui| {
                if navegador == Some(true) {
                    self.chave_da_aba(ui, p);
                    ui.label("Só o som de uma aba");
                }
                if navegador != Some(true) {
                    ui.label(fraco(som));
                }
                if self.aba != Aba::Cameras && !estreito {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.chave_do_cursor(ui);
                        ui.label("Mostrar o cursor");
                    });
                }
            });
            if navegador == Some(true) {
                ui.label(fraco(som));
            }
            // Por cima de uma câmera não há tela onde rabiscar.
            if self.aba != Aba::Cameras {
                self.escolha_dos_rabiscos(ui, estreito);
            }
            let mut confirmar = |ui: &mut Ui, s: &mut Self| {
                // Uma janela que fechou enquanto escolhíamos não pode ir ao ar.
                let viva = s.escolhida.clone().filter(|e| mostrar.iter().any(|j| j.id == e.id));
                let no_ar = p.no_ar.as_ref().is_some_and(|a| viva.as_ref().is_some_and(|v| v.id == a.id));
                ui.add_enabled_ui(viva.is_some() && !no_ar, |ui| {
                    let r = principal(ui, None, if no_ar { "Já está no ar" } else if p.no_ar.is_some() { "Trocar" } else { "Transmitir" });
                    if r.clicked() {
                        transmitir = viva;
                    }
                });
            };
            if estreito {
                self.qualidade_de_envio(ui, p);
                confirmar(ui, self);
            } else {
                ui.horizontal(|ui| {
                    self.qualidade_de_envio(ui, p);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| confirmar(ui, self));
                });
            }
        });
        if let Some(j) = transmitir {
            if p.no_ar.as_ref().is_none_or(|a| a.id != j.id) {
                let _ = self.tx.send(Evento::Transmitir(j, self.qualidade()));
            }
            self.fechar_seletor();
        } else if m.should_close() {
            self.fechar_seletor();
        }
    }
}

fn cartao(ui: &mut Ui, l: f32, j: &Janela, foto: Option<&Option<TextureHandle>>, marcada: bool) -> egui::Response {
    let imagem = (l * 9.0 / 16.0).round();
    let (r, resp) = ui.allocate_exact_size(vec2(l, imagem + 50.0), Sense::click());
    let titulo = if j.titulo.trim().is_empty() { &j.app } else { &j.titulo };
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, marcada, titulo));
    if !ui.is_rect_visible(r) {
        return resp;
    }
    ui.painter().rect_filled(r, CANTO, if marcada || resp.hovered() { GRAFITE } else { PRETO });
    let quadro = Rect::from_min_size(r.min, vec2(l, imagem)).shrink(5.0);
    ui.painter().rect_filled(quadro, CANTO - 2, Color32::BLACK);
    match foto {
        Some(Some(t)) => {
            egui::Image::new((t.id(), t.resolution_vec2())).corner_radius(CANTO - 2).paint_at(ui, encaixar(quadro, t.resolution_vec2()));
        }
        outra => {
            let icone = match Aba::de(j) {
                Aba::Telas => Icone::Tela,
                Aba::Cameras => Icone::Camera,
                Aba::Janelas => Icone::Janela,
            };
            super::icones::no_centro(ui.painter(), quadro.center() - vec2(0.0, 8.0), 30.0, icone, CINZA);
            let t = if j.e_camera() { "Só liga ao transmitir" } else if outra.is_some() { "Sem prévia" } else { "Carregando prévia" };
            ui.painter().text(quadro.center() + vec2(0.0, 20.0), Align2::CENTER_CENTER, t, egui::FontId::proportional(12.5), CINZA);
        }
    }
    let x = r.left() + 10.0;
    cortado(ui, egui::pos2(x, r.top() + imagem + 1.0), l - 20.0, titulo, fonte_forte(14.5), BRANCO);
    cortado(ui, egui::pos2(x, r.top() + imagem + 23.0), l - 20.0, &j.app, egui::FontId::proportional(13.0), CINZA);
    if marcada {
        ui.painter().rect_stroke(r, CANTO, Stroke::new(2.0, tema().claro), StrokeKind::Inside);
    }
    foco(ui, &resp);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
