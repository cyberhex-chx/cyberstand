//! As salas da pessoa: criar, entrar, mudar e esquecer.

use super::{icones::Icone, pecas::*, rosto::Perfil, App, Pagina};
use crate::{
    config::{e_antigo, novo_segredo, pede_senha, Guardada},
    sala::{Evento, Painel},
};
use eframe::egui::{self, vec2, Frame, Margin, Sense, Ui};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const NOME_MAX: usize = 40;
const SENHA_MAX: usize = 64;

/// Pedido de entrada à espera de a pessoa confirmar a troca ou dizer a senha.
pub(super) struct Convite {
    pub link: String,
    pub senha: String,
    pub falta_senha: bool,
}

#[derive(Default)]
pub(super) struct Nova {
    pub nome: String,
    pub senha: String,
}

/// O que não tem volta pede um segundo clique.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Certeza {
    Codigo,
    Apagar,
}

pub(super) struct Edicao {
    pub segredo: String,
    pub nome: String,
    pub senha: String,
    /// Só entra quem for aprovado.
    pub fechada: bool,
    pub certeza: Option<Certeza>,
}

enum Pedido {
    Ir(String),
    Sair,
    Copiar(String),
    /// O link num código QR.
    Qr(String),
    /// Mudar a foto e a cor.
    Cara(String),
    /// Abre a edição na página das salas, venha de onde vier.
    Abrir(Edicao),
    Editar(String),
    Esquecer(String),
}

pub(super) fn hoje() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn ha_quanto(quando: u64, agora: u64) -> String {
    match agora.saturating_sub(quando) {
        s if s < 3600 => "há pouco".into(),
        s if s < 86_400 => format!("há {} h", s / 3600),
        s if s < 172_800 => "há 1 dia".into(),
        s => format!("há {} dias", s / 86_400),
    }
}

fn detalhes(g: &Guardada, agora: u64) -> String {
    let mut v = vec![if g.minha { "Criada por você".to_string() } else { "De um amigo".into() }];
    if !g.minha && !g.nome.is_empty() && !g.nomes.is_empty() {
        v = vec![g.nomes.join(", ")];
    }
    if !g.senha.is_empty() {
        v.push("com senha".into());
    }
    if g.regras.fechada {
        v.push("só aprovados".into());
    }
    if g.quando > 0 {
        v.push(ha_quanto(g.quando, agora));
    }
    v.join(", ")
}

/// Verdadeiro se a pessoa terminou com Enter.
fn campo(ui: &mut Ui, texto: &mut String, nome: &str, dica: &str, max: usize, largura: f32) -> bool {
    let r = ui.add(egui::TextEdit::singleline(texto).hint_text(dica).char_limit(max).margin(Margin::symmetric(12, 9)).desired_width(largura));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, nome));
    r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

/// Coberta até a pessoa pedir para ver: ela pode estar transmitindo a tela.
pub(super) fn campo_da_senha(ui: &mut Ui, texto: &mut String, nome: &str, dica: &str, largura: f32) -> bool {
    ui.horizontal(|ui| {
        let id = ui.scope_id().with(("mostrar", nome));
        let mut mostrar = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        let e = egui::TextEdit::singleline(texto).password(!mostrar).hint_text(dica).char_limit(SENHA_MAX).margin(Margin::symmetric(12, 9));
        let r = ui.add(e.desired_width((largura.min(ui.available_width()) - 44.0).max(60.0)));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, nome));
        if so_icone(ui, Icone::Olho, if mostrar { "Esconder a senha" } else { "Mostrar a senha" }, mostrar).clicked() {
            mostrar = !mostrar;
            ui.data_mut(|d| d.insert_temp(id, mostrar));
        }
        r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
    })
    .inner
}

fn cartao(ui: &mut Ui, titulo: &str, conteudo: impl FnOnce(&mut Ui)) {
    Frame::new().fill(CARVAO).corner_radius(CANTO).inner_margin(Margin::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        // Em colunas o texto seria justificado, com buracos entre as palavras.
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.label(forte(titulo, 18.0));
            conteudo(ui);
        });
    });
}

