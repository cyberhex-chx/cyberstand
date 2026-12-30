//! Cores e peças comuns a todas as telas.

use super::icones::{self, Icone};
use crate::retrato::{apagada, tons, Cor, TEMA_PADRAO};
use eframe::egui::{self, vec2, Align2, Color32, CornerRadius, Frame, Margin, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui};
use std::{cell::Cell, sync::Arc};

// Tirados do logotipo da cyberhex: cinzas da barba, contorno branco. O roxo do
// chapéu é a cor padrão do `Tema`.
pub const PRETO: Color32 = Color32::from_rgb(0x0a, 0x08, 0x0d);
pub const LATERAL: Color32 = Color32::from_rgb(0x10, 0x0d, 0x14);
pub const CARVAO: Color32 = Color32::from_rgb(0x17, 0x14, 0x1c);
pub const GRAFITE: Color32 = Color32::from_rgb(0x2b, 0x26, 0x33);
pub const CHUMBO: Color32 = Color32::from_rgb(0x3a, 0x34, 0x45);
pub const CINZA: Color32 = Color32::from_rgb(0xaa, 0xa4, 0xb3);
pub const BRANCO: Color32 = Color32::from_rgb(0xf5, 0xf3, 0xf7);
/// Só para o que está ao vivo; o mesmo do ponto na bandeja.
pub const AO_VIVO: Color32 = Color32::from_rgb(0xf0, 0x35, 0x4b);
/// Fundo do selo: mais escuro, para o texto branco se ler.
pub const SELO: Color32 = Color32::from_rgb(0xc4, 0x1e, 0x3a);

/// Só para o que não tem volta.
pub const PERIGO: Color32 = Color32::from_rgb(0xb0, 0x22, 0x2c);
pub const PERIGO_VIVO: Color32 = Color32::from_rgb(0xcc, 0x2e, 0x39);
pub const PERIGO_TEXTO: Color32 = Color32::from_rgb(0xff, 0x7f, 0x86);

/// Contraste sobre o fundo do painel: o de cima é de ponto, não de texto.
pub const AO_VIVO_TEXTO: Color32 = Color32::from_rgb(0xff, 0x7f, 0x86);
pub const LIGADO: Color32 = Color32::from_rgb(0x7f, 0xd8, 0x8a);

/// Os tons da cor do app: o de fundo de botão, o dele sob o ponteiro, o de linhas,
/// ícones e texto, o que se escreve por cima dela, e um escuro que aceita branco.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tema {
    pub cheio: Color32,
    pub vivo: Color32,
    pub claro: Color32,
    pub sobre: Color32,
    pub apagado: Color32,
}

impl From<Option<Cor>> for Tema {
    fn from(c: Option<Cor>) -> Self {
        let c = c.unwrap_or(TEMA_PADRAO);
        let [cheio, vivo, claro, sobre] = tons(c).map(|[r, g, b]| Color32::from_rgb(r, g, b));
        let [r, g, b] = apagada(c);
        Self { cheio, vivo, claro, sobre: if sobre == Color32::WHITE { BRANCO } else { sobre }, apagado: Color32::from_rgb(r, g, b) }
    }
}

thread_local! {
    // Só a thread da tela desenha.
    static TEMA: Cell<Option<Tema>> = const { Cell::new(None) };
}

pub fn tema() -> Tema {
    TEMA.get().unwrap_or_else(|| None.into())
}

pub fn usar_tema(ctx: &egui::Context, cor: Option<Cor>) {
    let novo = Tema::from(cor);
    if TEMA.replace(Some(novo)) != Some(novo) {
        ctx.all_styles_mut(|s| tingir(&mut s.visuals));
        ctx.request_repaint();
    }
}

fn tingir(v: &mut egui::Visuals) {
    let t = tema();
    // Em texto e listas, onde o egui escreve por cima em branco ou em `claro`.
    v.selection.bg_fill = t.apagado;
    v.selection.stroke = Stroke::new(1.5, t.claro);
    v.hyperlink_color = t.claro;
    (v.widgets.active.bg_fill, v.widgets.active.weak_bg_fill) = (t.apagado, t.apagado);
}

