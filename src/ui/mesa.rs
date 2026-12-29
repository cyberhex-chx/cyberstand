//! Os painéis de quem transmite: o que vai no som e a câmera no canto.

use super::{icones::Icone, pecas::*, App};
use crate::{
    aba::{self, Situacao},
    canto::{Lado, Lugar, TAMANHOS},
    mesa::{Aparelho, Fonte, Modo, Oferta, Programa},
    plataforma::{self, Janela},
    sala::{Evento, Painel},
};
use eframe::egui::{self, vec2, Color32, Frame, Margin, Rect, Sense, Stroke, StrokeKind, Ui};
use std::{
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Aberto {
    Som,
    Camera,
}

/// O que a thread de consulta e a interface dividem.
#[derive(Default)]
pub struct Consulta {
    /// Só procuramos aparelhos e programas com um painel aberto.
    pub aberto: Option<Aberto>,
    pub transmitida: Option<Janela>,
    pub oferta: Oferta,
    pub cameras: Vec<Janela>,
}

pub fn vigiar(c: Arc<Mutex<Consulta>>, tela: Arc<OnceLock<egui::Context>>) {
    std::thread::spawn(move || {
        let mut erro = String::new();
        loop {
            let (aberto, j) = {
                let c = c.lock().unwrap();
                (c.aberto, c.transmitida.clone())
            };
            let Some(aberto) = aberto else {
                std::thread::sleep(Duration::from_millis(80));
                continue;
            };
            if aberto == Aberto::Camera {
                let v = plataforma::cameras();
                c.lock().unwrap().cameras = v;
            } else {
                match plataforma::oferta_de_som(j.as_ref()) {
                    Ok(o) => c.lock().unwrap().oferta = o,
                    // Uma vez basta no registro.
                    Err(e) if erro != e.to_string() => {
                        crate::anotar!("fontes de som: {e:#}");
                        erro = e.to_string();
                    }
                    Err(_) => {}
                }
            }
            if let Some(t) = tela.get() {
                t.request_repaint();
            }
            for _ in 0..20 {
                if c.lock().unwrap().aberto != Some(aberto) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    });
}

/// Nível em decibéis: em escala linear, voz e música mal apareceriam.
fn medidor(ui: &mut Ui, nivel: Option<f32>, largura: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(largura, 8.0), Sense::hover());
    ui.painter().rect_filled(r, 4, PRETO);
    let cheio = nivel.map_or(0.0, |n| ((20.0 * n.max(1e-6).log10() + 60.0) / 60.0).clamp(0.0, 1.0));
    if cheio > 0.01 {
        let cor = if cheio > 0.97 { AO_VIVO } else { LILAS };
        ui.painter().rect_filled(r.with_max_x(r.left() + r.width() * cheio), 4, cor);
    }
}

fn opcao(ui: &mut Ui, marcada: bool, nome: &str, explica: &str) -> bool {
    let r = ui
        .scope_builder(egui::UiBuilder::new().id_salt(nome).sense(Sense::click()), |ui| {
            // Texto que se pode selecionar ficaria com o clique.
            ui.style_mut().interaction.selectable_labels = false;
            let sobre = ui.response().hovered();
            Frame::new()
                .fill(if marcada || sobre { GRAFITE } else { PRETO })
                .stroke(Stroke::new(1.5, if marcada { LILAS } else { GRAFITE }))
                .corner_radius(CANTO)
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(nome);
                    paragrafo(ui, explica);
                });
        })
        .response;
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, marcada, nome));
    foco(ui, &r);
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// `None` se a pessoa não mudou nada.
fn escolher_aparelho(ui: &mut Ui, nome: &str, atual: &str, lista: &[Aparelho]) -> Option<String> {
    let mut novo = None;
    let mostrado = match lista.iter().find(|a| a.id == atual) {
        _ if atual.is_empty() => "Padrão do sistema",
        Some(a) => &a.nome,
        None => "Desconectado",
    };
    let largura = ui.available_width().min(360.0);
    let r = egui::ComboBox::from_id_salt(nome)
        .width(largura)
        .truncate()
        .selected_text(mostrado)
        .show_ui(ui, |ui| {
            if ui.selectable_label(atual.is_empty(), "Padrão do sistema").clicked() {
                novo = Some(String::new());
            }
            for a in lista {
                if ui.selectable_label(a.id == atual, &a.nome).clicked() {
                    novo = Some(a.id.clone());
                }
            }
        })
        .response;
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, nome));
    novo.filter(|n| n != atual)
}

