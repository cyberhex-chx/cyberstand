//! O jogo aberto, sugerido acima do painel do canto: um clique e ele vai ao ar.

use super::{icones::{self, Icone}, pecas::*, App};
use crate::{
    jogos::{Aberto, LADO},
    sala::{Evento, Painel},
};
use eframe::egui::{self, vec2, Color32, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui};

/// O que a sugestão precisa lembrar entre um quadro e outro.
#[derive(Default)]
pub struct Sugestao {
    icone: Option<(String, TextureHandle)>,
    /// O jogo que a pessoa não quis transmitir. Volta a valer quando ele fechar.
    dispensado: Option<String>,
}

const AGORA_NAO: &str = "Agora não. Volta quando você abrir o jogo de novo";
pub const ALTURA: f32 = 60.0;
pub const ALTURA_ESTREITA: f32 = 48.0;

impl App {
    /// O jogo a sugerir agora.
    pub(super) fn jogo_a_sugerir(&mut self, p: &Painel) -> Option<Aberto> {
        let a = self.jogo.lock().unwrap().clone();
        if self.sugestao.dispensado.is_some() && self.sugestao.dispensado != a.as_ref().map(|a| a.id.clone()) {
            self.sugestao.dispensado = None;
        }
        a.filter(|_| self.cfg.sugerir_jogo && p.sala.is_some() && p.no_ar.is_none() && p.esperando.is_none() && self.sugestao.dispensado.is_none())
    }

    pub(super) fn sugerir_jogo(&mut self, ui: &mut Ui, area: Rect, larga: bool, a: &Aberto) {
        let resp = ui.interact(area, ui.scope_id().with("jogo aberto"), Sense::click());
        let nome = format!("Transmitir {}", a.nome);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &nome));
        let fundo = if resp.hovered() { CHUMBO } else { GRAFITE };
        ui.painter().rect_filled(area, CANTO + 2, fundo);
        ui.painter().rect_stroke(area, CANTO + 2, Stroke::new(1.0, tema().claro), StrokeKind::Inside);
        let lado = if larga { 40.0 } else { 32.0 };
        let x = if larga { area.left() + 6.0 } else { area.center().x - lado / 2.0 };
        let quadro = Rect::from_min_size(egui::pos2(x, area.center().y - lado / 2.0), vec2(lado, lado));
        self.pintar_icone(ui, quadro, a);
        let mut fechar = None;
        if larga {
            let x = quadro.right() + 10.0;
            let largura = area.right() - x - 38.0;
            cortado(ui, egui::pos2(x, area.top() + 7.0), largura, &a.nome, fonte_forte(14.5), BRANCO);
            cortado(ui, egui::pos2(x, area.top() + 29.0), largura, "Transmitir jogo", egui::FontId::proportional(13.5), tema().claro);
            let onde = Rect::from_center_size(egui::pos2(area.right() - 19.0, area.center().y), vec2(34.0, 34.0));
            let mut canto = ui.new_child(egui::UiBuilder::new().max_rect(onde).id_salt("dispensar o jogo"));
            fechar = Some(so_icone(&mut canto, Icone::Fechar, AGORA_NAO, false).clicked());
        }
        if !larga {
            // Na lateral estreita ele fica na beirada do ícone.
            let onde = Rect::from_center_size(area.right_top() + vec2(-7.0, 7.0), vec2(18.0, 18.0));
            let x = ui.interact(onde, ui.scope_id().with("dispensar o jogo"), Sense::click());
            x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, AGORA_NAO));
            ui.painter().circle_filled(onde.center(), 9.0, if x.hovered() || x.has_focus() { CHUMBO } else { PRETO });
            icones::no_centro(ui.painter(), onde.center(), 12.0, Icone::Fechar, BRANCO);
            fechar = Some(x.on_hover_text(AGORA_NAO).on_hover_cursor(egui::CursorIcon::PointingHand).clicked());
        }
        foco(ui, &resp);
        menu(&resp, |ui| {
            if opcao_do_menu(ui, Icone::Tela, "Transmitir este jogo") {
                self.transmitir_jogo(a);
            }
            if opcao_do_menu(ui, Icone::Fechar, "Agora não") {
                self.sugestao.dispensado = Some(a.id.clone());
            }
            if opcao_do_menu(ui, Icone::Mudo, "Não sugerir mais jogos") {
                self.cfg.sugerir_jogo = false;
                self.mudou_sugerir_jogo();
            }
        });
        let resp = resp.on_hover_text(nome).on_hover_cursor(egui::CursorIcon::PointingHand);
        if fechar == Some(true) {
            self.sugestao.dispensado = Some(a.id.clone());
        } else if resp.clicked() {
            self.transmitir_jogo(a);
        }
    }

    fn transmitir_jogo(&mut self, a: &Aberto) {
        let _ = self.tx.send(Evento::Transmitir(a.janela.clone(), self.qualidade()));
    }

    pub(super) fn mudou_sugerir_jogo(&self) {
        crate::jogos::LIGADO.store(self.cfg.sugerir_jogo, std::sync::atomic::Ordering::Relaxed);
        self.salvar();
    }

    fn pintar_icone(&mut self, ui: &Ui, r: Rect, a: &Aberto) {
        if a.icone.is_empty() {
            ui.painter().rect_filled(r, CANTO, PRETO);
            icones::no_centro(ui.painter(), r.center(), r.width() * 0.55, Icone::Janela, CINZA);
            return;
        }
        if self.sugestao.icone.as_ref().is_none_or(|(id, _)| *id != a.id) {
            let opcoes = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
            let imagem = egui::ColorImage::from_rgba_unmultiplied([LADO as usize; 2], &a.icone);
            self.sugestao.icone = Some((a.id.clone(), ui.ctx().load_texture("jogo", imagem, opcoes)));
        }
        if let Some((_, t)) = &self.sugestao.icone {
            egui::Image::new((t.id(), r.size())).corner_radius(CANTO).tint(Color32::WHITE).paint_at(ui, r);
        }
    }
}