/// O que se lê por cima deste fundo.
fn sobre(fundo: Color32) -> Color32 {
    let t = tema();
    if fundo == t.cheio || fundo == t.vivo { t.sobre } else { BRANCO }
}

/// Controle deslizante com o trecho preenchido na cor exata do app.
pub fn deslizante(ui: &mut Ui, s: egui::Slider) -> Response {
    let antes = std::mem::replace(&mut ui.visuals_mut().selection.bg_fill, tema().cheio);
    let r = ui.add(s.trailing_fill(true));
    ui.visuals_mut().selection.bg_fill = antes;
    r
}

pub const FORTE: &str = "forte";
pub const CANTO: u8 = 6;

pub fn fonte_forte(tamanho: f32) -> egui::FontId {
    egui::FontId::new(tamanho, egui::FontFamily::Name(FORTE.into()))
}

pub fn forte(t: impl Into<String>, tamanho: f32) -> RichText {
    RichText::new(t).font(fonte_forte(tamanho))
}

pub fn fraco(t: impl Into<String>) -> RichText {
    RichText::new(t).color(CINZA).small()
}

pub fn paragrafo(ui: &mut Ui, t: impl Into<String>) -> Response {
    ui.add(egui::Label::new(fraco(t)).wrap())
}

pub fn vestir(ctx: &egui::Context) {
    let mut fontes = egui::FontDefinitions::default();
    let texto: &[u8] = include_bytes!("../../marca/fontes/JetBrainsMono-Texto.ttf");
    let titulo: &[u8] = include_bytes!("../../marca/fontes/JetBrainsMono-Forte.ttf");
    for (nome, bytes) in [("texto", texto), (FORTE, titulo)] {
        // De largura fixa, ela ocupa mais que as outras no mesmo tamanho.
        let menor = egui::FontTweak { scale: 0.88, ..Default::default() };
        fontes.font_data.insert(nome.into(), Arc::new(egui::FontData::from_static(bytes).tweak(menor)));
    }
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
    v.menu_corner_radius = CornerRadius::same(CANTO);
    for (w, cor) in [(&mut v.widgets.inactive, GRAFITE), (&mut v.widgets.hovered, CHUMBO), (&mut v.widgets.active, GRAFITE), (&mut v.widgets.open, CHUMBO)] {
        w.bg_fill = cor;
        w.weak_bg_fill = cor;
        w.corner_radius = CornerRadius::same(CANTO);
        w.bg_stroke = Stroke::NONE;
        w.expansion = 0.0;
    }
    // Só aparece nos campos de texto: nos botões tem a cor do fundo deles.
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, GRAFITE);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, CHUMBO);
    tingir(&mut v);
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(12.0, 7.0);
        s.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(15.5));
        s.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(15.5));
        s.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(13.5));
    });
}

/// Contorno de foco do teclado, igual em todas as peças.
pub fn foco(ui: &Ui, r: &Response) {
    if r.has_focus() {
        ui.painter().rect_stroke(r.rect, CANTO, Stroke::new(2.0, BRANCO), StrokeKind::Inside);
    }
}

fn botao(ui: &mut Ui, icone: Option<Icone>, t: &str, cor: Color32, apontado: Color32) -> Response {
    let letra = sobre(cor);
    let texto = ui.painter().layout_no_wrap(t.into(), fonte_forte(15.0), letra);
    let extra = if icone.is_some() { 26.0 } else { 0.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(texto.size().x + extra + 28.0, 38.0), Sense::click());
    let ativo = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ativo, t));
    ui.painter().rect_filled(r, CANTO, if resp.hovered() && ativo { apontado } else { cor });
    let mut x = r.left() + 14.0;
    if let Some(i) = icone {
        icones::no_centro(ui.painter(), egui::pos2(x + 9.0, r.center().y), 18.0, i, letra);
        x += extra;
    }
    ui.painter().galley(egui::pos2(x, r.center().y - texto.size().y / 2.0), texto, letra);
    foco(ui, &resp);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A ação mais importante da tela.
