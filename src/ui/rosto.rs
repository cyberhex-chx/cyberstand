//! O rosto de cada pessoa: um círculo com o avatar ou a inicial, com a borda na
//! cor que ela escolheu. E a janela em que se escolhe o próprio.

use super::{icones::Icone, pecas::*, App};
use crate::{
    config::Guardada,
    retrato::{self, legivel, Cor, Retrato, Rosto},
    sala::{Evento, Painel, Transmissao, MINHA},
};
use anyhow::Result;
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, Frame, Margin, Pos2, Rect, Response, Sense, Stroke, StrokeKind, TextureHandle, Ui, Vec2};
use image::DynamicImage;
use std::{
    collections::HashMap,
    sync::{
        mpsc::{Receiver, TryRecvError},
        Arc,
    },
};

/// Fundo de quem não tem avatar, conforme o nome. A página usa as mesmas.
const FUNDOS: [Cor; 6] = [[0x70, 0x20, 0x90], [0x3d, 0x4f, 0x9e], [0x1f, 0x6b, 0x75], [0x8a, 0x2f, 0x5c], [0x8a, 0x4b, 0x1f], [0x3f, 0x6b, 0x35]];
/// Oferecidas na janela do perfil; qualquer outra se escolhe em "Outra cor".
const CORES: [(Cor, &str); 8] = [
    ([0xc1, 0x8a, 0xe0], "Lilás"),
    ([0x8a, 0xa8, 0xff], "Azul"),
    ([0x5c, 0xd0, 0xd6], "Turquesa"),
    ([0x7f, 0xd8, 0x8a], "Verde"),
    ([0xf2, 0xd0, 0x5c], "Amarelo"),
    ([0xff, 0xa0, 0x5c], "Laranja"),
    ([0xff, 0x7f, 0x86], "Vermelho"),
    ([0xff, 0x8f, 0xc8], "Rosa"),
];

fn cor32([r, g, b]: Cor) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub fn cor_do_nome(r: &Rosto) -> Color32 {
    r.cor.map_or(BRANCO, |c| cor32(legivel(c)))
}

/// A foto em círculo, com a beirada suave. Uma imagem comum seria encaixada nos
/// pixels da tela e, pequena, sairia do centro da borda colorida.
fn disco(foto: egui::TextureId, centro: Pos2, raio: f32, suave: f32) -> egui::Mesh {
    const LADOS: u32 = 48;
    let mut m = egui::Mesh::with_texture(foto);
    let mut ponto = |d: Vec2, color| m.vertices.push(egui::epaint::Vertex { pos: centro + d, uv: pos2(0.5, 0.5) + d / (raio * 2.0), color });
    ponto(Vec2::ZERO, Color32::WHITE);
    for i in 0..LADOS {
        let d = Vec2::angled(i as f32 * std::f32::consts::TAU / LADOS as f32);
        ponto(d * (raio - suave), Color32::WHITE);
        ponto(d * (raio + suave), Color32::TRANSPARENT);
    }
    for i in 0..LADOS {
        let (a, b) = (1 + i * 2, 1 + (i + 1) % LADOS * 2);
        m.add_triangle(0, a, b);
        m.add_triangle(a, a + 1, b);
        m.add_triangle(b, a + 1, b + 1);
    }
    m
}

/// Alguém assistindo a uma transmissão.
#[derive(Clone)]
pub struct Quem {
    /// "Você", para nós.
    pub rotulo: String,
    pub nome: String,
    pub rosto: Rosto,
}

/// Os avatares já na placa de vídeo.
#[derive(Default)]
pub struct Rostos(HashMap<String, TextureHandle>);

