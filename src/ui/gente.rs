//! As pessoas da sala: amigos, bloqueados, quem pode assistir e quem pede para entrar.

use super::{icones::Icone, pecas::*, rosto::cor_do_nome, App};
use crate::{
    identidade::{codigo_de_seguranca, Identidade},
    pessoas::{guardar, relacao, QuemVe, Relacao},
    sala::{Evento, Painel, Pedido, Pessoa},
};
use eframe::egui::{self, vec2, Align2, Frame, Margin, Stroke, Ui};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

/// Uma janelinha que pede leitura ou confirmação.
pub(super) enum Conversa {
    Codigo { nome: String, codigo: String },
    Expulsar { id: String, nome: String },
    NovaIdentidade,
    /// O link da sala, que o celular lê.
    Qr { sala: String, link: String, senha: bool },
}

/// Quem acabou de começar a nos assistir.
#[derive(Default)]
pub(super) struct Chegadas {
    assistindo: HashSet<String>,
    novas: Vec<(String, Instant)>,
}

const NOVIDADE: Duration = Duration::from_secs(8);
const CARTOES: usize = 3;

/// Quadradinhos de tamanho igual, alinhados ao pixel, com a margem branca que os leitores pedem.
fn desenhar_qr(ui: &mut Ui, link: &str) {
    let Ok(q) = qrcodegen::QrCode::encode_text(link, qrcodegen::QrCodeEcc::Medium) else {
        paragrafo(ui, "O link é comprido demais para um código QR. Copie-o e mande por mensagem.");
        return;
    };
    let (n, escala) = (q.size() + 8, ui.ctx().pixels_per_point());
    // O resto da janelinha, com título, texto e botão, ocupa uns 230.
    let cabe = ui.available_width().min(ui.ctx().content_rect().height() - 230.0).clamp(120.0, 340.0);
    let k = (cabe * escala / n as f32).floor().max(1.0) / escala;
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), n as f32 * k), egui::Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Código QR com o link da sala"));
    let no_pixel = |v: f32| (v * escala).round() / escala;
    let canto = egui::pos2(no_pixel(r.center().x - n as f32 * k / 2.0), no_pixel(r.top()));
    let p = ui.painter();
    p.rect_filled(egui::Rect::from_min_size(canto, vec2(n as f32 * k, n as f32 * k)), 0, egui::Color32::WHITE);
    let ponto = |x: i32, y: i32| canto + vec2((x + 4) as f32 * k, (y + 4) as f32 * k);
    for y in 0..q.size() {
        // Cada fileira de vizinhos vai inteira, para não haver emendas claras.
        let mut x = 0;
        while x < q.size() {
            let de = x;
            while x < q.size() && q.get_module(x, y) {
                x += 1;
            }
            if x > de {
                p.rect_filled(egui::Rect::from_min_max(ponto(de, y), ponto(x, y + 1)), 0, egui::Color32::BLACK);
            }
            x += 1;
        }
    }
}

impl App {
    fn mudar_relacao(&mut self, chave: &str, nome: &str, r: Option<Relacao>) {
        guardar(&mut self.cfg.pessoas, chave, nome, r);
        self.contar_as_pessoas();
    }

    fn contar_as_pessoas(&self) {
        self.salvar();
        let _ = self.tx.send(Evento::Pessoas(self.cfg.pessoas.clone(), self.cfg.quem_ve));
    }

    /// Botão direito em alguém da sala.
    pub(super) fn menu_da_pessoa(&mut self, r: &egui::Response, x: &Pessoa, p: &Painel) {
        menu(r, |ui| {
            ui.add(egui::Label::new(fraco(&x.nome)).truncate());
            self.opcoes_da_pessoa(ui, x, p);
        });
    }