impl App {
    pub(super) fn abrir_painel(&mut self, qual: Aberto, p: &Painel) {
        let mut c = self.consulta.lock().unwrap();
        (c.aberto, c.transmitida) = (Some(qual), p.no_ar.clone());
    }

    /// Pausar, microfone, som e câmera, na barra de baixo.
    pub(super) fn botoes_da_mesa(&mut self, ui: &mut Ui, p: &Painel) {
        let (icone, nome) = if p.pausada { (Icone::Retomar, "Retomar a transmissão") } else { (Icone::Pausar, "Pausar: congela a imagem e corta o som") };
        if so_icone(ui, icone, nome, p.pausada).clicked() {
            let _ = self.tx.send(Evento::Pausar(!p.pausada));
        }
        if let Some(mudo) = self.mesa.microfone() {
            let (icone, nome) = if mudo { (Icone::MicMudo, "Reativar o microfone") } else { (Icone::Microfone, "Silenciar o microfone") };
            if so_icone(ui, icone, nome, !mudo).clicked() {
                self.mesa.mudar(|e| e.mic_mudo = !mudo);
            }
        }
        if so_icone(ui, Icone::Som, "O que vai no som", false).clicked() {
            self.abrir_painel(Aberto::Som, p);
        }
        if p.no_ar.as_ref().is_some_and(|j| !j.e_camera()) && so_icone(ui, Icone::Camera, "Câmera no canto", self.mesa.canto.ligado()).clicked() {
            self.abrir_painel(Aberto::Camera, p);
        }
    }

    /// Logo depois de salvar um clipe, onde ele foi parar ou por que não deu.
    pub(super) fn noticia_do_clipe(&self, ui: &mut Ui, p: &Painel) -> bool {
        let Some(c) = p.clipe.as_ref().filter(|c| c.quando.elapsed().as_secs() < 8) else { return false };
        match &c.salvo {
            Ok(arquivo) => {
                if ui.add(egui::Link::new("Clipe salvo. Abrir a pasta")).clicked() {
                    crate::registro::mostrar(arquivo);
                }
            }
            Err(e) => {
                ui.add(egui::Label::new(format!("Clipe não salvo: {e}")).truncate()).on_hover_text(e);
            }
        }
        true
    }

    /// O som que a sala está ouvindo, em poucas palavras.
    pub(super) fn resumo_do_som(&self, p: &Painel, j: &Janela) -> String {
        let e = self.mesa.escolhas();
        let base = match e.modo {
            Modo::Aparelho => "todo o som do aparelho".to_string(),
            Modo::Programas if !e.programas.is_empty() => match e.programas.len() {
                1 => format!("com o som de {}", e.programas[0].nome),
                n => format!("com o som de {n} programas"),
            },
            _ if j.e_camera() => "só a imagem".into(),
            _ if !p.com_audio => "sem som".into(),
            _ if j.tela().is_some() => "som do computador, menos o Discord".into(),
            _ => match aba::situacao() {
                Situacao::Desligada => "com o som do app",
                Situacao::Enviando => "só o som da aba",
                Situacao::Esperando => "sem som: escolha a aba na janelinha",
                Situacao::SemJanela => "sem som: a janelinha da aba fechou",
            }
            .into(),
        };
        match self.mesa.microfone() {
            Some(true) => format!("{base}, microfone mudo"),
            Some(false) => format!("{base} e o microfone"),
            None => base,
        }
    }