impl Rostos {
    pub fn preparar<'a>(&mut self, ctx: &egui::Context, avatares: impl Iterator<Item = &'a Arc<Retrato>> + Clone) {
        self.0.retain(|h, _| avatares.clone().any(|a| a.hash == *h));
        for a in avatares {
            self.0.entry(a.hash.clone()).or_insert_with(|| {
                let lado = retrato::LADO as usize;
                // Quase sempre aparece bem menor que 256: sem isto ficaria serrilhado.
                let opcoes = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
                ctx.load_texture("avatar", egui::ColorImage::from_rgb([lado, lado], &a.rgb), opcoes)
            });
        }
    }

    pub fn pintar(&self, ui: &Ui, centro: Pos2, raio: f32, nome: &str, rosto: &Rosto) {
        let mut dentro = raio;
        if let Some(c) = rosto.cor {
            ui.painter().circle_filled(centro, raio, cor32(legivel(c)));
            dentro -= (raio * 0.13).clamp(1.5, 4.0);
        }
        if let Some(t) = self.0.get(&rosto.avatar) {
            ui.painter().add(disco(t.id(), centro, dentro, 0.5 / ui.ctx().pixels_per_point()));
            return;
        }
        let n = nome.trim();
        ui.painter().circle_filled(centro, dentro, cor32(FUNDOS[n.chars().map(|c| c as usize).sum::<usize>() % FUNDOS.len()]));
        let inicial = n.chars().next().unwrap_or('?').to_uppercase().to_string();
        // Pelo centro do desenho da letra, e não do espaço que ela ocupa no texto:
        // no P e no L a sobra de um dos lados a tiraria do meio.
        let tamanho = (dentro * 1.05).round();
        // Medida bem maior: na pequena, as beiradas arredondadas ao pixel a deslocariam.
        let meio = ui.painter().layout_no_wrap(inicial.clone(), fonte_forte(tamanho * 4.0), BRANCO).mesh_bounds.center().to_vec2() / 4.0;
        ui.painter().text(centro - meio, Align2::LEFT_TOP, inicial, fonte_forte(tamanho), BRANCO);
    }

    pub fn mostrar(&self, ui: &mut Ui, raio: f32, nome: &str, rosto: &Rosto) -> Response {
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(raio * 2.0), Sense::hover());
        self.pintar(ui, r.center(), raio, nome, rosto);
        resp
    }

    /// Quem assiste, em círculos sobrepostos; ao parar o ponteiro, os nomes.
    /// `fundo` separa um do outro.
    pub fn plateia(&self, ui: &mut Ui, quem: &[Quem], raio: f32, cabem: usize, fundo: Color32) -> Option<Response> {
        if quem.is_empty() {
            return None;
        }
        let (n, resto) = (quem.len().min(cabem), quem.len().saturating_sub(cabem));
        let mais = (resto > 0).then(|| ui.painter().layout_no_wrap(format!("+{resto}"), fonte_forte((raio * 1.3).clamp(12.0, 15.0)), CINZA));
        let largura = largura_da_plateia(quem.len(), raio, cabem) + mais.as_ref().map_or(0.0, |g| g.size().x + 4.0);
        let (r, resp) = ui.allocate_exact_size(vec2(largura, raio * 2.0 + 3.0), Sense::hover());
        for (i, q) in quem.iter().take(n).enumerate() {
            let c = pos2(r.left() + raio + 1.5 + i as f32 * raio * 1.5, r.center().y);
            ui.painter().circle_filled(c, raio + 1.5, fundo);
            self.pintar(ui, c, raio, &q.nome, &q.rosto);
        }
        if let Some(g) = mais {
            ui.painter().galley(pos2(r.right() - g.size().x, r.center().y - g.size().y / 2.0), g, CINZA);
        }
        let nomes = format!("Assistindo: {}", enumerar(quem));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &nomes));
        Some(resp.on_hover_text(nomes))
    }
}

/// Sem contar o "+3".
fn largura_da_plateia(quantos: usize, raio: f32, cabem: usize) -> f32 {
    (quantos.min(cabem) as f32 - 1.0) * raio * 1.5 + raio * 2.0 + 3.0
}

fn enumerar(quem: &[Quem]) -> String {
    let v: Vec<&str> = quem.iter().map(|q| q.rotulo.as_str()).collect();
    match v.split_last() {
        Some((u, resto)) if !resto.is_empty() => format!("{} e {u}", resto.join(", ")),
        _ => v.join(""),
    }
}

