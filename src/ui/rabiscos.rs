//! Desenhar por cima da transmissão de um amigo que deixa, e ver os rabiscos.

use super::{pecas::*, rosto::{botao_outra_cor, paleta}, App, Icone};
use crate::{
    retrato::Cor,
    riscos::{self, Lousa, Ponto, CHEIO, EU, TAMANHOS},
    sala::{Evento, Transmissao},
};
use eframe::egui::{self, vec2, Color32, Pos2, Rect, Sense, Shape, Stroke, Ui};
use serde_json::json;
use std::time::{Duration, Instant};

/// De quanto em quanto se conta à sala o que se desenha.
const ENVIO: Duration = Duration::from_millis(100);
/// Alcance da borracha, em pontos da tela.
const BORRACHA: f32 = 12.0;

#[derive(Default)]
pub struct Caneta {
    /// A transmissão em que se está desenhando.
    pub em: Option<String>,
    borracha: bool,
    /// Por onde ela passou por último: depressa, pularia riscos entre dois quadros.
    apagando: Option<Pos2>,
    feitos: u32,
    traco: Option<Traco>,
    outra_cor: Option<(f32, f32)>,
}

struct Traco {
    n: u32,
    /// Quantos pontos já foram para a sala.
    enviados: u32,
    pendentes: Vec<Ponto>,
    ultimo: Pos2,
    envio: Instant,
}

fn cor32([r, g, b]: Cor) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn no_quadro(r: Rect, p: Pos2) -> Ponto {
    let em = |v: f32| (v.clamp(0.0, 1.0) * CHEIO).round() as u16;
    [em((p.x - r.left()) / r.width()), em((p.y - r.top()) / r.height())]
}

/// Do tamanho escolhido, em pixels de uma tela de 1080 linhas, à conta da sala.
fn grossura(tamanho: u32) -> u16 {
    (tamanho as f32 / 1080.0 * CHEIO).round() as u16
}

/// Mostra os rabiscos sobre a imagem, que ocupa `r` e da qual se vê `a_vista`.
pub(super) fn mostrar(ui: &Ui, r: Rect, a_vista: Rect, lousa: &Lousa) {
    let mut q = lousa.lock().unwrap();
    q.caducar();
    if q.riscos.is_empty() {
        return;
    }
    let tinta = ui.painter().with_clip_rect(a_vista);
    for x in &q.riscos {
        let cor = cor32(x.cor).gamma_multiply(q.forca(x));
        let l = (x.grossura as f32 / CHEIO * r.height()).max(1.5);
        let v: Vec<Pos2> = x.pontos().map(|p| r.min + vec2(p[0] as f32 / CHEIO * r.width(), p[1] as f32 / CHEIO * r.height())).collect();
        // As pontas são redondas, como as da caneta.
        for p in [v[0], v[v.len() - 1]] {
            tinta.circle_filled(p, l / 2.0, cor);
        }
        if v.len() > 1 {
            tinta.add(Shape::line(v, Stroke::new(l, cor)));
        }
    }
    ui.ctx().request_repaint_after(Duration::from_millis(33));
}

impl App {
    pub(super) fn rabiscando(&self, t: &Transmissao) -> bool {
        self.caneta.em.as_ref() == Some(&t.id)
    }

    pub(super) fn pegar_a_caneta(&mut self, t: &Transmissao) {
        self.caneta = Caneta { em: (t.rabiscavel && !self.rabiscando(t)).then(|| t.id.clone()), feitos: self.caneta.feitos, ..Default::default() };
    }