pub fn principal(ui: &mut Ui, icone: Option<Icone>, t: &str) -> Response {
    botao(ui, icone, t, tema().cheio, tema().vivo)
}

pub fn secundario(ui: &mut Ui, icone: Option<Icone>, t: &str) -> Response {
    botao(ui, icone, t, GRAFITE, CHUMBO)
}

/// O que não tem volta.
pub fn perigoso(ui: &mut Ui, icone: Option<Icone>, t: &str) -> Response {
    botao(ui, icone, t, PERIGO, PERIGO_VIVO)
}

/// Ocupa o que sobrar da linha, com o texto no meio.
pub fn largo(ui: &mut Ui, icone: Icone, t: &str, destaque: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    let ativo = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ativo, t));
    let (cor, apontado) = if destaque && ativo { (tema().cheio, tema().vivo) } else { (GRAFITE, CHUMBO) };
    ui.painter().rect_filled(r, CANTO, if resp.hovered() && ativo { apontado } else { cor });
    let letra = sobre(cor);
    let texto = ui.painter().layout_no_wrap(t.into(), fonte_forte(15.0), letra);
    let x = r.center().x - (texto.size().x + 26.0) / 2.0;
    icones::no_centro(ui.painter(), egui::pos2(x + 9.0, r.center().y), 18.0, icone, letra);
    ui.painter().galley(egui::pos2(x + 26.0, r.center().y - texto.size().y / 2.0), texto, letra);
    foco(ui, &resp);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Como `so_icone`, mas com fundo, para ficar ao lado de `largo`.
pub fn quadrado(ui: &mut Ui, icone: Icone, nome: &str, destaque: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(40.0, 36.0), Sense::click());
    let ativo = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ativo, nome));
    let (cor, apontado) = if destaque { (tema().cheio, tema().vivo) } else { (GRAFITE, CHUMBO) };
    ui.painter().rect_filled(r, CANTO, if resp.hovered() && ativo { apontado } else { cor });
    icones::no_centro(ui.painter(), r.center(), 19.0, icone, sobre(cor));
    foco(ui, &resp);
    resp.on_hover_text(nome).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Só o ícone; o nome aparece ao parar o ponteiro e para leitores de tela.
pub fn so_icone(ui: &mut Ui, icone: Icone, nome: &str, ligado: bool) -> Response {
    icone_solto(ui, icone, nome, ligado, false)
}

pub fn so_icone_perigoso(ui: &mut Ui, icone: Icone, nome: &str, ligado: bool) -> Response {
    icone_solto(ui, icone, nome, ligado, true)
}

fn icone_solto(ui: &mut Ui, icone: Icone, nome: &str, ligado: bool, perigo: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(36.0, 34.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, ligado, nome));
    let fundo = match (ligado, resp.hovered()) {
        (true, _) | (_, true) if perigo => PERIGO,
        (true, _) => tema().cheio,
        (_, true) => CHUMBO,
        _ => Color32::TRANSPARENT,
    };
    ui.painter().rect_filled(r, CANTO, fundo);
    let cor = if perigo && fundo == Color32::TRANSPARENT { PERIGO_TEXTO } else { sobre(fundo) };
    icones::no_centro(ui.painter(), r.center(), 20.0, icone, cor);
    foco(ui, &resp);
    resp.on_hover_text(nome).on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn chave(ui: &mut Ui, ligada: &mut bool, nome: &str) -> Response {
    let (r, mut resp) = ui.allocate_exact_size(vec2(44.0, 24.0), Sense::click());
    if resp.clicked() {
        *ligada = !*ligada;
        resp.mark_changed();
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *ligada, nome));
    let t = ui.ctx().animate_bool(resp.id, *ligada);
    let fundo = if *ligada { tema().cheio } else { CHUMBO };
    ui.painter().rect_filled(r, 12, fundo);
    ui.painter().circle_filled(egui::pos2(egui::lerp(r.left() + 12.0..=r.right() - 12.0, t), r.center().y), 8.5, sobre(fundo));
    if resp.has_focus() {
        ui.painter().rect_stroke(r.expand(2.0), 13, Stroke::new(2.0, BRANCO), StrokeKind::Outside);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Alternador entre poucas opções, como abas.
pub fn abas<T: PartialEq + Copy>(ui: &mut Ui, atual: &mut T, opcoes: &[(T, Icone, String)]) {
    Frame::new().fill(PRETO).corner_radius(CANTO + 3).inner_margin(Margin::same(3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for (v, i, t) in opcoes {
                let ligada = *atual == *v;
                let r = botao(ui, Some(*i), t, if ligada { GRAFITE } else { PRETO }, if ligada { GRAFITE } else { CARVAO });
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, ligada, t));
                if r.clicked() {
                    *atual = *v;
                }
            }
        });
    });
}