/// O quadrado que vira avatar, em pixels da imagem original.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Quadrado {
    canto: Vec2,
    lado: f32,
}

impl Quadrado {
    /// O maior que cabe, no meio.
    fn novo(imagem: Vec2) -> Self {
        let lado = imagem.min_elem();
        Self { canto: (imagem - Vec2::splat(lado)) / 2.0, lado }
    }

    fn menor(imagem: Vec2) -> f32 {
        (imagem.min_elem() * 0.05).max(16.0).min(imagem.min_elem())
    }

    fn mover(&mut self, d: Vec2, imagem: Vec2) {
        self.canto = (self.canto + d).clamp(Vec2::ZERO, imagem - Vec2::splat(self.lado));
    }

    /// Muda o tamanho sem sair do lugar, encostando na borda se preciso.
    fn lado(&mut self, lado: f32, imagem: Vec2) {
        let lado = lado.clamp(Self::menor(imagem), imagem.min_elem());
        self.canto += Vec2::splat((self.lado - lado) / 2.0);
        self.lado = lado;
        self.mover(Vec2::ZERO, imagem);
    }

    /// Arrasta um dos cantos até `p`; o oposto fica parado.
    fn esticar(&mut self, direita: bool, baixo: bool, p: Vec2, imagem: Vec2) {
        let preso = self.canto + vec2(if direita { 0.0 } else { self.lado }, if baixo { 0.0 } else { self.lado });
        let (dx, dy) = (if direita { p.x - preso.x } else { preso.x - p.x }, if baixo { p.y - preso.y } else { preso.y - p.y });
        let cabe = (if direita { imagem.x - preso.x } else { preso.x }).min(if baixo { imagem.y - preso.y } else { preso.y });
        self.lado = dx.max(dy).max(Self::menor(imagem)).min(cabe);
        self.canto = preso - vec2(if direita { 0.0 } else { self.lado }, if baixo { 0.0 } else { self.lado });
    }
}

struct Recorte {
    imagem: DynamicImage,
    textura: TextureHandle,
    q: Quadrado,
}

impl Recorte {
    fn tamanho(&self) -> Vec2 {
        vec2(self.imagem.width() as f32, self.imagem.height() as f32)
    }