impl App {
    /// Atende um código, link ou sala da lista. Falso se não é nenhum deles.
    /// Trocar de sala leva a nossa transmissão junto; isso a pessoa decide.
    pub(super) fn ir_para(&mut self, link: &str) -> bool {
        let Ok(d) = self.cfg.destino(link, None) else { return false };
        let (aqui, no_ar) = {
            let p = self.painel.lock().unwrap();
            (p.sala.as_ref().is_some_and(|o| o.segredo == d.segredo), p.no_ar.is_some())
        };
        let falta_senha = !d.minha && d.senha.is_empty() && pede_senha(link);
        if aqui {
            self.pagina = Pagina::Sala;
        } else if no_ar || falta_senha {
            self.convite = Some(Convite { link: link.trim().into(), senha: String::new(), falta_senha });
        } else {
            self.entrar_em(link, None);
        }
        true
    }

    /// Entra e guarda a sala na lista. `senha` substitui a que já conhecíamos.
    pub(super) fn entrar_em(&mut self, link: &str, senha: Option<&str>) {
        let Ok(d) = self.cfg.destino(link, senha) else { return };
        match self.cfg.salas.iter_mut().find(|g| g.segredo == d.segredo) {
            Some(g) => {
                g.quando = hoje();
                g.senha = d.senha.clone();
                if !g.minha {
                    g.link = link.trim().into();
                }
            }
            None => {
                let g = Guardada { segredo: d.segredo.clone(), senha: d.senha.clone(), link: link.trim().into(), quando: hoje(), ..Default::default() };
                self.cfg.salas.insert(0, g);
            }
        }
        self.salvar();
        let _ = self.tx.send(Evento::Entrar(d));
        self.indo = Some(Instant::now());
        self.pagina = Pagina::Sala;
    }

    pub(super) fn sair_da_sala(&mut self) {
        let _ = self.tx.send(Evento::SairDaSala);
        self.indo = None;
        self.pagina = Pagina::Salas;
    }

    /// Guarda o nome da sala e quem estava lá, que é como se reconhece uma depois.
    pub(super) fn lembrar(&mut self, p: &Painel) {
        let Some(o) = &p.sala else { return };
        // Vale também para as nossas: quem foi aprovado continua depois de fechar o app.
        if let Some(g) = self.cfg.salas.iter_mut().find(|g| g.segredo == o.segredo && !o.dono.is_empty() && (&g.dono, &g.regras) != (&o.dono, &o.regras)) {
            (g.dono, g.regras) = (o.dono.clone(), o.regras.clone());
            self.salvar();
        }
        let Some(g) = self.cfg.salas.iter_mut().find(|g| g.segredo == o.segredo && !g.minha) else { return };
        let mut nomes: Vec<String> = p.transmissoes.iter().map(|t| &t.quem).chain(p.pessoas.iter().map(|x| &x.nome)).filter(|n| !n.trim().is_empty()).cloned().collect();
        nomes.sort();
        nomes.dedup();
        nomes.truncate(4);
        // Gente saindo não apaga o que já sabemos.
        let gente = nomes.len() > g.nomes.len() || (nomes.len() == g.nomes.len() && nomes != g.nomes);
        if gente {
            g.nomes = nomes;
        }
        // A foto chega depois do anúncio; até lá fica a de antes.
        let foto = match o.rosto.avatar.as_str() {
            _ if o.cara == 0 => None,
            "" => (!g.avatar.is_empty()).then(Default::default),
            h if self.caras.get(&g.segredo).and_then(|(_, a)| a.as_ref()).is_some_and(|a| a.hash == h) => None,
            h => p.avatares.get(h).map(|a| a.em_base64().into()),
        };
        if gente || foto.is_some() || (&g.nome, g.cor, g.cara) != (&o.nome, o.rosto.cor, o.cara) {
            (g.nome, g.cor, g.cara) = (o.nome.clone(), o.rosto.cor, o.cara);
            if let Some(f) = foto {
                g.avatar = f;
            }
            self.salvar();
        }
    }