/// Menu do botão direito. Só fecha ao clicar fora ou numa opção, para o volume
/// poder ser arrastado.
pub fn menu(r: &Response, conteudo: impl FnOnce(&mut Ui)) {
    egui::Popup::context_menu(r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(252.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        conteudo(ui);
    });
}

/// Uma linha de `menu`. Escolher fecha o menu.
pub fn opcao_do_menu(ui: &mut Ui, icone: Icone, t: &str) -> bool {
    linha_do_menu(ui, icone, t, BRANCO, tema().cheio)
}

pub fn opcao_perigosa(ui: &mut Ui, icone: Icone, t: &str) -> bool {
    linha_do_menu(ui, icone, t, PERIGO_TEXTO, PERIGO)
}

fn linha_do_menu(ui: &mut Ui, icone: Icone, t: &str, cor: Color32, fundo: Color32) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, true, t));
    let apontada = resp.hovered() || resp.has_focus();
    if apontada {
        ui.painter().rect_filled(r, CANTO, fundo);
    }
    let cor = if apontada { sobre(fundo) } else { cor };
    icones::no_centro(ui.painter(), egui::pos2(r.left() + 18.0, r.center().y), 17.0, icone, cor);
    ui.painter().text(egui::pos2(r.left() + 36.0, r.center().y), Align2::LEFT_CENTER, t, egui::FontId::proportional(15.0), cor);
    let sim = resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
    if sim {
        ui.close();
    }
    sim
}

/// Faixa no alto do conteúdo. O que não é escolha da pessoa vai com contorno claro.
pub fn faixa(ui: &mut Ui, borda: Color32, conteudo: impl FnOnce(&mut Ui)) {
    Frame::new().fill(CARVAO).stroke(Stroke::new(1.0, borda)).corner_radius(CANTO).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        conteudo(ui);
    });
}

pub fn aviso(ui: &mut Ui, t: &str) {
    faixa(ui, BRANCO, |ui| {
        ui.horizontal(|ui| {
            ui.label(forte("!", 18.0));
            ui.add(egui::Label::new(t).wrap());
        });
    });
}

/// Texto numa linha só, cortado com reticências para caber.
pub fn cortado(ui: &Ui, onde: egui::Pos2, largura: f32, t: &str, fonte: egui::FontId, cor: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(t.into(), fonte, cor);
    job.wrap = egui::text::TextWrapping::truncate_at_width(largura);
    let g = ui.painter().layout_job(job);
    ui.painter().galley(onde, g, cor);
}

/// `cortado` a partir do meio da altura.
pub fn cortado_no_meio(ui: &Ui, onde: egui::Pos2, largura: f32, t: &str, fonte: egui::FontId, cor: Color32) {
    let altura = ui.painter().layout_no_wrap("X".into(), fonte.clone(), cor).size().y;
    cortado(ui, onde - vec2(0.0, altura / 2.0), largura, t, fonte, cor);
}

/// Encaixa uma imagem no retângulo sem distorcer.
pub fn encaixar(r: Rect, tamanho: egui::Vec2) -> Rect {
    let k = (r.width() / tamanho.x.max(1.0)).min(r.height() / tamanho.y.max(1.0));
    Rect::from_center_size(r.center(), tamanho * k)
}