    fn mostrar(&mut self, ui: &mut Ui, largura: f32) {
        let imagem = self.tamanho();
        let (area, _) = ui.allocate_exact_size(vec2(largura, (largura * 0.8).min(320.0)), Sense::hover());
        ui.painter().rect_filled(area, CANTO, PRETO);
        let foto = encaixar(area, imagem);
        let k = foto.width() / imagem.x;
        egui::Image::new((self.textura.id(), foto.size())).paint_at(ui, foto);
        let na_tela = |q: &Quadrado| Rect::from_min_size(foto.min + q.canto * k, Vec2::splat(q.lado * k));

        let meio = ui.interact(na_tela(&self.q), ui.scope_id().with("quadrado"), Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab);
        if meio.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            self.q.mover(meio.drag_delta() / k, imagem);
        }
        for (direita, baixo) in [(false, false), (true, false), (false, true), (true, true)] {
            let r = na_tela(&self.q);
            let p = pos2(if direita { r.right() } else { r.left() }, if baixo { r.bottom() } else { r.top() });
            let cursor = if direita == baixo { egui::CursorIcon::ResizeNwSe } else { egui::CursorIcon::ResizeNeSw };
            let c = ui.interact(Rect::from_center_size(p, Vec2::splat(26.0)), ui.scope_id().with(("canto", direita, baixo)), Sense::drag()).on_hover_cursor(cursor);
            if let (true, Some(p)) = (c.dragged(), c.interact_pointer_pos()) {
                self.q.esticar(direita, baixo, (p - foto.min) / k, imagem);
            }
        }
        if ui.rect_contains_pointer(area) {
            let roda = ui.input(|i| i.smooth_scroll_delta().y);
            if roda != 0.0 {
                self.q.lado(self.q.lado * (-roda * 0.003).exp(), imagem);
            }
        }
        let r = na_tela(&self.q);
        let escuro = Color32::from_black_alpha(165);
        for fora in [foto.with_max_y(r.top()), foto.with_min_y(r.bottom()), Rect::from_min_max(pos2(foto.left(), r.top()), r.left_bottom()), Rect::from_min_max(r.right_top(), pos2(foto.right(), r.bottom()))] {
            ui.painter().rect_filled(fora, 0, escuro);
        }
        // O que fica fora do círculo não aparece no app.
        ui.painter().circle_stroke(r.center(), r.width() / 2.0, Stroke::new(1.0, Color32::from_white_alpha(150)));
        ui.painter().rect_stroke(r, 0, Stroke::new(2.0, BRANCO), StrokeKind::Middle);
        for p in [r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()] {
            ui.painter().rect(Rect::from_center_size(p, Vec2::splat(11.0)), 2, BRANCO, Stroke::new(1.0, PRETO), StrokeKind::Outside);
        }
    }

    /// Como vai ficar.
    fn previa(&self, ui: &mut Ui, raio: f32, cor: Option<Cor>) {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(raio * 2.0), Sense::hover());
        let mut dentro = raio;
        if let Some(c) = cor {
            ui.painter().circle_filled(r.center(), raio, cor32(legivel(c)));
            dentro -= (raio * 0.13).clamp(1.5, 4.0);
        }
        let (t, d) = (self.tamanho(), Rect::from_center_size(r.center(), Vec2::splat(dentro * 2.0)));
        let uv = Rect::from_min_size((self.q.canto / t).to_pos2(), Vec2::splat(self.q.lado) / t);
        egui::Image::new((self.textura.id(), d.size())).uv(uv).corner_radius(CornerRadius::same(dentro.ceil() as u8)).paint_at(ui, d);
    }
}

/// De quem são a foto e a cor na janela: nossas, ou da sala com este código.
pub type Dono = Option<String>;

#[derive(Default)]
pub struct Perfil {
    pub dono: Dono,
    /// A imagem que a pessoa está escolhendo; `None` dentro é desistência.
    abrindo: Option<Receiver<Option<Result<DynamicImage>>>>,
    recorte: Option<Recorte>,
    erro: Option<String>,
    /// Tom e intensidade, de 0 a 1. Guardados à parte porque o cinza não tem tom.
    outra_cor: Option<(f32, f32)>,
}

impl Perfil {
    pub fn da_sala(segredo: String) -> Self {
        Self { dono: Some(segredo), ..Default::default() }
    }

    /// Fora da thread da tela: o seletor do sistema fica aberto o quanto a pessoa quiser.
    fn procurar(&mut self, ctx: &egui::Context, caminho: Option<std::path::PathBuf>) {
        let (tx, rx) = std::sync::mpsc::channel();
        (self.abrindo, self.erro) = (Some(rx), None);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let escolher = || rfd::FileDialog::new().set_title("Escolha a foto").add_filter("Imagens", &["png", "jpg", "jpeg", "webp", "gif", "bmp"]).pick_file();
            let _ = tx.send(caminho.or_else(escolher).map(|p| retrato::abrir(&p)));
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        });
    }

    pub fn recortar(&mut self, ctx: &egui::Context, imagem: DynamicImage) {
        let p = imagem.thumbnail(1024, 1024).into_rgba8();
        let c = egui::ColorImage::from_rgba_unmultiplied([p.width() as usize, p.height() as usize], &p);
        let textura = ctx.load_texture("recorte", c, egui::TextureOptions::LINEAR);
        let q = Quadrado::novo(vec2(imagem.width() as f32, imagem.height() as f32));
        self.recorte = Some(Recorte { imagem, textura, q });
    }
}

