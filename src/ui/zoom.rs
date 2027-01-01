//! Aproximar a imagem de uma transmissão assistida: a roda do mouse ou a pinça dão
//! zoom onde o ponteiro está, e arrastar passeia por ela. Só muda o que se vê aqui.
//! Na página é o mesmo: `Fonte.aproximar`, em `web/index.html`.

use super::{pecas::secundario, App, Icone};
use crate::sala::Transmissao;
use eframe::egui::{self, pos2, vec2, Pos2, Rect, Response, Ui, Vec2};

pub const MAXIMO: f32 = 8.0;
/// Cada clique em "Aproximar".
pub const PASSO: f32 = 1.5;
/// Um estalo da roda dá uns 80 pontos: cerca de 20%, como na página.
const RODA: f32 = 0.0025;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Zoom {
    pub vezes: f32,
    /// O ponto da imagem, de 0 a 1, que fica no meio do espaço dela.
    meio: Vec2,
}

impl Default for Zoom {
    fn default() -> Self {
        Self { vezes: 1.0, meio: Vec2::splat(0.5) }
    }
}

impl Zoom {
    /// Onde fica a imagem inteira, que sem zoom ocuparia `base` no espaço `area`.
    pub fn lugar(&self, area: Rect, base: Rect) -> Rect {
        let tam = base.size() * self.vezes;
        // Sem passar da borda; no lado em que ela cabe toda, fica no centro.
        let eixo = |meio: f32, tam: f32, area: f32| {
            let metade = area / tam.max(1.0) / 2.0;
            if metade >= 0.5 { 0.5 } else { meio.clamp(metade, 1.0 - metade) }
        };
        let meio = vec2(eixo(self.meio.x, tam.x, area.width()), eixo(self.meio.y, tam.y, area.height()));
        Rect::from_min_size(area.center() - meio * tam, tam)
    }

    /// Muda o zoom sem tirar do lugar o que está em `em`.
    pub fn aproximar(&mut self, area: Rect, base: Rect, fator: f32, em: Pos2) {
        let antes = self.lugar(area, base);
        self.vezes = (self.vezes * fator).clamp(1.0, MAXIMO);
        let tam = base.size() * self.vezes;
        self.guardar(area, base, em - (em - antes.min) / antes.size() * tam);
    }

    pub fn arrastar(&mut self, area: Rect, base: Rect, quanto: Vec2) {
        let min = self.lugar(area, base).min + quanto;
        self.guardar(area, base, min);
    }

    /// Fica com o canto da imagem em `min`, ou o mais perto que dá: arrastar além
    /// da borda não pode acumular.
    fn guardar(&mut self, area: Rect, base: Rect, min: Pos2) {
        let tam = base.size() * self.vezes;
        self.meio = (area.center() - min) / tam;
        self.meio = (area.center() - self.lugar(area, base).min) / tam;
    }

    /// Por volta de 1 é como se não houvesse: arrastar e os avisos ficam como sempre.
    pub fn ligado(&self) -> bool {
        self.vezes > 1.01
    }
}