    pub(super) fn opcoes_da_pessoa(&mut self, ui: &mut Ui, x: &Pessoa, p: &Painel) {
        if x.pessoa.is_empty() {
            ui.add(egui::Label::new(fraco("Versão antiga, sem identidade")).truncate());
        }
        let amiga = relacao(&self.cfg.pessoas, &x.chave) == Some(Relacao::Amiga);
        if !x.pessoa.is_empty() {
            if opcao_do_menu(ui, if amiga { Icone::Fechar } else { Icone::Pessoa }, if amiga { "Tirar dos amigos" } else { "Adicionar aos amigos" }) {
                self.mudar_relacao(&x.chave, &x.nome, (!amiga).then_some(Relacao::Amiga));
            }
            if opcao_do_menu(ui, Icone::Chave, "Código de segurança") {
                self.conversa = Some(Conversa::Codigo { nome: x.nome.clone(), codigo: codigo_de_seguranca(&p.eu, &x.pessoa) });
            }
        }
        if x.recusada && opcao_do_menu(ui, Icone::Olho, "Deixar me assistir") {
            let _ = self.tx.send(Evento::Decidir(x.id.clone(), true));
        }
        if !x.recusada && opcao_do_menu(ui, Icone::Bloquear, "Não deixar me assistir") {
            let _ = self.tx.send(Evento::TirarDaPlateia(x.id.clone()));
        }
        if p.sala.as_ref().is_some_and(|o| o.minha) && opcao_perigosa(ui, Icone::Sair, "Tirar da sala…") {
            self.conversa = Some(Conversa::Expulsar { id: x.id.clone(), nome: x.nome.clone() });
        }
        if !x.chave.is_empty() && opcao_perigosa(ui, Icone::Bloquear, "Bloquear") {
            self.mudar_relacao(&x.chave, &x.nome, Some(Relacao::Bloqueada));
        }
    }

    pub(super) fn mostrar_qr(&mut self, segredo: &str) {
        let g = self.cfg.sala(segredo);
        let (sala, senha) = g.map_or_else(|| ("a sala".into(), false), |g| (g.titulo(), !g.senha.is_empty()));
        self.conversa = Some(Conversa::Qr { sala, senha, link: self.cfg.link_de(self.porta, segredo) });
    }