    pub(super) fn paineis_da_mesa(&mut self, ui: &mut Ui, p: &Painel) {
        let (aberto, oferta, cameras) = {
            let mut c = self.consulta.lock().unwrap();
            c.transmitida = p.no_ar.clone();
            (c.aberto, c.oferta.clone(), c.cameras.clone())
        };
        let Some(aberto) = aberto else { return };
        let tela = ui.ctx().content_rect();
        let largura = (tela.width() - 48.0).clamp(300.0, 580.0);
        let moldura = Frame::new().fill(CARVAO).stroke(Stroke::new(1.0, GRAFITE)).corner_radius(10).inner_margin(Margin::same(18));
        let m = egui::Modal::new(egui::Id::unique("mesa")).frame(moldura).backdrop_color(Color32::from_black_alpha(150)).show(ui.ctx(), |ui| {
            ui.set_width(largura - 36.0);
            ui.horizontal(|ui| {
                ui.label(forte(if aberto == Aberto::Som { "O que vai no som" } else { "Câmera no canto" }, 21.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if so_icone(ui, Icone::Fechar, "Fechar", false).clicked() {
                        ui.close();
                    }
                });
            });
            let altura = tela.height() - 130.0;
            egui::ScrollArea::vertical().id_salt("mesa").max_height(altura).min_scrolled_height(altura).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(ui.available_width() - 10.0);
                match aberto {
                    Aberto::Som => self.painel_do_som(ui, p, &oferta),
                    Aberto::Camera => self.painel_da_camera(ui, p, &cameras),
                }
            });
        });
        if m.should_close() {
            self.consulta.lock().unwrap().aberto = None;
        } else if aberto == Aberto::Som && p.no_ar.is_some() {
            // Os medidores se movem.
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
    }

    fn painel_do_som(&mut self, ui: &mut Ui, p: &Painel, o: &Oferta) {
        let e = self.mesa.escolhas();
        let j = p.no_ar.as_ref();
        let (tela, camera) = (j.is_some_and(|j| j.tela().is_some()), j.is_some_and(|j| j.e_camera()));
        let escolhida = match j {
            Some(_) if tela => "Todo o som do computador, menos o Discord e o que você assiste aqui.".to_string(),
            Some(_) if camera => "A câmera vai sem som.".into(),
            Some(j) => format!("Só o som de {}. É o normal.", j.nome()),
            None => "Só o som do jogo ou programa escolhido. É o normal.".into(),
        };
        let mut modo = e.modo;
        for (m, nome, explica) in [
            (Modo::Escolhida, "Só o que você transmite", escolhida.as_str()),
            (Modo::Programas, "Escolher programas", "Some a música, outro jogo ou o que mais estiver tocando."),
            (Modo::Aparelho, "Tudo que sai por um aparelho", "Um fone ou caixa de som inteiro."),
        ] {
            if opcao(ui, e.modo == m, nome, explica) {
                modo = m;
            }
        }
        if modo != e.modo {
            self.mesa.mudar(|e| e.modo = modo);
        }
        ui.add_space(4.0);
        match e.modo {
            Modo::Escolhida if j.is_some() && !camera => self.fonte_de_som(ui, &Fonte::Escolhida, j.map_or("", |j| j.nome())),
            Modo::Escolhida => {}
            Modo::Programas => self.lista_de_programas(ui, p, o),
            Modo::Aparelho => {
                if let Some(id) = escolher_aparelho(ui, "Aparelho de saída", &e.saida, &o.saidas) {
                    self.mesa.mudar(|e| e.saida = id);
                }
                self.fonte_de_som(ui, &Fonte::Aparelho(self.mesa.escolhas().saida), "Aparelho");
                aviso(ui, "Vai tudo o que toca nele: a voz do Discord, notificações e as transmissões que você assiste aqui. Quem fala com você pode se ouvir de volta.");
            }
        }
        ui.add_space(6.0);
        ui.separator();
        self.microfone(ui, o);
        if p.pausada {
            paragrafo(ui, "A transmissão está pausada: ninguém ouve nada até você retomar.");
        }
    }

    fn lista_de_programas(&mut self, ui: &mut Ui, p: &Painel, o: &Oferta) {
        let e = self.mesa.escolhas();
        let j = p.no_ar.as_ref();
        // Numa tela, o som dela já é a soma de todos os programas.
        if let Some(j) = j.filter(|j| j.tela().is_none() && !j.e_camera()) {
            let mut com = e.com_escolhida;
            if ui.checkbox(&mut com, format!("{} (o que você transmite)", j.nome())).changed() {
                self.mesa.mudar(|e| e.com_escolhida = com);
            }
            if com {
                self.fonte_de_som(ui, &Fonte::Escolhida, j.nome());
            }
        }
        // Um marcado que fechou continua na lista, para poder ser desmarcado.
        let mut todos: Vec<Programa> = o.programas.clone();
        todos.extend(e.programas.iter().filter(|m| !o.programas.iter().any(|x| x.pid == m.pid)).cloned());
        if todos.is_empty() {
            paragrafo(ui, "Nenhum outro programa com som. Assim que um começar a tocar, ele aparece aqui.");
        }
        for x in &todos {
            let mut marcado = e.programas.iter().any(|m| m.pid == x.pid);
            ui.push_id(x.pid, |ui| {
                if ui.checkbox(&mut marcado, &x.nome).changed() {
                    self.mesa.mudar(|e| {
                        e.programas.retain(|m| m.pid != x.pid);
                        if marcado {
                            e.programas.push(x.clone());
                        }
                    });
                }
                if marcado {
                    self.fonte_de_som(ui, &Fonte::Programa(x.pid), &x.nome);
                    if plataforma::e_discord(&x.nome) {
                        paragrafo(ui, "Seus amigos vão ouvir a própria voz de volta, e quem só assiste ouve a conversa.");
                    }
                }
            });
        }
    }

    fn microfone(&mut self, ui: &mut Ui, o: &Oferta) {
        let e = self.mesa.escolhas();
        ui.horizontal(|ui| {
            let mut ligado = e.mic_ligado;
            if chave(ui, &mut ligado, "Meu microfone").changed() {
                self.mesa.mudar(|e| (e.mic_ligado, e.mic_mudo) = (ligado, false));
            }
            ui.label("Meu microfone");
        });
        paragrafo(ui, "Começa sempre desligado, e desliga sozinho quando você para de transmitir. Quem estiver com você no Discord vai ouvir a sua voz duas vezes. Use fone, para o som do jogo não voltar pelo microfone.");
        if !e.mic_ligado {
            return;
        }
        if let Some(id) = escolher_aparelho(ui, "Microfone", &e.microfone, &o.microfones) {
            self.cfg.microfone = id.clone();
            self.salvar();
            let volume = self.cfg.microfone_volume as f32 / 100.0;
            self.mesa.mudar_volume(&Fonte::Microfone(id.clone()), volume);
            self.mesa.mudar(|e| e.microfone = id);
        }
        let f = Fonte::Microfone(self.mesa.escolhas().microfone);
        self.fonte_de_som(ui, &f, "Microfone");
        let v = (self.mesa.volume(&f) * 100.0).round() as u32;
        if v != self.cfg.microfone_volume && !ui.ctx().input(|i| i.pointer.any_down()) {
            self.cfg.microfone_volume = v;
            self.salvar();
        }
    }

    /// Medidor e volume. O problema, se houver, aparece no lugar do silêncio.
    fn fonte_de_som(&mut self, ui: &mut Ui, f: &Fonte, nome: &str) {
        let l = self.mesa.ler(f);
        ui.horizontal(|ui| {
            let mut v = self.mesa.volume(f) * 100.0;
            let faixa = 120.0;
            medidor(ui, l.as_ref().map(|l| l.nivel), (ui.available_width() - faixa - 70.0).max(40.0));
            ui.spacing_mut().slider_width = faixa;
            let s = ui.add(egui::Slider::new(&mut v, 0.0..=200.0).step_by(5.0).trailing_fill(true).show_value(false));
            s.widget_info(|| egui::WidgetInfo::slider(true, v as f64, format!("Volume de {nome}")));
            if s.double_clicked() {
                v = 100.0;
            }
            if s.changed() || s.double_clicked() {
                self.mesa.mudar_volume(f, v / 100.0);
            }
            ui.label(egui::RichText::new(format!("{v:.0}%")).small().color(if v > 100.0 { LILAS } else { BRANCO }));
        });
        if let Some(x) = l.and_then(|l| l.problema) {
            paragrafo(ui, format!("Sem som daqui: {x}"));
        }
    }

    fn painel_da_camera(&mut self, ui: &mut Ui, p: &Painel, cameras: &[Janela]) {
        if p.no_ar.as_ref().is_some_and(|j| j.e_camera()) {
            paragrafo(ui, "Você já está transmitindo uma câmera. Para tê-la num canto, transmita o jogo ou a tela.");
            return;
        }
        let atual = self.mesa.canto.camera();
        let marcada = atual.clone().or_else(|| cameras.iter().find(|c| Some(&c.id) == self.camera_do_canto.as_ref()).or(cameras.first()).cloned());
        let mut nova = None;
        ui.horizontal(|ui| {
            let mut ligada = atual.is_some();
            ui.add_enabled_ui(marcada.is_some() && p.no_ar.is_some(), |ui| {
                if chave(ui, &mut ligada, "Mostrar a minha câmera").changed() {
                    nova = Some(if ligada { marcada.clone() } else { None });
                }
            });
            ui.label("Mostrar a minha câmera");
        });
        paragrafo(ui, if p.no_ar.is_none() { "Comece a transmitir para poder ligá-la." } else if marcada.is_none() { "Nenhuma câmera encontrada. Conecte uma e ela aparece aqui." } else { "Aparece na hora para quem assiste, por cima da imagem. Desliga quando você para de transmitir." });
        if let Some(m) = &marcada {
            let r = egui::ComboBox::from_id_salt("camera").width(ui.available_width().min(360.0)).truncate().selected_text(&m.titulo).show_ui(ui, |ui| {
                for c in cameras {
                    if ui.selectable_label(c.id == m.id, &c.titulo).clicked() && c.id != m.id {
                        self.camera_do_canto = Some(c.id.clone());
                        if atual.is_some() {
                            nova = Some(Some(c.clone()));
                        }
                    }
                }
            });
            r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Câmera"));
        }
        if let Some(x) = self.mesa.canto.problema() {
            aviso(ui, &x);
        }
        let antes = self.mesa.canto.lugar();
        let mut lugar = antes;
        ui.add_space(4.0);
        self.escolher_canto(ui, &mut lugar);
        ui.horizontal(|ui| {
            ui.label("Tamanho");
            ui.spacing_mut().slider_width = (ui.available_width() - 70.0).clamp(80.0, 260.0);
            let s = ui.add(egui::Slider::new(&mut lugar.tamanho, TAMANHOS).trailing_fill(true).show_value(false));
            s.widget_info(|| egui::WidgetInfo::slider(true, lugar.tamanho as f64, "Tamanho da câmera"));
        });
        if lugar != antes {
            self.mesa.canto.mudar_lugar(lugar);
        }
        if lugar != self.cfg.canto && !ui.ctx().input(|i| i.pointer.any_down()) {
            self.cfg.canto = lugar;
            self.salvar();
        }
        if let Some(c) = nova {
            match &c {
                Some(c) => self.mesa.canto.ligar(c),
                None => self.mesa.canto.desligar(),
            }
            if !plataforma::CANTO_NA_HORA && atual.is_some() != c.is_some() {
                let _ = self.tx.send(Evento::Refazer);
            }
        }
    }

    /// Miniatura da transmissão: um clique num canto leva a câmera para lá.
    fn escolher_canto(&self, ui: &mut Ui, lugar: &mut Lugar) {
        let l = ui.available_width().min(320.0);
        let (r, _) = ui.allocate_exact_size(vec2(l, l * 9.0 / 16.0), Sense::hover());
        ui.painter().rect_filled(r, CANTO, PRETO);
        ui.painter().rect_stroke(r, CANTO, Stroke::new(1.0, GRAFITE), StrokeKind::Inside);
        for (lado, nome, direita, baixo) in [
            (Lado::CimaEsquerda, "Em cima, à esquerda", false, false),
            (Lado::CimaDireita, "Em cima, à direita", true, false),
            (Lado::BaixoEsquerda, "Embaixo, à esquerda", false, true),
            (Lado::BaixoDireita, "Embaixo, à direita", true, true),
        ] {
            let quarto = Rect::from_min_size(r.min + vec2(if direita { l / 2.0 } else { 0.0 }, if baixo { r.height() / 2.0 } else { 0.0 }), r.size() / 2.0);
            let resp = ui.interact(quarto, ui.scope_id().with(nome), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let aqui = lugar.lado == lado;
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, aqui, nome));
            if resp.clicked() {
                lugar.lado = lado;
            }
            let altura = r.height() * lugar.tamanho as f32 / 100.0;
            let (t, vao) = (vec2(altura * 16.0 / 9.0, altura), r.height() / 40.0 + 2.0);
            let canto = egui::pos2(if direita { r.right() - vao - t.x } else { r.left() + vao }, if baixo { r.bottom() - vao - t.y } else { r.top() + vao });
            let quadro = Rect::from_min_size(canto, t);
            if aqui {
                ui.painter().rect_filled(quadro, 3, ROXO);
                super::icones::no_centro(ui.painter(), quadro.center(), (altura * 0.6).min(24.0), Icone::Camera, BRANCO);
            } else if resp.hovered() || resp.has_focus() {
                ui.painter().rect_stroke(quadro, 3, Stroke::new(1.5, LILAS), StrokeKind::Inside);
            }
        }
    }
}