impl App {
    /// Lê a roda, a pinça e o arrasto sobre uma transmissão, e diz onde fica a imagem dela.
    pub(super) fn cuidar_do_zoom(&mut self, ui: &Ui, fundo: &Response, ponteiro: bool, base: Rect, t: &Transmissao) -> Rect {
        let (area, mut z) = (fundo.rect, self.zooms.get(&t.id).copied().unwrap_or_default());
        // No meio de um risco, a imagem não sai de baixo da caneta.
        let riscando = self.rabiscando(t) && ui.input(|i| i.pointer.any_down());
        if let Some(em) = ui.ctx().pointer_latest_pos().filter(|_| ponteiro && !riscando) {
            let fator = ui.input(|i| i.zoom_delta() * (i.smooth_scroll_delta().y * RODA).exp());
            if fator != 1.0 {
                z.aproximar(area, base, fator, em);
            }
        }
        if z.ligado() && fundo.dragged() {
            z.arrastar(area, base, fundo.drag_delta());
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        // Guarda também o que mal começou: a roda chega aos poucos, em vários quadros.
        if z.vezes > 1.0 {
            self.zooms.insert(t.id.clone(), z);
        } else {
            self.zooms.remove(&t.id);
        }
        z.lugar(area, base)
    }

    pub(super) fn com_zoom(&self, t: &Transmissao) -> bool {
        self.zooms.get(&t.id).is_some_and(Zoom::ligado)
    }

    /// Quanto está aproximada; um clique volta ao normal.
    pub(super) fn placa_do_zoom(&mut self, ui: &mut Ui, r: Rect, t: &Transmissao) {
        let Some(z) = self.zooms.get(&t.id).filter(|z| z.ligado()) else { return };
        // Embaixo da latência, que fica no mesmo canto.
        let onde = Rect::from_min_size(r.min + vec2(8.0, if self.cfg.latencia { 42.0 } else { 8.0 }), vec2(110.0, 36.0));
        let mut canto = ui.new_child(egui::UiBuilder::new().max_rect(onde).id_salt(("zoom", &t.id)).layout(egui::Layout::left_to_right(egui::Align::Center)));
        if secundario(&mut canto, Some(Icone::Fechar), &format!("{:.0}%", z.vezes * 100.0)).on_hover_text("Tirar o zoom").clicked() {
            self.zooms.remove(&t.id);
        }
    }
}

/// A parte de `imagem` que aparece em `area`, e qual pedaço dela é, de 0 a 1.
pub fn a_vista(area: Rect, imagem: Rect) -> (Rect, Rect) {
    let v = imagem.intersect(area);
    let em = |p: Pos2| pos2((p.x - imagem.left()) / imagem.width(), (p.y - imagem.top()) / imagem.height());
    (v, Rect::from_min_max(em(v.min), em(v.max)))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn perto(a: Rect, b: Rect) {
        assert!((a.min - b.min).length() < 0.01 && (a.max - b.max).length() < 0.01, "{a:?} {b:?}");
    }

    #[test]
    fn zoom_segue_o_ponteiro_e_nao_passa_da_borda() {
        // Uma imagem 16:9 num espaço mais alto, com faixas em cima e embaixo.
        let area = Rect::from_min_size(pos2(100.0, 50.0), vec2(1600.0, 1200.0));
        let base = Rect::from_min_size(pos2(100.0, 200.0), vec2(1600.0, 900.0));
        let mut z = Zoom::default();
        perto(z.lugar(area, base), base);
        let em = pos2(500.0, 600.0);
        let fracao = |r: Rect| (em - r.min) / r.size();
        z.aproximar(area, base, 2.0, em);
        let r = z.lugar(area, base);
        assert_eq!(r.size(), base.size() * 2.0);
        assert!((fracao(r) - fracao(base)).length() < 0.001, "o que estava sob o ponteiro continua ali");
        z.arrastar(area, base, vec2(9000.0, 9000.0));
        assert_eq!(z.lugar(area, base).min, area.min);
        // Arrastou demais: voltar responde na hora.
        z.arrastar(area, base, vec2(-10.0, 0.0));
        perto(z.lugar(area, base), Rect::from_min_size(area.min - vec2(10.0, 0.0), base.size() * 2.0));
        // Com pouco zoom ela ainda cabe na altura, e fica no centro.
        let mut z = Zoom::default();
        z.aproximar(area, base, 1.2, pos2(100.0, 200.0));
        assert!((z.lugar(area, base).center().y - area.center().y).abs() < 0.01);
        z.aproximar(area, base, 100.0, em);
        assert_eq!(z.vezes, MAXIMO);
        z.aproximar(area, base, 0.001, em);
        assert!(!z.ligado());
        perto(z.lugar(area, base), base);
    }

    #[test]
    fn so_se_desenha_o_que_aparece() {
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 100.0));
        let (v, parte) = a_vista(area, Rect::from_min_size(pos2(-100.0, -50.0), vec2(400.0, 200.0)));
        assert_eq!(v, area);
        assert_eq!(parte, Rect::from_min_max(pos2(0.25, 0.25), pos2(0.5, 0.75)));
    }
}