fn amostra(ui: &mut Ui, cor: Option<Cor>, nome: &str, atual: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, atual, nome));
    match cor {
        Some(c) => {
            ui.painter().circle_filled(r.center(), 11.0, cor32(c));
        }
        None => {
            ui.painter().circle_stroke(r.center(), 10.5, Stroke::new(1.5, CINZA));
            ui.painter().line_segment([r.center() + vec2(-7.0, 7.0), r.center() + vec2(7.0, -7.0)], Stroke::new(1.5, CINZA));
        }
    }
    if atual || resp.has_focus() {
        ui.painter().circle_stroke(r.center(), 14.5, Stroke::new(2.0, BRANCO));
    }
    resp.on_hover_text(nome).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Faixa em degradê com um marcador; as setas também o movem.
fn barra_de_cor(ui: &mut Ui, nome: &str, largura: f32, v: &mut f32, cor: impl Fn(f32) -> Color32) -> bool {
    ui.label(fraco(nome));
    let (r, resp) = ui.allocate_exact_size(vec2(largura, 24.0), Sense::click_and_drag());
    let faixa = r.shrink2(vec2(9.0, 5.0));
    let antes = *v;
    if let Some(p) = resp.interact_pointer_pos() {
        *v = ((p.x - faixa.left()) / faixa.width()).clamp(0.0, 1.0);
    }
    if resp.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
        let passo = ui.input(|i| i.num_presses(egui::Key::ArrowRight) as f32 - i.num_presses(egui::Key::ArrowLeft) as f32);
        *v = (*v + passo * 0.02).clamp(0.0, 1.0);
    }
    resp.widget_info(|| egui::WidgetInfo::slider(true, *v as f64 * 100.0, nome));
    let mut m = egui::Mesh::default();
    for i in 0..=36u32 {
        let x = i as f32 / 36.0;
        for y in [faixa.top(), faixa.bottom()] {
            m.colored_vertex(pos2(egui::lerp(faixa.x_range(), x), y), cor(x));
        }
        if i > 0 {
            let n = i * 2;
            m.add_triangle(n - 2, n - 1, n);
            m.add_triangle(n - 1, n, n + 1);
        }
    }
    ui.painter().add(m);
    let c = pos2(egui::lerp(faixa.x_range(), *v), r.center().y);
    ui.painter().circle(c, 9.0, cor(*v), Stroke::new(2.5, BRANCO));
    if resp.has_focus() {
        ui.painter().rect_stroke(r, CANTO, Stroke::new(2.0, BRANCO), StrokeKind::Outside);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    *v != antes
}

/// As cores prontas e, depois de "Outra cor", as barras. `nenhuma` é a de quem não
/// escolheu: sem cor para uma pessoa, a do app para um tema.
pub(super) fn paleta(ui: &mut Ui, cor: &mut Option<Cor>, outra: &mut Option<(f32, f32)>, largura: f32, nenhuma: (Option<Cor>, &str)) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if amostra(ui, nenhuma.0, nenhuma.1, cor.is_none()) {
            *cor = None;
        }
        for (c, nome) in CORES {
            if amostra(ui, Some(c), nome, *cor == Some(c)) {
                *cor = Some(c);
            }
        }
    });
    if let Some((tom, forca)) = outra {
        let de = |t: f32, f: f32| Color32::from(egui::ecolor::Hsva::new(t, f, 1.0, 1.0));
        if barra_de_cor(ui, "Tom", largura, tom, |x| de(x, 1.0)) | barra_de_cor(ui, "Intensidade", largura, forca, |x| de(*tom, x)) {
            let c = de(*tom, *forca);
            *cor = Some([c.r(), c.g(), c.b()]);
        }
    }
}

pub(super) fn botao_outra_cor(ui: &mut Ui, cor: Option<Cor>, outra: &mut Option<(f32, f32)>) {
    if outra.is_none() && secundario(ui, None, "Outra cor").clicked() {
        let h = egui::ecolor::Hsva::from(cor32(cor.unwrap_or(CORES[0].0)));
        *outra = Some((h.h, h.s));
    }
}