    pub(super) fn convite_pendente(&mut self, ui: &mut Ui, p: &Painel) {
        let Some(mut c) = self.convite.take() else { return };
        let moldura = Frame::new().fill(CARVAO).stroke(egui::Stroke::new(1.0, GRAFITE)).corner_radius(10).inner_margin(Margin::same(20));
        let (mut ir, mut desistir) = (false, false);
        let m = egui::Modal::new(egui::Id::unique("convite")).frame(moldura).show(ui.ctx(), |ui| {
            ui.set_width((ui.ctx().content_rect().width() - 80.0).clamp(240.0, 400.0));
            ui.label(forte(if c.falta_senha { "Esta sala tem senha" } else { "Trocar de sala?" }, 19.0));
            if c.falta_senha {
                paragrafo(ui, "Peça a senha a quem convidou você. Ela fica guardada neste computador.");
                ir |= campo_da_senha(ui, &mut c.senha, "Senha da sala", "Senha", f32::INFINITY);
            }
            if p.no_ar.is_some() {
                ui.add(egui::Label::new("Você está transmitindo: a transmissão sai desta sala e passa a aparecer na outra.").wrap());
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ir |= principal(ui, None, if p.no_ar.is_some() { "Trocar de sala" } else { "Entrar na sala" }).clicked();
                desistir = secundario(ui, None, if p.sala.is_some() { "Ficar aqui" } else { "Cancelar" }).clicked();
            });
        });
        if ir {
            self.entrar_em(&c.link, c.falta_senha.then_some(c.senha.as_str()));
        } else if !desistir && !m.should_close() {
            self.convite = Some(c);
        }
    }

    /// Só descobrimos que a senha não serve quando alguém da sala fala.
    pub(super) fn senha_que_nao_serve(&mut self, ui: &mut Ui, p: &Painel) {
        let Some(o) = p.sala.as_ref().filter(|o| o.senha_errada) else { return };
        faixa(ui, tema().claro, |ui| {
            ui.label(forte(if o.com_senha { "A senha não confere" } else { "Esta sala tem senha" }, 15.5));
            paragrafo(ui, if o.com_senha { "Ela pode ter mudado: peça a nova a quem convidou você. Se a sala não tem mais senha, deixe em branco." } else { "Há gente aqui, mas só quem tem a senha entra. Peça a quem convidou você." });
            let mut ir = campo_da_senha(ui, &mut self.outra_senha, "Senha da sala", "Senha", 320.0);
            ir |= principal(ui, None, "Tentar de novo").clicked();
            if ir && (o.com_senha || !self.outra_senha.trim().is_empty()) {
                let link = self.cfg.sala(&o.segredo).map(Guardada::endereco).unwrap_or_else(|| o.segredo.clone());
                let senha = std::mem::take(&mut self.outra_senha);
                self.entrar_em(&link, Some(&senha));
            }
        });
    }

    /// As salas usadas por último, sob o item "Salas" da lateral.
    pub(super) fn salas_na_lateral(&mut self, ui: &mut Ui, p: &Painel, cabem: usize) {
        let atual = p.sala.as_ref().map(|o| o.segredo.as_str());
        let mut v: Vec<(usize, &Guardada)> = self.cfg.salas.iter().enumerate().collect();
        v.sort_by_key(|(_, g)| (Some(g.segredo.as_str()) != atual, std::cmp::Reverse(g.quando)));
        v.truncate(cabem);
        // Entrar numa não a muda de lugar.
        v.sort_by_key(|(i, _)| *i);
        let mut pedido = None;
        for (_, g) in v {
            let aqui = Some(g.segredo.as_str()) == atual;
            let titulo = g.titulo();
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
            let nome = if aqui { format!("Ver a sala {titulo}") } else { format!("Entrar na sala {titulo}") };
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, aqui, &nome));
            let aberta = aqui && self.pagina == Pagina::Sala;
            if aberta || resp.hovered() {
                ui.painter().rect_filled(r, CANTO, if aberta { GRAFITE } else { CARVAO });
            }
            let (rosto, onde) = (self.rosto_da_sala(g), egui::pos2(r.left() + 36.0, r.center().y));
            if rosto == Default::default() {
                let icone = if g.senha.is_empty() { Icone::Sala } else { Icone::Cadeado };
                super::icones::no_centro(ui.painter(), onde, 16.0, icone, if aqui { tema().claro } else { CINZA });
            } else {
                self.rostos.pintar(ui, onde, 10.0, &titulo, &rosto);
            }
            cortado_no_meio(ui, egui::pos2(r.left() + 54.0, r.center().y), r.width() - 60.0, &titulo, egui::FontId::proportional(14.5), if aqui { BRANCO } else { CINZA });
            foco(ui, &resp);
            pedido = self.menu_da_sala(&resp, g, aqui, p.no_ar.is_some()).or(pedido);
            if resp.on_hover_text(&titulo).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                pedido = Some(Pedido::Ir(g.endereco()));
            }
        }
        self.atender(ui.ctx(), pedido);
    }

    /// Botão direito numa sala, na lateral ou na página.
    fn menu_da_sala(&self, r: &egui::Response, g: &Guardada, aqui: bool, no_ar: bool) -> Option<Pedido> {
        let mut pedido = None;
        let editar = |certeza| Pedido::Abrir(Edicao { segredo: g.segredo.clone(), nome: g.nome.clone(), senha: g.senha.clone(), fechada: g.regras.fechada, certeza });
        menu(r, |ui| {
            ui.add(egui::Label::new(fraco(g.titulo())).truncate());
            if opcao_do_menu(ui, Icone::Sala, if aqui { "Ver a sala" } else { "Entrar" }) {
                pedido = Some(Pedido::Ir(g.endereco()));
            }
            if opcao_do_menu(ui, Icone::Link, if g.senha.is_empty() { "Copiar o link" } else { "Copiar o link, sem a senha" }) {
                pedido = Some(Pedido::Copiar(self.cfg.link_de(self.porta, &g.segredo)));
            }
            if opcao_do_menu(ui, Icone::Qr, "Mostrar código QR") {
                pedido = Some(Pedido::Qr(g.segredo.clone()));
            }
            if opcao_do_menu(ui, Icone::Chave, "Copiar só o código") {
                pedido = Some(Pedido::Copiar(g.segredo.clone()));
            }
            ui.separator();
            if g.minha && opcao_do_menu(ui, Icone::Paleta, "Mudar foto e cor") {
                pedido = Some(Pedido::Cara(g.segredo.clone()));
            }
            if g.minha && opcao_do_menu(ui, Icone::Ajustes, "Mudar nome ou senha") {
                pedido = Some(editar(None));
            }
            if aqui && opcao_do_menu(ui, Icone::Sair, if no_ar { "Desconectar e parar de transmitir" } else { "Desconectar" }) {
                pedido = Some(Pedido::Sair);
            }
            if opcao_perigosa(ui, Icone::Lixeira, if g.minha { "Apagar a sala…" } else { "Sair da sala…" }) {
                pedido = Some(editar(Some(Certeza::Apagar)));
            }
        });
        pedido
    }

    fn atender(&mut self, ctx: &egui::Context, pedido: Option<Pedido>) {
        match pedido {
            Some(Pedido::Copiar(t)) => ctx.copy_text(t),
            Some(Pedido::Qr(s)) => self.mostrar_qr(&s),
            Some(Pedido::Cara(s)) => self.perfil = Some(Perfil::da_sala(s)),
            Some(Pedido::Abrir(e)) => {
                self.edicao = Some(e);
                self.pagina = Pagina::Salas;
            }
            Some(Pedido::Ir(l)) => {
                self.ir_para(&l);
            }
            Some(Pedido::Sair) => self.sair_da_sala(),
            Some(Pedido::Editar(s)) => {
                let ja = self.edicao.as_ref().is_some_and(|e| e.segredo == s);
                self.edicao = self.cfg.sala(&s).filter(|_| !ja).map(|g| Edicao { segredo: s.clone(), nome: g.nome.clone(), senha: g.senha.clone(), fechada: g.regras.fechada, certeza: None });
            }
            Some(Pedido::Esquecer(s)) => {
                let ja = self.edicao.as_ref().is_some_and(|e| e.segredo == s);
                self.edicao = (!ja).then(|| Edicao { segredo: s, nome: String::new(), senha: String::new(), fechada: false, certeza: Some(Certeza::Apagar) });
            }
            None => {}
        }
    }

    pub(super) fn pagina_salas(&mut self, ui: &mut Ui, p: &Painel) {
        self.titulo(ui, "Salas", "Cada sala tem seu link. Crie quantas quiser ou entre na de um amigo; dá para assistir e transmitir em qualquer uma.");
        if ui.available_width() >= 600.0 {
            ui.columns(2, |c| {
                self.criar(&mut c[0]);
                self.entrar_por_codigo(&mut c[1]);
            });
        } else {
            self.criar(ui);
            self.entrar_por_codigo(ui);
        }
        if self.cfg.salas.is_empty() {
            return;
        }
        ui.add_space(18.0);
        ui.label(forte("Suas salas", 18.0));
        let (mut pedido, agora) = (None, hoje());
        for g in self.cfg.salas.clone() {
            let aqui = p.sala.as_ref().is_some_and(|o| o.segredo == g.segredo);
            let titulo = g.titulo();
            let cartao = ui.scope_builder(egui::UiBuilder::new().id_salt(&g.segredo).sense(Sense::click()), |ui| {
                // Texto que se pode selecionar ficaria com o botão direito.
                ui.style_mut().interaction.selectable_labels = false;
                faixa(ui, if aqui { tema().claro } else { CARVAO }, |ui| {
                ui.allocate_ui_with_layout(vec2(ui.available_width(), 42.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if g.minha {
                        let aberta = self.edicao.as_ref().is_some_and(|e| e.segredo == g.segredo);
                        if so_icone(ui, Icone::Ajustes, &format!("Mudar a sala {titulo}"), aberta).clicked() {
                            pedido = Some(Pedido::Editar(g.segredo.clone()));
                        }
                    } else {
                        let aberta = self.edicao.as_ref().is_some_and(|e| e.segredo == g.segredo);
                        if so_icone_perigoso(ui, Icone::Lixeira, &format!("Sair da sala {titulo}"), aberta).clicked() {
                            pedido = Some(Pedido::Esquecer(g.segredo.clone()));
                        }
                    }
                    if aqui {
                        if secundario(ui, Some(Icone::Sair), "Desconectar").on_hover_text("A sala continua na lista").clicked() {
                            pedido = Some(Pedido::Sair);
                        }
                    } else {
                        let r = secundario(ui, None, "Entrar");
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Entrar em {titulo}")));
                        if r.clicked() {
                            pedido = Some(Pedido::Ir(g.endereco()));
                        }
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    self.rostos.mostrar(ui, 19.0, &titulo, &self.rosto_da_sala(&g));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add(egui::Label::new(forte(&titulo, 15.5)).truncate());
                        let d = if aqui { "Você está aqui".into() } else { detalhes(&g, agora) };
                        ui.add(egui::Label::new(fraco(d)).truncate());
                    });
                    });
                });
                if self.edicao.as_ref().is_some_and(|e| e.segredo == g.segredo) {
                    self.editar(ui, &g, aqui, &p.eu);
                }
                });
            });
            pedido = self.menu_da_sala(&cartao.response, &g, aqui, p.no_ar.is_some()).or(pedido);
        }
        self.atender(ui.ctx(), pedido);
    }

    fn criar(&mut self, ui: &mut Ui) {
        let mut ir = false;
        cartao(ui, "Criar uma sala", |ui| {
            ir |= campo(ui, &mut self.nova.nome, "Nome da sala nova", "Nome (opcional)", NOME_MAX, f32::INFINITY);
            ir |= campo_da_senha(ui, &mut self.nova.senha, "Senha da sala nova", "Senha (opcional)", f32::INFINITY);
            ir |= principal(ui, None, "Criar sala").clicked();
        });
        if ir {
            let n = std::mem::take(&mut self.nova);
            let segredo = self.cfg.criar_sala(&n.nome, &n.senha);
            self.salvar();
            self.ir_para(&segredo);
        }
    }

    fn entrar_por_codigo(&mut self, ui: &mut Ui) {
        cartao(ui, "Entrar com um código", |ui| {
            let antes = self.convidado.clone();
            let mut ir = campo(ui, &mut self.convidado, "Código ou link da sala", "Código ou link da sala", 2000, f32::INFINITY);
            if antes != self.convidado {
                self.link_ruim = false;
            }
            if self.link_ruim {
                ui.add(egui::Label::new("Não reconheci esse código ou link. O código tem 10 letras e números, como k7m2p-9xq4t.").wrap());
            } else {
                paragrafo(ui, "Se a sala tiver senha, ela é pedida em seguida.");
            }
            ir |= principal(ui, None, "Entrar").clicked();
            if ir && !self.convidado.trim().is_empty() {
                let l = self.convidado.clone();
                self.link_ruim = !self.ir_para(&l);
                if !self.link_ruim {
                    self.convidado.clear();
                }
            }
        });
    }

    fn esquecer(&mut self, g: &Guardada, aqui: bool) {
        if aqui {
            self.sair_da_sala();
        }
        self.cfg.esquecer(&g.segredo);
        self.salvar();
    }

    /// Desconectar é até a próxima; isto é de vez, então explica o que se perde.
    fn tirar_da_lista(&mut self, ui: &mut Ui, g: &Guardada, aqui: bool, e: Edicao) {
        ui.label(forte("Sair desta sala?", 15.5));
        let volta = if g.senha.is_empty() { "Para voltar, você vai precisar do código ou do link." } else { "Para voltar, você vai precisar do código ou do link, e da senha." };
        paragrafo(ui, format!("Ela some da sua lista. {volta} A sala continua existindo para os outros."));
        ui.horizontal_wrapped(|ui| {
            let sim = perigoso(ui, None, "Sair da sala").clicked();
            let nao = secundario(ui, None, "Cancelar").clicked();
            if sim {
                self.esquecer(g, aqui);
            } else if !nao {
                self.edicao = Some(e);
            }
        });
    }

    /// Nome, senha e código de uma sala nossa.
    fn editar(&mut self, ui: &mut Ui, g: &Guardada, aqui: bool, eu: &str) {
        let Some(mut e) = self.edicao.take() else { return };
        ui.add_space(6.0);
        if !g.minha {
            return self.tirar_da_lista(ui, g, aqui, e);
        }
        let mut salvar = campo(ui, &mut e.nome, "Nome da sala", "Nome (opcional)", NOME_MAX, 320.0);
        salvar |= campo_da_senha(ui, &mut e.senha, "Senha da sala", "Sem senha", 364.0);
        let nova_senha = e.senha.trim() != g.senha;
        if nova_senha {
            paragrafo(ui, if e.senha.trim().is_empty() { "Sem senha, quem tiver o link entra. Quem está na sala é desconectado." } else { "Quem está na sala é desconectado e precisa da senha nova. Ela não vai no link: mande à parte." });
        }
        ui.horizontal(|ui| {
            chave(ui, &mut e.fechada, "Só entra quem eu aprovar");
            ui.label("Só entra quem eu aprovar");
        });
        if e.fechada {
            paragrafo(ui, "Quem abre o link espera a sua resposta, que só chega com você na sala. Quem já está nela continua. Quem usa a versão 1.5 ou anterior não entra, e quem transmite por uma delas não segue esta regra.");
        }
        match e.certeza {
            None => {
                ui.horizontal_wrapped(|ui| {
                    salvar |= principal(ui, None, "Salvar").clicked();
                    if secundario(ui, None, "Foto e cor").clicked() {
                        self.perfil = Some(Perfil::da_sala(g.segredo.clone()));
                    }
                    if secundario(ui, None, "Trocar o código").clicked() {
                        e.certeza = Some(Certeza::Codigo);
                    }
                    if perigoso(ui, Some(Icone::Lixeira), "Apagar a sala").clicked() {
                        e.certeza = Some(Certeza::Apagar);
                    }
                });
            }
            Some(c) => {
                let codigo = c == Certeza::Codigo;
                paragrafo(ui, match (codigo, e_antigo(&g.segredo)) {
                    (true, true) => "Seu código ainda é o comprido; o novo tem 10 letras e números. O link antigo para de funcionar e todos são desconectados.",
                    (true, _) => "O código e o link antigos param de funcionar e todos são desconectados.",
                    _ if aqui => "Você sai da sala, para de transmitir e ela some da sua lista, sem volta. Quem tem o link ainda pode se encontrar nela.",
                    _ => "A sala some da sua lista, sem volta. Quem tem o link ainda pode se encontrar nela.",
                });
                let (mut sim, mut nao) = (false, false);
                ui.horizontal_wrapped(|ui| {
                    sim = perigoso(ui, None, if codigo { "Trocar e desconectar" } else { "Apagar para sempre" }).clicked();
                    nao = secundario(ui, None, "Cancelar").clicked();
                });
                if nao {
                    e.certeza = None;
                }
                if sim && !codigo {
                    return self.esquecer(g, aqui);
                }
                if sim {
                    let novo = novo_segredo();
                    self.cfg.trocar_codigo(&g.segredo, &novo);
                    self.salvar();
                    if aqui {
                        self.entrar_em(&novo, None);
                    }
                    return;
                }
                salvar = false;
            }
        }
        if !salvar {
            self.edicao = Some(e);
            return;
        }
        if let Some(s) = self.cfg.salas.iter_mut().find(|s| s.segredo == g.segredo) {
            (s.nome, s.senha) = (e.nome.trim().into(), e.senha.trim().into());
            // Nesta sala agora, quem muda as regras é ela, que as assina.
            if (!aqui || nova_senha) && s.regras.fechada != e.fechada {
                s.regras.fechada = e.fechada;
                s.regras.mudar(hoje());
                if s.dono.is_empty() {
                    s.dono = eu.into();
                }
            }
        }
        if aqui && !nova_senha && g.regras.fechada != e.fechada {
            let _ = self.tx.send(Evento::Regras(crate::pessoas::Regras { fechada: e.fechada, ..g.regras.clone() }));
        }
        self.salvar();
        if aqui && nova_senha {
            self.entrar_em(&g.segredo, None);
        } else if aqui {
            let _ = self.tx.send(Evento::Renomear(e.nome.trim().into()));
        }
    }
}