    /// Guarda a caneta quando não há mais onde usá-la, ou com Esc.
    pub(super) fn cuidar_da_caneta(&mut self, ui: &Ui, vendo: &[&Transmissao]) {
        let Some(em) = &self.caneta.em else { return };
        let vale = vendo.iter().any(|t| t.id == *em && t.rabiscavel);
        if !vale || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.caneta = Caneta { feitos: self.caneta.feitos, ..Default::default() };
        }
    }

    /// Recebe o ponteiro no lugar do vídeo, que ocupa `r` e do qual se vê `a_vista`.
    pub(super) fn rabiscar(&mut self, ui: &mut Ui, r: Rect, a_vista: Rect, t: &Transmissao) {
        let resp = ui.interact(a_vista, egui::Id::unique(("rabisco", &t.id)), Sense::click_and_drag());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, format!("Rabiscar na tela de {}", t.quem)));
        let pedir = |v| { let _ = self.tx.send(Evento::Pedir(t.id.clone(), v)); };
        let (cor, grossa, c) = (self.cfg.caneta, grossura(self.cfg.caneta_tamanho), &mut self.caneta);
        let onde = resp.interact_pointer_pos().filter(|_| resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()));
        if let Some(p) = resp.hover_pos().or(onde) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            let (raio, cor) = if c.borracha { (BORRACHA, BRANCO) } else { ((grossa as f32 / CHEIO * r.height() / 2.0).max(1.0), cor32(cor)) };
            ui.painter().circle_stroke(p, raio + 1.0, Stroke::new(1.5, cor));
        }
        match onde {
            Some(p) if c.borracha => {
                let alcance = BORRACHA / r.height() * CHEIO;
                let de = c.apagando.replace(p).unwrap_or(p);
                let passos = (de.distance(p) / (BORRACHA / 2.0)).ceil().max(1.0) as usize;
                let caminho: Vec<[f32; 2]> = (1..=passos).map(|i| no_quadro(r, de.lerp(p, i as f32 / passos as f32)).map(|v| v as f32)).collect();
                let mut lousa = t.riscos.lock().unwrap();
                let tocados: Vec<u32> = lousa.riscos.iter().filter(|x| x.quem == EU && caminho.iter().any(|q| x.perto(*q, alcance, r.aspect_ratio()))).map(|x| x.n).collect();
                if !tocados.is_empty() {
                    let v = json!({"t": "apaga", "r": tocados});
                    lousa.apagar(EU, &v);
                    pedir(v);
                }
            }
            Some(p) => {
                let novo = c.traco.is_none();
                let traco = c.traco.get_or_insert_with(|| {
                    c.feitos += 1;
                    Traco { n: c.feitos, enviados: 0, pendentes: vec![], ultimo: p, envio: Instant::now() - ENVIO }
                });
                if novo || p.distance(traco.ultimo) >= 2.0 {
                    traco.pendentes.push(no_quadro(r, p));
                    traco.ultimo = p;
                    // Na nossa tela aparece já; a sala fica sabendo aos poucos.
                    t.riscos.lock().unwrap().riscar(EU, traco.n, traco.enviados, cor, grossa, traco.pendentes.clone());
                }
                if traco.envio.elapsed() >= ENVIO {
                    traco.mandar(cor, grossa, pedir);
                }
                ui.ctx().request_repaint_after(ENVIO / 2);
            }
            None => {
                c.apagando = None;
                if let Some(mut traco) = c.traco.take() {
                    traco.mandar(cor, grossa, pedir);
                }
            }
        }
    }

    /// Cor, tamanho e borracha, embaixo do vídeo no lugar dos controles.
    pub(super) fn estojo(&mut self, ui: &mut Ui, r: Rect, t: &Transmissao) {
        let largura = (r.width() - 16.0).min(438.0);
        let onde = Rect::from_min_size(egui::pos2(r.center().x - largura / 2.0, r.bottom() - 58.0), vec2(largura, 48.0));
        ui.painter().rect_filled(onde, CANTO + 2, Color32::from_black_alpha(225));
        // O que sobra em volta dos botões não é lugar de desenhar.
        ui.interact(onde, ui.scope_id().with("estojo"), Sense::click_and_drag());
        ui.scope_builder(egui::UiBuilder::new().max_rect(onde.shrink2(vec2(8.0, 6.0))).id_salt("estojo").layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if so_icone(ui, Icone::Caneta, "Caneta", !self.caneta.borracha).clicked() {
                self.caneta.borracha = false;
            }
            if so_icone(ui, Icone::Borracha, "Borracha: apaga os seus rabiscos", self.caneta.borracha).clicked() {
                self.caneta.borracha = true;
            }
            let (a, amostra) = ui.allocate_exact_size(vec2(36.0, 34.0), Sense::click());
            amostra.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Cor da caneta"));
            ui.painter().circle_filled(a.center(), 10.0, cor32(self.cfg.caneta));
            ui.painter().circle_stroke(a.center(), 12.5, Stroke::new(1.5, if amostra.hovered() { BRANCO } else { CINZA }));
            foco(ui, &amostra);
            let amostra = amostra.on_hover_text("Cor da caneta").on_hover_cursor(egui::CursorIcon::PointingHand);
            egui::Popup::menu(&amostra).align(egui::RectAlign::TOP).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                ui.set_width(330.0);
                let mut cor = Some(self.cfg.caneta);
                let padrao = crate::config::Config::default().caneta;
                paleta(ui, &mut cor, &mut self.caneta.outra_cor, 330.0, (Some(padrao), "Padrão"));
                botao_outra_cor(ui, cor, &mut self.caneta.outra_cor);
                let cor = cor.unwrap_or(padrao);
                if cor != self.cfg.caneta {
                    self.cfg.caneta = cor;
                    self.caneta.borracha = false;
                }
                if ui.input(|i| i.pointer.any_released()) {
                    self.salvar();
                }
            });
            ui.spacing_mut().slider_width = (onde.width() - 312.0).clamp(40.0, 130.0);
            let s = deslizante(ui, egui::Slider::new(&mut self.cfg.caneta_tamanho, TAMANHOS).show_value(false));
            s.widget_info(|| egui::WidgetInfo::slider(true, self.cfg.caneta_tamanho as f64, "Tamanho da caneta"));
            if s.drag_stopped() || s.lost_focus() {
                self.salvar();
            }
            s.on_hover_text("Tamanho da caneta");
            if so_icone(ui, Icone::Lixeira, "Apagar todos os seus rabiscos", false).clicked() {
                let v = json!({"t": "apaga"});
                t.riscos.lock().unwrap().apagar(EU, &v);
                let _ = self.tx.send(Evento::Pedir(t.id.clone(), v));
            }
            if secundario(ui, None, "Pronto").on_hover_text("Guardar a caneta (Esc)").clicked() {
                self.pegar_a_caneta(t);
            }
        });
    }
}

impl Traco {
    fn mandar(&mut self, cor: Cor, grossura: u16, pedir: impl Fn(serde_json::Value)) {
        for p in std::mem::take(&mut self.pendentes).chunks(200) {
            pedir(riscos::mensagem(self.n, self.enviados, cor, grossura, p));
            self.enviados += p.len() as u32;
        }
        self.envio = Instant::now();
    }
}