impl App {
    /// Decodifica as fotos das salas da lista, uma vez cada.
    pub(super) fn cuidar_das_caras(&mut self) {
        let salas = &self.cfg.salas;
        self.caras.retain(|s, (t, _)| salas.iter().any(|g| g.segredo == *s && (Arc::ptr_eq(&g.avatar, t) || g.avatar == *t)));
        for g in salas.iter().filter(|g| !g.avatar.is_empty()) {
            self.caras.entry(g.segredo.clone()).or_insert_with(|| (g.avatar.clone(), Retrato::de_base64(&g.avatar).ok().map(Arc::new)));
        }
    }

    pub(super) fn rosto_da_sala(&self, g: &Guardada) -> Rosto {
        Rosto { avatar: self.foto_da_sala(&g.segredo).map(|a| a.hash.clone()).unwrap_or_default(), cor: g.cor }
    }

    fn foto_da_sala(&self, segredo: &str) -> Option<Arc<Retrato>> {
        self.caras.get(segredo).and_then(|(_, a)| a.clone())
    }

    /// O nome e o rosto de quem está na janela do perfil.
    fn de_quem(&self, dono: &Dono) -> (String, Rosto) {
        match dono {
            None => (self.cfg.nome.clone(), self.meu_rosto()),
            Some(s) => self.cfg.sala(s).map(|g| (g.titulo(), self.rosto_da_sala(g))).unwrap_or_default(),
        }
    }

    /// Conta à sala a foto e a cor novas dela.
    fn avisar_cara(&mut self, segredo: &str) {
        let Some(g) = self.cfg.salas.iter_mut().find(|g| g.segredo == segredo && g.minha) else { return };
        g.cara = super::salas::hoje().max(g.cara + 1);
        let (cor, cara) = (g.cor, g.cara);
        self.salvar();
        self.cuidar_das_caras();
        if self.painel.lock().unwrap().sala.as_ref().is_some_and(|o| o.segredo == segredo) {
            let _ = self.tx.send(Evento::CaraDaSala(self.foto_da_sala(segredo), cor, cara));
        }
    }

    pub(super) fn meu_rosto(&self) -> Rosto {
        Rosto { avatar: self.meu_avatar.as_ref().map(|a| a.hash.clone()).unwrap_or_default(), cor: self.cfg.cor }
    }

    /// Todos os que assistem a `t`, nós também.
    pub(super) fn plateia_de(&self, p: &Painel, t: &Transmissao) -> Vec<Quem> {
        let ve = |x: &&crate::sala::Pessoa| if t.id == MINHA { x.assistindo } else { x.id != t.id && x.vendo.contains(&t.id) };
        let mut v: Vec<Quem> = p.pessoas.iter().filter(ve).map(|x| Quem { rotulo: x.nome.clone(), nome: x.nome.clone(), rosto: x.rosto.clone() }).collect();
        if t.vendo && t.ligada && t.id != MINHA {
            v.push(Quem { rotulo: "você".into(), nome: self.cfg.nome.clone(), rosto: self.meu_rosto() });
        }
        v
    }

    fn mudar_avatar(&mut self, dono: &Dono, a: Option<Retrato>) {
        if let Some(s) = dono {
            if let Some(g) = self.cfg.salas.iter_mut().find(|g| g.segredo == *s) {
                g.avatar = a.as_ref().map(Retrato::em_base64).unwrap_or_default().into();
            }
            return self.avisar_cara(s);
        }
        self.cfg.avatar = a.as_ref().map(Retrato::em_base64).unwrap_or_default();
        self.meu_avatar = a.map(Arc::new);
        self.avisar_rosto();
    }

    fn avisar_rosto(&mut self) {
        self.cor_avisada = self.cfg.cor;
        self.salvar();
        let _ = self.tx.send(Evento::Rosto(self.meu_avatar.clone(), self.cfg.cor));
    }