    pub(super) fn conversar(&mut self, ui: &mut Ui, p: &Painel) {
        let Some(c) = self.conversa.take() else { return };
        let moldura = Frame::new().fill(CARVAO).stroke(Stroke::new(1.0, GRAFITE)).corner_radius(10).inner_margin(Margin::same(20));
        let (mut sim, mut nao) = (false, false);
        let m = egui::Modal::new(egui::Id::unique("conversa")).frame(moldura).show(ui.ctx(), |ui| {
            ui.set_width((ui.ctx().content_rect().width() - 80.0).clamp(240.0, 420.0));
            let (titulo, texto, botao) = match &c {
                Conversa::Codigo { nome, .. } => ("Código de segurança".into(), format!("Compare por voz com {nome}. Se os números forem iguais nos dois lados, é quem você pensa. Eles mudam se um de vocês trocar de identidade ou de aparelho."), ""),
                Conversa::Expulsar { nome, .. } => (format!("Tirar {nome} da sala?"), "A sala ganha um código novo, contado em particular a quem fica. Quem não está aqui agora, ou usa a versão 1.5, vai precisar do link novo. Os antigos param de funcionar.".into(), "Tirar da sala"),
                Conversa::Qr { sala, senha, .. } => (format!("Entrar em {sala}"), format!("Leia com a câmera do celular ou, no app do Android, em \"Ler código QR\".{}", if *senha { " A senha não vai junto: diga à parte." } else { "" }), ""),
                Conversa::NovaIdentidade => ("Criar nova identidade?".into(), "Para todos, você passa a ser outra pessoa: some das listas de amigos e das salas em que foi aprovado. Nas salas que você criou, o app dos amigos deixa de aceitar mudanças suas de nome, foto e regras, até eles entrarem por um link novo. Não tem volta.".into(), "Criar nova identidade"),
            };
            ui.add(egui::Label::new(forte(titulo, 19.0)).wrap());
            if let Conversa::Codigo { codigo, .. } = &c {
                ui.add(egui::Label::new(forte(codigo, 22.0)).wrap());
            }
            if let Conversa::Qr { link, .. } = &c {
                desenhar_qr(ui, link);
            }
            paragrafo(ui, texto);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if botao.is_empty() {
                    nao = principal(ui, None, "Pronto").clicked();
                } else {
                    sim = perigoso(ui, None, botao).clicked();
                    nao = secundario(ui, None, "Cancelar").clicked();
                }
            });
        });
        match c {
            Conversa::Expulsar { id, .. } if sim => {
                let _ = self.tx.send(Evento::Expulsar(id));
            }
            Conversa::NovaIdentidade if sim => self.nova_identidade(p),
            c if !nao && !m.should_close() => self.conversa = Some(c),
            _ => {}
        }
    }

    fn nova_identidade(&mut self, p: &Painel) {
        // Nos testes não há sala, e a chave trocada seria a da pessoa.
        let nova = if self._sala.is_none() { Ok(Identidade::passageira()) } else { Identidade::trocar(&crate::config::arquivo_da_identidade()) };
        let nova = match nova {
            Ok(n) => n,
            Err(e) => {
                self.painel.lock().unwrap().aviso = Some(format!("não consegui criar a identidade: {e:#}"));
                return;
            }
        };
        self.cfg.salas.iter_mut().filter(|g| g.minha).for_each(|g| g.dono = nova.pessoa.clone());
        self.salvar();
        let _ = self.tx.send(Evento::Identidade(nova));
        // Ela só vale a partir da próxima entrada.
        if let Some(o) = &p.sala {
            self.voltar_a(&o.segredo);
        }
    }

    /// Entra de novo na mesma sala, sem tirar a pessoa da página em que está.
    fn voltar_a(&mut self, segredo: &str) {
        let (pagina, link) = (self.pagina, self.cfg.sala(segredo).map(|g| g.endereco()).unwrap_or_else(|| segredo.into()));
        self.entrar_em(&link, None);
        self.pagina = pagina;
    }

    /// A sala mudou de código com a gente dentro.
    pub(super) fn seguir_o_codigo(&mut self, p: &Painel) {
        let (Some(novo), Some(o)) = (&p.codigo_novo, &p.sala) else { return };
        self.painel.lock().unwrap().codigo_novo = None;
        if *novo != o.segredo {
            self.cfg.trocar_codigo(&o.segredo, novo);
            self.voltar_a(novo);
        }
    }

    /// Por cima do conteúdo, no canto: quem espera resposta e quem começou a assistir.
    pub(super) fn cartoes_das_pessoas(&mut self, ui: &mut Ui, p: &Painel) {
        let agora: HashSet<String> = p.pessoas.iter().filter(|x| x.assistindo).map(|x| x.id.clone()).collect();
        self.chegadas.novas.extend(agora.difference(&self.chegadas.assistindo).map(|i| (i.clone(), Instant::now())));
        self.chegadas.novas.retain(|(i, t)| agora.contains(i) && t.elapsed() < NOVIDADE);
        self.chegadas.assistindo = agora;
        // Quem foi aprovado um a um não precisa ser anunciado.
        let novas: Vec<&Pessoa> = p.pessoas.iter().filter(|x| self.cfg.quem_ve == QuemVe::Todos && !self.tela_cheia && self.chegadas.novas.iter().any(|(i, _)| *i == x.id)).collect();
        if p.pedidos.is_empty() && novas.is_empty() {
            return;
        }
        if !novas.is_empty() {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        let largura = (ui.ctx().content_rect().width() - 32.0).min(340.0);
        let (mut resposta, mut tirar) = (None, None);
        egui::Area::new(egui::Id::unique("pedidos")).order(egui::Order::Middle).anchor(Align2::RIGHT_TOP, vec2(-16.0, 64.0)).show(ui.ctx(), |ui| {
            ui.set_width(largura);
            for x in p.pedidos.iter().take(CARTOES) {
                self.cartao(ui, tema().claro, |a, ui| {
                    ui.horizontal(|ui| {
                        a.rostos.mostrar(ui, 18.0, &x.nome, &x.rosto);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.add(egui::Label::new(forte(&x.nome, 15.5).color(cor_do_nome(&x.rosto))).truncate());
                            paragrafo(ui, if x.entrar { "quer entrar na sua sala" } else { "quer assistir à sua transmissão" });
                        });
                    });
                    ui.horizontal_wrapped(|ui| {
                        let nomeado = |r: egui::Response, t: &str| {
                            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{t}: {}", x.nome)));
                            r.clicked()
                        };
                        if nomeado(principal(ui, None, "Deixar"), "Deixar") {
                            resposta = Some((x.clone(), true, false));
                        }
                        if nomeado(secundario(ui, None, "Não"), "Não deixar") {
                            resposta = Some((x.clone(), false, false));
                        }
                        if !x.pessoa.is_empty() && nomeado(secundario(ui, None, "Sempre").on_hover_text("Deixa e adiciona aos amigos"), "Deixar sempre") {
                            resposta = Some((x.clone(), true, true));
                        }
                    });
                });
            }
            if p.pedidos.len() > CARTOES {
                self.cartao(ui, GRAFITE, |_, ui| {
                    paragrafo(ui, format!("Mais {} esperando resposta", p.pedidos.len() - CARTOES));
                });
            }
            for x in novas.iter().take(CARTOES.saturating_sub(p.pedidos.len())) {
                self.cartao(ui, GRAFITE, |_, ui| {
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), 38.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let r = secundario(ui, None, "Tirar");
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Não deixar {} assistir", x.nome)));
                        if r.clicked() {
                            tirar = Some(x.id.clone());
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(format!("{} começou a assistir", x.nome)).truncate());
                        });
                    });
                });
            }
        });
        if let Some((x, sim, sempre)) = resposta {
            self.responder(&x, sim, sempre);
        }
        if let Some(id) = tirar {
            self.chegadas.novas.retain(|(i, _)| *i != id);
            let _ = self.tx.send(Evento::TirarDaPlateia(id));
        }
    }

    fn cartao(&self, ui: &mut Ui, borda: egui::Color32, conteudo: impl FnOnce(&Self, &mut Ui)) {
        Frame::new().fill(CARVAO).stroke(Stroke::new(1.0, borda)).corner_radius(10).inner_margin(Margin::same(12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.style_mut().interaction.selectable_labels = false;
            conteudo(self, ui);
        });
    }

    fn responder(&mut self, x: &Pedido, sim: bool, sempre: bool) {
        // Some já, sem esperar a sala: um segundo clique seria em outro cartão.
        self.painel.lock().unwrap().pedidos.retain(|y| y != x || self._sala.is_some());
        let _ = self.tx.send(Evento::Decidir(x.id.clone(), sim));
        if sempre {
            self.mudar_relacao(&x.chave, &x.nome, Some(Relacao::Amiga));
        }
    }

    pub(super) fn ajustes_das_pessoas(&mut self, ui: &mut Ui) {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label("Quem pode me assistir");
            paragrafo(ui, match self.cfg.quem_ve {
                QuemVe::Todos => "Quem está na sala abre a sua transmissão sem pedir. Vale em qualquer sala.",
                QuemVe::Perguntar => "Amigos entram direto; os outros esperam você responder. Vale em qualquer sala.",
                QuemVe::Amigos => "Só quem está na sua lista de amigos. Os outros são avisados de que é só para amigos. Vale em qualquer sala.",
            });
            ui.horizontal_wrapped(|ui| {
                for (q, nome) in QuemVe::TODAS {
                    let atual = self.cfg.quem_ve == q;
                    let r = if atual { principal(ui, Some(Icone::Certo), nome) } else { secundario(ui, None, nome) };
                    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, atual, nome));
                    if r.clicked() && !atual {
                        self.cfg.quem_ve = q;
                        self.contar_as_pessoas();
                    }
                }
            });
        });
        for (r, titulo, vazia, tirar) in [
            (Relacao::Amiga, "Amigos", "Ninguém ainda. Na sala, clique com o botão direito em alguém.", "Tirar"),
            (Relacao::Bloqueada, "Bloqueados", "Ninguém. Quem você bloqueia some da sua sala e vê \"lugares ocupados\" na sua transmissão, sem ser avisado.", "Desbloquear"),
        ] {
            let lista: Vec<_> = self.cfg.pessoas.iter().filter(|c| c.relacao == r).cloned().collect();
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.label(titulo);
                if lista.is_empty() {
                    paragrafo(ui, vazia);
                }
                for c in lista {
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), 38.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let b = secundario(ui, None, tirar);
                        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{tirar} {}", c.nome)));
                        if b.clicked() {
                            self.mudar_relacao(&c.chave, &c.nome, None);
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(egui::RichText::new(&c.nome).color(CINZA)).truncate());
                        });
                    });
                }
            });
        }
        paragrafo(ui, "Bloquear não apaga o que a pessoa já gravou, nem o endereço IP que ela já viu. Se ela criar outra identidade, volta como outra pessoa.");
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label("Sua identidade");
            paragrafo(ui, "Uma chave guardada só neste computador prova aos outros que você é você, em todas as salas. Apagar os ajustes do app cria outra.");
            if secundario(ui, None, "Criar nova identidade").clicked() {
                self.conversa = Some(Conversa::NovaIdentidade);
            }
        });
    }
}