    pub(super) fn janela_do_perfil(&mut self, ui: &mut Ui) {
        // Arrastando no seletor de cor, só a última interessa à sala.
        if !ui.input(|i| i.pointer.any_down()) {
            if self.cfg.cor != self.cor_avisada {
                self.avisar_rosto();
            }
            if let Some(s) = self.cara_mudou.take() {
                self.avisar_cara(&s);
            }
        }
        let Some(mut e) = self.perfil.take() else { return };
        match e.abrindo.as_ref().map(|r| r.try_recv()) {
            Some(Ok(r)) => {
                e.abrindo = None;
                match r {
                    Some(Ok(i)) => e.recortar(ui.ctx(), i),
                    Some(Err(x)) => {
                        crate::anotar!("avatar: {x:#}");
                        e.erro = Some(format!("Não consegui abrir a imagem: {x:#}"));
                    }
                    None => {}
                }
            }
            Some(Err(TryRecvError::Disconnected)) => {
                e.abrindo = None;
                e.erro = Some("O seletor de arquivos do sistema não abriu. Arraste a imagem para cá.".into());
            }
            _ => {}
        }
        if let Some(p) = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf())) {
            e.procurar(ui.ctx(), Some(p));
        }
        let largura = (ui.ctx().content_rect().width() - 80.0).clamp(240.0, 400.0);
        let moldura = Frame::new().fill(CARVAO).stroke(Stroke::new(1.0, GRAFITE)).corner_radius(10).inner_margin(Margin::same(20));
        let mut fechar = false;
        let m = egui::Modal::new(egui::Id::unique("perfil")).frame(moldura).show(ui.ctx(), |ui| {
            ui.set_width(largura);
            ui.spacing_mut().item_spacing.y = 10.0;
            if let Some(mut c) = e.recorte.take() {
                if self.recortar(ui, &e.dono, &mut c, largura, &mut e.erro) {
                    e.recorte = Some(c);
                }
            } else {
                fechar = self.editar_perfil(ui, &mut e, largura);
            }
        });
        if m.should_close() && e.recorte.is_some() {
            // Esc volta ao perfil antes de fechá-lo.
            e.recorte = None;
        } else if fechar || m.should_close() {
            return;
        }
        self.perfil = Some(e);
    }

    /// Falso quando a pessoa terminou ou desistiu.
    fn recortar(&mut self, ui: &mut Ui, dono: &Dono, c: &mut Recorte, largura: f32, erro: &mut Option<String>) -> bool {
        ui.label(forte("Escolha a parte que vai aparecer", 19.0));
        c.mostrar(ui, largura);
        ui.horizontal(|ui| {
            c.previa(ui, 28.0, self.de_quem(dono).1.cor);
            ui.vertical(|ui| {
                paragrafo(ui, "Arraste o quadrado para mover e os cantos para mudar o tamanho.");
                let t = c.tamanho();
                let mut n = c.q.lado / t.min_elem() * 100.0;
                ui.spacing_mut().slider_width = ui.available_width() - 8.0;
                let r = ui.add(egui::Slider::new(&mut n, Quadrado::menor(t) / t.min_elem() * 100.0..=100.0).show_value(false));
                r.widget_info(|| egui::WidgetInfo::slider(true, n as f64, "Tamanho do recorte"));
                if r.changed() {
                    c.q.lado(n / 100.0 * t.min_elem(), t);
                }
            });
        });
        let mut fica = true;
        ui.horizontal(|ui| {
            if principal(ui, None, "Usar esta foto").clicked() {
                let q = c.q;
                match Retrato::recortar(&c.imagem, q.canto.x.round() as u32, q.canto.y.round() as u32, q.lado.round() as u32) {
                    Ok(r) => self.mudar_avatar(dono, Some(r)),
                    Err(x) => *erro = Some(format!("{x:#}")),
                }
                fica = false;
            }
            fica &= !secundario(ui, None, "Cancelar").clicked();
        });
        fica
    }

    /// Verdadeiro para fechar.
    fn editar_perfil(&mut self, ui: &mut Ui, e: &mut Perfil, largura: f32) -> bool {
        let (nome, rosto) = self.de_quem(&e.dono);
        let tem_foto = !rosto.avatar.is_empty();
        let mut fechar = false;
        ui.horizontal(|ui| {
            ui.label(forte(if e.dono.is_none() { "Seu perfil" } else { "Foto e cor da sala" }, 19.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| fechar = so_icone(ui, Icone::Fechar, "Fechar", false).clicked());
        });
        ui.horizontal(|ui| {
            self.rostos.mostrar(ui, 44.0, &nome, &rosto);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                if e.dono.is_some() {
                    ui.add_space(14.0);
                    ui.add(egui::Label::new(forte(&nome, 18.0).color(cor_do_nome(&rosto))).truncate());
                    ui.add(egui::Label::new(fraco("Todos na sala veem.")).truncate());
                    return;
                }
                ui.label(fraco("Seu nome"));
                let cor = cor_do_nome(&rosto);
                ui.scope(|ui| {
                    ui.visuals_mut().override_text_color = Some(cor);
                    self.campo_do_nome(ui, f32::INFINITY);
                });
            });
        });
        ui.horizontal_wrapped(|ui| {
            let ocupado = e.abrindo.is_some();
            ui.add_enabled_ui(!ocupado, |ui| {
                if principal(ui, None, if ocupado { "Abrindo…" } else if tem_foto { "Trocar a foto" } else { "Escolher uma foto" }).clicked() {
                    e.procurar(ui.ctx(), None);
                }
            });
            if tem_foto && secundario(ui, None, "Tirar a foto").clicked() {
                self.mudar_avatar(&e.dono, None);
            }
        });
        if let Some(x) = &e.erro {
            ui.add(egui::Label::new(x).wrap());
        }
        ui.add_space(4.0);
        ui.label(if e.dono.is_none() { "Cor do nome e da borda" } else { "Cor da sala" });
        let mut cor = rosto.cor;
        paleta(ui, &mut cor, &mut e.outra_cor, largura, (None, "Sem cor"));
        if cor != rosto.cor {
            match &e.dono {
                None => self.cfg.cor = cor,
                Some(s) => {
                    if let Some(g) = self.cfg.salas.iter_mut().find(|g| g.segredo == *s) {
                        g.cor = cor;
                    }
                    self.cara_mudou = Some(s.clone());
                }
            }
        }
        if e.dono.is_some() {
            paragrafo(ui, "É a cor do app de quem está nela, menos de quem desligou isso nos ajustes.");
        }
        ui.horizontal_wrapped(|ui| {
            fechar |= principal(ui, None, "Pronto").clicked();
            botao_outra_cor(ui, cor, &mut e.outra_cor);
        });
        fechar
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn quadrado_nunca_sai_da_imagem_nem_deixa_de_ser_quadrado() {
        let i = vec2(1000.0, 600.0);
        let mut q = Quadrado::novo(i);
        assert_eq!(q, Quadrado { canto: vec2(200.0, 0.0), lado: 600.0 });
        // O canto de cima, à esquerda, para dentro: o de baixo, à direita, não sai do lugar.
        q.esticar(false, false, vec2(500.0, 200.0), i);
        assert_eq!(q, Quadrado { canto: vec2(400.0, 200.0), lado: 400.0 });
        q.esticar(true, true, vec2(5000.0, 5000.0), i);
        assert_eq!(q, Quadrado { canto: vec2(400.0, 200.0), lado: 400.0 });
        q.mover(vec2(-9999.0, -50.0), i);
        assert_eq!(q.canto, vec2(0.0, 150.0));
        // Passar o canto para o outro lado para no menor tamanho.
        q.esticar(true, true, vec2(-300.0, -300.0), i);
        assert_eq!(q, Quadrado { canto: vec2(0.0, 150.0), lado: 30.0 });
        q.lado(9999.0, i);
        assert_eq!(q, Quadrado { canto: Vec2::ZERO, lado: 600.0 });
        // Imagem minúscula: não há o que mexer, e nada quebra.
        let i = vec2(3.0, 2.0);
        let mut q = Quadrado::novo(i);
        q.esticar(false, true, vec2(9.0, -9.0), i);
        q.lado(1.0, i);
        assert!(q.lado == 2.0 && q.canto.y == 0.0);
    }
}
