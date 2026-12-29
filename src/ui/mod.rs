//! A janela do app: navegação à esquerda, conteúdo no meio, controles embaixo.

mod ajustes;
pub mod arranjo;
mod icones;
mod mesa;
mod pecas;
mod salas;
mod seletor;
#[cfg(test)]
mod testes;

use crate::{
    aba::{self, Situacao},
    atualizar::{self, Atualizador, Estado},
    config::Config,
    discord,
    mesa::Mesa,
    palco::{self, Pintor},
    plataforma::{Janela, Qualidade},
    sala::{Evento, Painel, Pessoa, Sala, Transmissao, MINHA},
};
use anyhow::{anyhow, Result};
use eframe::egui::{self, vec2, Align2, Color32, Frame, Margin, Rect, Sense, Ui};
use arranjo::Modo;
use icones::Icone;
use pecas::*;
use mesa::{noticia_do_clipe, Consulta};
use seletor::{Aba, Vitrine};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

const BARRA: f32 = 68.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Pagina {
    Sala,
    Salas,
    Ajustes,
}

struct App {
    cfg: Config,
    porta: u16,
    tx: Sender<Evento>,
    painel: Arc<Mutex<Painel>>,
    pagina: Pagina,
    vitrine: Arc<Mutex<Vitrine>>,
    /// Com o seletor do que transmitir aberto.
    escolhendo: bool,
    aba: Aba,
    escolhida: Option<Janela>,
    copiado: Option<Instant>,
    codigo_copiado: Option<Instant>,
    mago: Option<egui::TextureHandle>,
    nova: salas::Nova,
    edicao: Option<salas::Edicao>,
    /// Senha sendo digitada depois de uma que não serviu.
    outra_senha: String,
    /// Pedimos para entrar em uma sala e ela ainda não abriu.
    indo: Option<Instant>,
    /// Ação cujo atalho está esperando a pessoa apertar as teclas.
    gravando_tecla: Option<crate::atalhos::Acao>,
    /// Links abertos no navegador ou no Discord.
    convites: Receiver<String>,
    /// Sala pedida, à espera de confirmação ou da senha.
    convite: Option<salas::Convite>,
    /// Link de amigo sendo digitado.
    convidado: String,
    /// O nome que a sala já conhece, para avisar só quando a edição termina.
    nome_avisado: String,
    editando_nome: bool,
    link_ruim: bool,
    /// O que aconteceu ao salvar o registro.
    registro_salvo: Option<String>,
    pintor: Arc<Mutex<Pintor>>,
    /// Transmissão que ocupa o palco inteiro.
    ampliada: Option<String>,
    /// A grande no arranjo de destaque.
    grande: Option<String>,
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
    mesa: Arc<Mesa>,
    consulta: Arc<Mutex<Consulta>>,
    camera_do_canto: Option<String>,
    _sala: Option<Sala>,
}

pub fn abrir(cfg: Config, porta: u16, convites: Receiver<String>) -> Result<()> {
    let tela: Arc<OnceLock<egui::Context>> = Default::default();
    let sala = {
        // A janela só existe depois; até lá não há o que redesenhar.
        let t = tela.clone();
        Sala::abrir(cfg.clone(), None, Arc::new(move || {
            if let Some(c) = t.get() {
                c.request_repaint();
            }
        }))?
    };
    let vitrine: Arc<Mutex<Vitrine>> = Default::default();
    seletor::vigiar(vitrine.clone(), tela.clone());
    let consulta: Arc<Mutex<Consulta>> = Default::default();
    mesa::vigiar(consulta.clone(), tela.clone());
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
    let (tx, painel) = (sala.tx.clone(), sala.painel.clone());
    let no_discord = Arc::new(Mutex::new(escolha_do_discord(&cfg, porta)));
    crate::avisos::LIGADOS.store(cfg.sons, Ordering::Relaxed);
    crate::avisos::VOLUME.store(cfg.sons_volume, Ordering::Relaxed);
    crate::atalhos::entregar_a(sala.tx.clone());
    #[cfg(windows)]
    if cfg.atalhos {
        crate::atalhos::reservar(cfg.teclas.clone());
    }
    let bandeja = crate::bandeja::Bandeja::abrir(sala.painel.clone(), tela.clone(), sala.tx.clone(), sala.mesa.clone());
    discord::iniciar(no_discord.clone(), sala.painel.clone());
    let app = App {
        atualizacao: atualizador.estado.clone(),
        atualizador: Some(atualizador),
        atualiza_sozinho,
        reabrir: reabrir_app,
        no_discord,
        convites,
        vitrine,
        consulta,
        mesa: sala.mesa.clone(),
        _sala: Some(sala),
        ..App::novo(cfg, porta, tx, painel)
    };
    let icone = eframe::icon_data::from_png_bytes(include_bytes!("../../linux/cyberstand.png")).unwrap_or_default();
    let opcoes = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1120.0, 720.0]).with_min_inner_size([420.0, 480.0]).with_app_id("cyberstand").with_icon(icone),
        ..Default::default()
    };
    eframe::run_native(
        "cyberstand.",
        opcoes,
        Box::new(move |cc| {
            vestir(&cc.egui_ctx);
            if let Some(gl) = &cc.gl {
                use eframe::glow::{self, HasContext};
                let (placa, versao) = unsafe { (gl.get_parameter_string(glow::RENDERER), gl.get_parameter_string(glow::VERSION)) };
                crate::anotar!("placa: {placa}; OpenGL {versao}");
            }
            let _ = tela.set(cc.egui_ctx.clone());
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow!("interface: {e}"))?;
    drop(bandeja);
    // A janela já fechou e a sala já foi encerrada.
    let pronto = pronto.lock().unwrap().take();
    Atualizador::concluir(pronto, reabrir.load(Ordering::Relaxed))
}

/// Todos da sala, primeiro quem está ao vivo.
fn na_sala(p: &Painel) -> Vec<Pessoa> {
    let ao_vivo = |id: &str| p.transmissoes.iter().any(|t| t.id == id);
    let mut v = p.pessoas.clone();
    // Quem transmite pode ter se anunciado e ainda não ter se apresentado.
    v.extend(p.transmissoes.iter().filter(|t| !p.pessoas.iter().any(|x| x.id == t.id)).map(|t| Pessoa { id: t.id.clone(), nome: t.quem.clone(), ..Default::default() }));
    v.sort_by_key(|x| !ao_vivo(&x.id));
    v
}

/// A pessoa ao vivo é um botão que abre a transmissão dela.
fn ao_vivo_na_lateral(ui: &mut Ui, larga: bool, x: &Pessoa, a: &Transmissao, detalhe: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(if larga { ui.available_width() } else { 44.0 }, if larga { 48.0 } else { 36.0 }), Sense::click());
    let nome = format!("{} {}, ao vivo: {}", if a.vendo { "Mostrar" } else { "Assistir" }, x.nome, a.app);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, a.vendo, &nome));
    let fundo = match (resp.hovered(), a.vendo) {
        (true, _) => CHUMBO,
        (_, true) => GRAFITE,
        _ => CARVAO,
    };
    ui.painter().rect_filled(r, CANTO, fundo);
    let onde = Rect::from_min_size(egui::pos2(r.left() + 4.0, r.center().y - 12.0), vec2(36.0, 24.0));
    lamina(&mut ui.new_child(egui::UiBuilder::new().max_rect(onde).id_salt(&x.id)), &x.nome, x.assistindo);
    let ponto = onde.right_top() + vec2(-2.0, 1.0);
    ui.painter().circle_filled(ponto, 6.5, fundo);
    ui.painter().circle_filled(ponto, 4.5, AO_VIVO);
    if larga {
        let (x0, largura) = (onde.right() + 9.0, r.right() - onde.right() - 15.0);
        cortado(ui, egui::pos2(x0, r.top() + 4.0), largura, &x.nome, egui::FontId::proportional(15.5), BRANCO);
        let selo = ui.painter().layout_no_wrap("AO VIVO".into(), fonte_forte(11.5), BRANCO);
        let fita = Rect::from_min_size(egui::pos2(x0, r.top() + 26.0), selo.size() + vec2(8.0, 2.0));
        ui.painter().rect_filled(fita, 3, SELO);
        ui.painter().galley(fita.min + vec2(4.0, 1.0), selo, BRANCO);
        cortado(ui, egui::pos2(fita.right() + 6.0, r.top() + 25.0), largura - fita.width() - 6.0, &a.app, egui::FontId::proportional(13.5), CINZA);
    }
    foco(ui, &resp);
    resp.on_hover_text(format!("{nome} ({detalhe})")).on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn escolha_do_discord(cfg: &Config, porta: u16) -> discord::Escolha {
    discord::Escolha { mostrar: cfg.discord, link: cfg.discord_entrar.then(|| crate::convite::que_prefere_o_app(&cfg.link_de(porta, "{sala}"))) }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, quadro: &mut eframe::Frame) {
        self.desenhar(ui);
        if let Some(gl) = quadro.gl() {
            let p = self.painel.lock().unwrap();
            let vivas: Vec<&str> = p.transmissoes.iter().chain(&p.minha).filter(|t| t.imagem.is_some()).map(|t| t.id.as_str()).collect();
            palco::limpar(gl, &self.pintor, &vivas);
        }
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }
}

impl App {
    fn novo(cfg: Config, porta: u16, tx: Sender<Evento>, painel: Arc<Mutex<Painel>>) -> Self {
        Self {
            nome_avisado: cfg.nome.clone(),
            cfg,
            porta,
            tx,
            painel,
            pagina: Pagina::Sala,
            vitrine: Default::default(),
            escolhendo: false,
            aba: Aba::default(),
            escolhida: None,
            copiado: None,
            codigo_copiado: None,
            mago: None,
            nova: Default::default(),
            edicao: None,
            outra_senha: String::new(),
            indo: None,
            gravando_tecla: None,
            convites: std::sync::mpsc::channel().1,
            convite: None,
            convidado: String::new(),
            editando_nome: false,
            link_ruim: false,
            registro_salvo: None,
            pintor: Default::default(),
            ampliada: None,
            grande: None,
            painel_oculto: false,
            tela_cheia: false,
            mexeu: Instant::now(),
            assistia: false,
            atualizacao: Default::default(),
            atualizador: None,
            atualiza_sozinho: Default::default(),
            reabrir: Default::default(),
            no_discord: Default::default(),
            mesa: Default::default(),
            consulta: Default::default(),
            camera_do_canto: None,
            _sala: None,
        }
    }

    fn salvar_registro(&mut self) {
        self.registro_salvo = Some(match crate::registro::salvar() {
            Ok(p) => format!("Salvo em {}", p.display()),
            Err(e) => format!("Não consegui salvar: {e:#}"),
        });
    }

    fn qualidade(&self) -> Qualidade {
        Qualidade { altura_max: self.cfg.altura_max, fps: self.cfg.fps, kbps: self.cfg.kbps }
    }

    fn salvar(&self) {
        *self.no_discord.lock().unwrap() = escolha_do_discord(&self.cfg, self.porta);
        crate::registro::esconder_ajustes(&self.cfg);
        // Nos testes não há sala, e os ajustes gravados seriam os da pessoa.
        if self._sala.is_none() {
            return;
        }
        if let Err(e) = self.cfg.salvar() {
            self.painel.lock().unwrap().aviso = Some(format!("não consegui salvar os ajustes: {e}"));
        }
    }

    fn receber_convites(&mut self, ui: &egui::Ui) {
        while let Ok(link) = self.convites.try_recv() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
            self.ir_para(&link);
            if self.convite.is_some() {
                self.cheia(ui, false);
                self.painel_oculto = false;
            }
        }
    }

    fn desenhar(&mut self, ui: &mut Ui) {
        let p = self.painel.lock().unwrap().clone();
        self.editando_nome = false;
        self.receber_convites(ui);
        self.lembrar(&p);
        self.indo.take_if(|d| p.sala.is_some() || d.elapsed() > Duration::from_secs(5));
        if self.pagina == Pagina::Sala && p.sala.is_none() && self.indo.is_none() {
            self.pagina = Pagina::Salas;
        }
        let vendo: Vec<&Transmissao> = p.transmissoes.iter().filter(|t| t.vendo).chain(&p.minha).collect();
        self.ampliada.take_if(|a| !vendo.iter().any(|t| t.id == *a));
        if vendo.is_empty() == self.assistia {
            self.assistia = !vendo.is_empty();
            if !self.assistia {
                self.cheia(ui, false);
                self.painel_oculto = false;
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::F11)) && self.assistia {
            self.pagina = Pagina::Sala;
            self.cheia(ui, !self.tela_cheia);
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && self.tela_cheia {
            self.cheia(ui, false);
        }
        let area = ui.available_rect_before_wrap();
        ui.painter().rect_filled(area, 0, PRETO);
        if self.pagina == Pagina::Sala && !vendo.is_empty() && (self.painel_oculto || self.tela_cheia) {
            self.palco(ui, area, &vendo);
        } else {
            let larga = area.width() >= 860.0;
            let x = area.left() + if larga { 252.0 } else { 60.0 };
            let y = area.bottom() - BARRA;
            self.lateral(ui, area.with_max_x(x), larga, &p);
            self.barra(ui, area.with_min_x(x).with_min_y(y), &p);
            self.conteudo(ui, area.with_min_x(x).with_max_y(y), &p, &vendo);
        }
        if !self.editando_nome && self.cfg.nome != self.nome_avisado {
            self.nome_avisado = self.cfg.nome.clone();
            self.salvar();
            let _ = self.tx.send(Evento::Nome(self.cfg.nome.clone()));
        }
        self.seletor(ui, &p);
        self.paineis_da_mesa(ui, &p);
        self.convite_pendente(ui, &p);
    }

    fn cheia(&mut self, ui: &egui::Ui, sim: bool) {
        if self.tela_cheia != sim {
            self.tela_cheia = sim;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(sim));
        }
    }

    fn lateral(&mut self, ui: &mut Ui, area: Rect, larga: bool, p: &Painel) {
        ui.painter().rect_filled(area, 0, LATERAL);
        let mago = self.mago.get_or_insert_with(|| {
            let i = eframe::icon_data::from_png_bytes(include_bytes!("../../marca/mago.png")).unwrap_or_default();
            let img = egui::ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba);
            ui.ctx().load_texture("mago", img, egui::TextureOptions::LINEAR)
        });
        let mago = (mago.id(), mago.resolution_vec2());
        ui.scope_builder(egui::UiBuilder::new().max_rect(area.shrink2(vec2(if larga { 12.0 } else { 8.0 }, 14.0))).id_salt("lateral"), |ui| {
            ui.horizontal(|ui| {
                let altura = if larga { 52.0 } else { 38.0 };
                ui.add(egui::Image::new((mago.0, mago.1 * (altura / mago.1.y))).max_width(44.0 + if larga { 40.0 } else { 0.0 }).alt_text("Mago, símbolo da cyberhex."));
                if larga {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.add_space(5.0);
                        ui.label(forte("cyberstand.", 19.0));
                        ui.label(fraco("Um projeto da cyberhex."));
                    });
                }
            });
            ui.add_space(12.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            if item(ui, larga, Icone::Grade, "Salas", self.pagina == Pagina::Salas).clicked() {
                self.pagina = Pagina::Salas;
            }
            if larga {
                self.salas_na_lateral(ui, p, if area.height() < 640.0 { 3 } else { 6 });
            } else if p.sala.is_some() && item(ui, larga, Icone::Sala, "Ver a sala", self.pagina == Pagina::Sala).clicked() {
                self.pagina = Pagina::Sala;
            }
            if item(ui, larga, Icone::Ajustes, "Ajustes", self.pagina == Pagina::Ajustes).clicked() {
                self.pagina = Pagina::Ajustes;
            }
            ui.add_space(14.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            self.meu_nome(ui, larga);
            ui.add_space(6.0);
            let gente = na_sala(p);
            if larga {
                ui.label(fraco(match (p.sinal_ok, gente.len()) {
                    _ if p.sala.is_none() => "Escolha uma sala para começar".to_string(),
                    (false, _) => "Entrando…".to_string(),
                    (_, 0) => "Só você por enquanto".to_string(),
                    (_, n) => format!("Na sala com você ({n})"),
                }));
            }
            egui::ScrollArea::vertical().id_salt("pessoas").auto_shrink([false, false]).show(ui, |ui| {
                for x in &gente {
                    let ao_vivo = p.transmissoes.iter().find(|t| t.id == x.id);
                    let t = if x.assistindo && x.medicao.perda >= 0.01 {
                        format!("vê você, {:.0} ms, perde {:.0}%", x.medicao.rtt_ms, x.medicao.perda * 100.0)
                    } else if x.assistindo {
                        format!("vê você, {:.0} ms", x.medicao.rtt_ms)
                    } else {
                        // Pode estar só vendo a transmissão de outra pessoa.
                        "na sala".into()
                    };
                    if let Some(a) = ao_vivo {
                        if ao_vivo_na_lateral(ui, larga, x, a, &t).clicked() {
                            self.abrir_transmissao(a, p);
                        }
                        continue;
                    }
                    ui.horizontal(|ui| {
                        let r = lamina(ui, &x.nome, x.assistindo);
                        if !larga {
                            r.on_hover_text(format!("{}: {t}", x.nome));
                            return;
                        }
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.add(egui::Label::new(&x.nome).truncate());
                            ui.add(egui::Label::new(fraco(t)).truncate());
                        });
                    });
                }
            });
        });
    }

    fn abrir_transmissao(&mut self, t: &Transmissao, p: &Painel) {
        self.pagina = Pagina::Sala;
        // Entre várias já abertas, clicar destaca a da pessoa.
        self.ampliada = None;
        self.grande = Some(t.id.clone());
        if self.cfg.modo != Modo::Destaque && t.vendo && p.transmissoes.iter().filter(|t| t.vendo).count() > 1 {
            self.ampliada = Some(t.id.clone());
        }
        if !t.vendo {
            let _ = self.tx.send(Evento::Assistir(t.id.clone(), true));
        }
    }

    /// Como os amigos nos veem. Na lateral estreita, abre ao clicar na inicial.
    fn meu_nome(&mut self, ui: &mut Ui, larga: bool) {
        if larga {
            ui.label(fraco("Seu nome"));
            self.campo_do_nome(ui, f32::INFINITY);
            return;
        }
        let r = lamina(ui, &self.cfg.nome, false).interact(egui::Sense::click()).on_hover_text("Seu nome").on_hover_cursor(egui::CursorIcon::PointingHand);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Mudar o seu nome"));
        foco(ui, &r);
        egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.label("Seu nome");
            self.campo_do_nome(ui, 180.0);
        });
    }

    fn campo_do_nome(&mut self, ui: &mut Ui, largura: f32) {
        let r = ui.add(egui::TextEdit::singleline(&mut self.cfg.nome).char_limit(24).hint_text("Como quer aparecer?").desired_width(largura));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Seu nome"));
        self.editando_nome = r.has_focus();
    }

    /// O que estamos transmitindo e as ações da sala, sempre à mão.
    fn barra(&mut self, ui: &mut Ui, area: Rect, p: &Painel) {
        ui.painter().rect_filled(area, 0, LATERAL);
        let estreita = area.width() < 620.0;
        // Sobra mais para dizer o que está no ar.
        let apertada = area.width() < 1000.0;
        ui.scope_builder(egui::UiBuilder::new().max_rect(area.shrink2(vec2(16.0, 12.0))).id_salt("barra").layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
            if let Some(atual) = &p.no_ar {
                if secundario(ui, Some(Icone::Parar), "Parar").clicked() {
                    let _ = self.tx.send(Evento::Parar);
                }
                let trocar = if apertada { so_icone(ui, Icone::Trocar, "Trocar", false) } else { secundario(ui, Some(Icone::Trocar), "Trocar") };
                if trocar.clicked() {
                    self.abrir_seletor(p);
                }
                if aba::situacao() == Situacao::SemJanela {
                    let nome = "Escolher a aba do som";
                    if (if estreita { so_icone(ui, Icone::Som, nome, false) } else { secundario(ui, Some(Icone::Som), nome) }).clicked() {
                        aba::reabrir(atual);
                    }
                }
                self.botoes_da_mesa(ui, p);
                self.convidar(ui, p, estreita);
                // Na janela estreita ele fica na bandeja e no atalho.
                if !estreita && self.cfg.clipes && so_icone(ui, Icone::Clipe, "Salvar os últimos 30 segundos", false).clicked() {
                    let _ = self.tx.send(Evento::Clipe(None));
                }
                let vejo = p.minha.is_some();
                // Na janela estreita não cabe tudo; esta também está nos ajustes.
                if !estreita && so_icone(ui, Icone::Olho, if vejo { "Esconder a minha transmissão" } else { "Ver a minha transmissão" }, vejo).clicked() {
                    self.ver_minha(!vejo);
                }
                let foto = self.vitrine.lock().unwrap().fotos.get(&atual.id).cloned().flatten();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if let Some(f) = foto.filter(|_| !estreita) {
                        let (r, _) = ui.allocate_exact_size(vec2(74.0, 42.0), Sense::hover());
                        ui.painter().rect_filled(r, 4, Color32::BLACK);
                        egui::Image::new((f.id(), f.resolution_vec2())).paint_at(ui, encaixar(r, f.resolution_vec2()));
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add(egui::Label::new(forte(format!("{}: {}", if p.pausada { "Pausada" } else { "No ar" }, atual.nome()), 15.5)).truncate());
                        if !noticia_do_clipe(ui, p.clipe.as_ref()) {
                            let som = self.resumo_do_som(p, atual);
                            ui.add(egui::Label::new(fraco(format!("{:.0} fps, {:.1} Mbps por pessoa, {som}", p.fps, p.kbps as f32 / 1000.0))).truncate());
                        }
                    });
                });
            } else if p.sala.is_none() {
                ui.add_enabled_ui(false, |ui| principal(ui, Some(Icone::Tela), "Transmitir"));
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(fraco("Entre em uma sala para transmitir")).truncate());
                });
            } else {
                if principal(ui, Some(Icone::Tela), "Transmitir").clicked() {
                    self.abrir_seletor(p);
                }
                self.convidar(ui, p, false);
                if !estreita && self.cfg.clipes && so_icone(ui, Icone::Clipe, "Salvar os últimos 30 segundos", false).clicked() {
                    let _ = self.tx.send(Evento::Clipe(None));
                }
                if so_icone(ui, Icone::Som, "O que vai no som", false).clicked() {
                    self.abrir_painel(mesa::Aberto::Som, p);
                }
                if !estreita {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        if !noticia_do_clipe(ui, p.clipe.as_ref()) {
                            ui.add(egui::Label::new(fraco("Você não está transmitindo")).truncate());
                        }
                    });
                }
            }
        });
    }

    fn convidar(&mut self, ui: &mut Ui, p: &Painel, estreita: bool) {
        let Some(sala) = &p.sala else { return };
        let recente = |t: Option<Instant>| t.is_some_and(|t| t.elapsed() < Duration::from_secs(2));
        let (icone, nome) = if recente(self.copiado) { (Icone::Certo, if sala.com_senha { "Link copiado, sem a senha" } else { "Link copiado" }) } else { (Icone::Link, "Convidar") };
        let r = if estreita { so_icone(ui, icone, nome, false) } else { secundario(ui, Some(icone), nome) };
        let dica = if sala.com_senha { "Copia o link da sala. A senha não vai nele: mande à parte." } else { "Copia o link da sala para mandar aos amigos" };
        if r.on_hover_text(dica).clicked() {
            ui.ctx().copy_text(self.cfg.link_de(self.porta, &sala.segredo));
            self.copiado = Some(Instant::now());
        }
        if estreita {
            return;
        }
        // O código não aparece escrito: a pessoa pode estar transmitindo a tela.
        let (icone, nome) = if recente(self.codigo_copiado) { (Icone::Certo, "Código copiado") } else { (Icone::Chave, "Copiar só o código da sala") };
        if so_icone(ui, icone, nome, false).clicked() {
            ui.ctx().copy_text(sala.segredo.clone());
            self.codigo_copiado = Some(Instant::now());
        }
    }

    fn ver_minha(&mut self, sim: bool) {
        let _ = self.tx.send(Evento::VerMinha(sim));
        if sim {
            self.pagina = Pagina::Sala;
        }
    }

    fn conteudo(&mut self, ui: &mut Ui, area: Rect, p: &Painel, vendo: &[&Transmissao]) {
        let assistindo = self.pagina == Pagina::Sala && !vendo.is_empty();
        let margem = if assistindo { 0.0 } else if area.width() < 560.0 { 16.0 } else { 28.0 };
        ui.scope_builder(egui::UiBuilder::new().max_rect(area).id_salt(("conteudo", self.pagina as u8)), |ui| {
            if assistindo {
                Frame::new().inner_margin(Margin::same(if self.tem_faixas(p) { 8 } else { 0 })).show(ui, |ui| self.faixas(ui, p));
                let resto: Vec<&Transmissao> = p.transmissoes.iter().filter(|t| !t.vendo).collect();
                let mut palco = area.with_min_y(ui.min_rect().bottom().max(area.top()));
                if !resto.is_empty() {
                    let tira = palco.with_min_y(palco.bottom() - 62.0);
                    palco.max.y = tira.top();
                    self.outras(ui, tira, &resto);
                }
                return self.palco(ui, palco, vendo);
            }
            egui::ScrollArea::vertical().id_salt("rolagem").auto_shrink([false, false]).show(ui, |ui| {
                Frame::new().inner_margin(Margin::symmetric(margem as i8, 22)).show(ui, |ui| {
                    // Em tela larga a coluna fica no meio, e não colada na lateral.
                    let mut coluna = ui.available_rect_before_wrap();
                    let largura = coluna.width().min(if self.pagina == Pagina::Sala { 1100.0 } else { 680.0 });
                    coluna = coluna.with_min_x(coluna.left() + ((coluna.width() - largura) / 2.0).floor());
                    coluna.set_width(largura);
                    ui.scope_builder(egui::UiBuilder::new().max_rect(coluna), |ui| {
                        self.faixas(ui, p);
                        match self.pagina {
                            Pagina::Sala => self.pagina_sala(ui, area, p),
                            Pagina::Salas => self.pagina_salas(ui, p),
                            Pagina::Ajustes => self.pagina_ajustes(ui, p),
                        }
                    });
                });
            });
        });
    }

    fn titulo(&self, ui: &mut Ui, t: &str, explica: &str) {
        ui.add(egui::Label::new(forte(t, 27.0)).wrap());
        if !explica.is_empty() {
            ui.add(egui::Label::new(egui::RichText::new(explica).color(CINZA)).wrap());
            ui.add_space(8.0);
        }
    }

    fn tem_faixas(&self, p: &Painel) -> bool {
        p.aviso.is_some() || p.esperando.is_some() || p.sala.as_ref().is_some_and(|o| o.senha_errada) || self.cfg.pagina.trim() == "local" || matches!(*self.atualizacao.lock().unwrap(), Estado::Pronta(_) | Estado::Manual(_))
    }

    /// Avisos e versão nova, no alto de qualquer página.
    fn faixas(&mut self, ui: &mut Ui, p: &Painel) {
        if let Some(a) = &p.aviso {
            faixa(ui, BRANCO, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if secundario(ui, None, "Salvar registro").on_hover_text("Arquivo para mandar a quem cuida do app").clicked() {
                            self.salvar_registro();
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.label(forte("!", 18.0));
                            ui.add(egui::Label::new(a).wrap());
                        });
                    });
                });
                if let Some(r) = &self.registro_salvo {
                    paragrafo(ui, r);
                }
            });
        }
        if let Some(j) = &p.esperando {
            faixa(ui, ROXO_VIVO, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if secundario(ui, None, "Cancelar").clicked() {
                            let _ = self.tx.send(Evento::Desistir);
                        }
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.add(egui::Label::new(forte(format!("Agora volte para {}", j.nome()), 15.5)).truncate());
                            paragrafo(ui, "A janela está minimizada. A transmissão começa sozinha quando você voltar para ela.");
                        });
                    });
                });
            });
        }
        self.senha_que_nao_serve(ui, p);
        if self.cfg.pagina.trim() == "local" {
            aviso(ui, "Com a página \"local\", o link só abre neste computador. Apague o endereço em Ajustes, Avançado, para convidar amigos.");
        }
        let e = self.atualizacao.lock().unwrap().clone();
        if let Estado::Pronta(v) | Estado::Manual(v) = &e {
            faixa(ui, ROXO_VIVO, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(forte(format!("Versão {v} disponível"), 15.5));
                        if matches!(e, Estado::Manual(_)) {
                            paragrafo(ui, "Esta cópia não se atualiza sozinha: baixe a nova versão e use-a no lugar desta.");
                        }
                        if matches!(e, Estado::Pronta(_)) {
                            paragrafo(ui, if p.no_ar.is_some() { "Entra quando você fechar o app. Reiniciar agora interrompe a sua transmissão." } else { "Já baixada. Entra quando você fechar o app." });
                        }
                    });
                    if matches!(e, Estado::Manual(_)) {
                        if principal(ui, None, "Baixar").clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(atualizar::pagina_do_release()));
                        }
                    } else if principal(ui, None, "Reiniciar e atualizar").clicked() {
                        self.reabrir.store(true, Ordering::Relaxed);
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
        }
        if self.tem_faixas(p) && self.pagina != Pagina::Sala {
            ui.add_space(10.0);
        }
    }

    /// Sala sem nenhum vídeo aberto: o que dá para ver e o que dá para fazer.
    fn pagina_sala(&mut self, ui: &mut Ui, area: Rect, p: &Painel) {
        if !p.transmissoes.is_empty() {
            self.titulo(ui, "Ao vivo na sala", "Escolha o que quer ver. Dá para abrir mais de uma ao mesmo tempo.");
            let (vao, util) = (12.0, ui.available_width());
            let colunas = ((util + vao) / (260.0 + vao)).floor().max(1.0) as usize;
            let l = ((util + vao) / colunas as f32 - vao).floor();
            ui.spacing_mut().item_spacing = vec2(vao, vao);
            for linha in p.transmissoes.chunks(colunas) {
                ui.horizontal(|ui| {
                    for t in linha {
                        Frame::new().fill(CARVAO).corner_radius(CANTO).inner_margin(Margin::same(16)).show(ui, |ui| {
                            ui.set_width(l - 32.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.add(egui::Label::new(forte(&t.quem, 18.0)).truncate());
                                ui.add(egui::Label::new(egui::RichText::new(t.problema.as_deref().unwrap_or(&t.app)).color(CINZA)).truncate());
                                ui.add_space(12.0);
                                if principal(ui, Some(Icone::Sala), "Assistir").clicked() {
                                    let _ = self.tx.send(Evento::Assistir(t.id.clone(), true));
                                }
                            });
                        });
                    }
                });
            }
            return;
        }
        let Some(sala) = &p.sala else {
            ui.label(fraco("Entrando na sala…"));
            return;
        };
        if sala.senha_errada {
            return; // A faixa já diz o que falta.
        }
        let titulo = self.cfg.sala(&sala.segredo).map(|g| g.titulo()).unwrap_or_default();
        let no_ar = p.no_ar.is_some();
        ui.add_space(((area.height() - 250.0) / 2.0 - 30.0).max(0.0));
        ui.vertical_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
            icones::no_centro(ui.painter(), r.center(), 56.0, if no_ar { Icone::Certo } else { Icone::Tela }, LILAS);
            ui.add_space(6.0);
            ui.add(egui::Label::new(fraco(titulo)).truncate());
            let (t, x) = match (no_ar, p.pessoas.is_empty(), !sala.minha) {
                (true, true, _) => ("Você está no ar", if sala.com_senha { "Convide os amigos: mande o link e, à parte, a senha." } else { "Convide os amigos: quem abrir o link já pode assistir." }),
                (true, ..) => ("Você está no ar", "Quando alguém mais transmitir, aparece aqui."),
                (_, _, true) => ("Ninguém está transmitindo", "Quando alguém começar, aparece aqui. Você também pode transmitir."),
                (_, true, _) => ("O que vamos assistir?", "Transmita um jogo ou convide os amigos para a sala."),
                _ => ("O que vamos assistir?", "Seus amigos já estão aqui. Transmita algo para eles."),
            };
            ui.add(egui::Label::new(forte(t, 27.0)).wrap());
            ui.add(egui::Label::new(egui::RichText::new(x).color(CINZA)).wrap());
            if no_ar {
                ui.add_space(8.0);
                if secundario(ui, Some(Icone::Olho), "Ver o que os amigos veem").clicked() {
                    self.ver_minha(true);
                }
            }
        });
    }

    /// Transmissões que ainda não abrimos, numa tira sob os vídeos.
    fn outras(&mut self, ui: &mut Ui, area: Rect, resto: &[&Transmissao]) {
        ui.painter().rect_filled(area, 0, PRETO);
        ui.scope_builder(egui::UiBuilder::new().max_rect(area.shrink2(vec2(12.0, 10.0))).id_salt("outras"), |ui| {
            egui::ScrollArea::horizontal().id_salt("tira").show(ui, |ui| {
                ui.allocate_ui_with_layout(vec2(ui.available_width(), 42.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.label(fraco("Também ao vivo:"));
                    for t in resto {
                        ui.label(forte(&t.quem, 15.0));
                        ui.label(fraco(t.problema.as_deref().unwrap_or(&t.app)));
                        if secundario(ui, Some(Icone::Sala), "Assistir").clicked() {
                            let _ = self.tx.send(Evento::Assistir(t.id.clone(), true));
                        }
                        ui.add_space(12.0);
                    }
                });
            });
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
        let mut mostrar: Vec<&Transmissao> = vendo.iter().copied().filter(|t| self.ampliada.as_ref().is_none_or(|a| *a == t.id)).collect();
        let modo = if mostrar.len() > 1 { self.cfg.modo } else { Modo::Grade };
        let nomes: Vec<(&str, &str)> = mostrar.iter().map(|t| (t.id.as_str(), t.quem.as_str())).collect();
        let mut divisorias = vec![];
        let lugares = match modo {
            Modo::Grade => palco::grade(area, mostrar.len(), 4.0),
            Modo::Destaque => {
                let i = mostrar.iter().position(|t| self.grande.as_ref() == Some(&t.id)).unwrap_or(0);
                // As outras continuam na mesma ordem na faixa.
                mostrar[..=i].rotate_right(1);
                arranjo::destaque(area, mostrar.len())
            }
            Modo::Livre => {
                self.cfg.livre.acomodar(&nomes, area);
                let (l, d) = self.cfg.livre.dividir(&nomes, area);
                divisorias = d;
                mostrar.iter().map(|t| l.iter().find(|x| x.0 == t.id).map_or(Rect::NOTHING, |x| x.1)).collect()
            }
        };
        let mut trocar = None;
        for (i, (t, r)) in mostrar.iter().zip(&lugares).enumerate() {
            let r = *r;
            let ponteiro = ui.rect_contains_pointer(r);
            let sentido = if modo == Modo::Livre { Sense::click_and_drag() } else { Sense::click() };
            let fundo = ui.interact(r, egui::Id::unique(("fonte", &t.id)), sentido);
            if let Some(i) = &t.imagem {
                palco::desenhar(ui, r, &t.id, i, &self.pintor);
            }
            if let Some(x) = t.problema.as_deref().or((!t.ligada).then_some("Conectando")) {
                let g = ui.painter().layout(x.into(), egui::FontId::proportional(15.5), CINZA, (r.width() - 40.0).max(60.0));
                ui.painter().galley(r.center() - g.size() / 2.0, g, CINZA);
            }
            if t.pausada && t.problema.is_none() {
                let g = ui.painter().layout_no_wrap("Pausada".into(), fonte_forte(17.0), BRANCO);
                let onde = Rect::from_center_size(r.center(), g.size() + vec2(28.0, 14.0));
                ui.painter().rect_filled(onde, CANTO, Color32::from_black_alpha(205));
                ui.painter().galley(onde.center() - g.size() / 2.0, g, BRANCO);
            }
            if self.cfg.latencia && t.id != MINHA && t.ligada {
                latencia(ui, r, t);
            }
            if modo == Modo::Destaque && i > 0 {
                let nome = format!("Destacar {}", t.quem);
                fundo.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &nome));
                if fundo.clicked() {
                    self.grande = Some(t.id.clone());
                }
                if ponteiro {
                    ui.painter().rect_stroke(r, 0, egui::Stroke::new(2.0, LILAS), egui::StrokeKind::Inside);
                }
                // Pequena demais para os controles: eles ficam na grande.
                cortado(ui, r.left_bottom() + vec2(8.0, -24.0), r.width() - 16.0, &t.quem, fonte_forte(13.5), BRANCO);
                continue;
            }
            if fundo.double_clicked() {
                self.cheia(ui, !self.tela_cheia);
            }
            if fundo.dragged() || fundo.drag_stopped() {
                ui.painter().rect_filled(r, 0, Color32::from_black_alpha(130));
                let alvo = ui.ctx().pointer_interact_pos().and_then(|p| lugares.iter().position(|l| l.contains(p))).filter(|a| *a != i);
                if let Some(a) = alvo {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    if fundo.drag_stopped() {
                        trocar = Some((t.id.clone(), mostrar[a].id.clone()));
                    } else {
                        ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("alvo"))).rect_stroke(lugares[a], 0, egui::Stroke::new(3.0, LILAS), egui::StrokeKind::Inside);
                    }
                }
            } else if acordado && (ponteiro || !t.ligada || ui.memory(|m| m.focused().is_some())) {
                self.controles(ui, r, t);
            }
        }
        let mut mudou = trocar.is_some();
        if let Some((a, b)) = trocar {
            self.cfg.livre.trocar(&a, &b);
        }
        for d in divisorias {
            let r = ui.interact(d.onde.expand(3.0), egui::Id::unique(("divisoria", &d.caminho)), Sense::drag());
            if r.hovered() || r.dragged() {
                ui.painter().rect_filled(d.onde.shrink(1.0), 0, LILAS);
                ui.ctx().set_cursor_icon(if d.lado_a_lado { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::ResizeVertical });
            }
            if let (true, Some(p)) = (r.dragged(), r.interact_pointer_pos()) {
                let f = if d.lado_a_lado { (p.x - d.area.left()) / d.area.width() } else { (p.y - d.area.top()) / d.area.height() };
                self.cfg.livre.ajustar(&d.caminho, f);
            }
            mudou |= r.drag_stopped();
        }
        if mudou {
            self.salvar();
        }
        if acordado {
            self.escolher_arranjo(ui, area, mostrar.len());
        }
    }

    /// Como dividir a tela e se a latência aparece, no alto do palco.
    fn escolher_arranjo(&mut self, ui: &mut Ui, area: Rect, quantas: usize) {
        let n = if quantas > 1 { 4.0 } else { 1.0 };
        let r = Rect::from_min_size(egui::pos2(area.right() - n * 40.0 - 14.0, area.top() + 8.0), vec2(n * 40.0 + 4.0, 42.0));
        ui.painter().rect_filled(r, CANTO + 2, Color32::from_black_alpha(205));
        let antes = (self.cfg.modo, self.cfg.latencia);
        ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink(4.0)).id_salt("arranjo"), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if quantas > 1 {
                    for (m, i, nome) in [
                        (Modo::Grade, Icone::Grade, "Grade: todas do mesmo tamanho"),
                        (Modo::Destaque, Icone::Destaque, "Destaque: uma grande, clique em outra para trocar"),
                        (Modo::Livre, Icone::Livre, "Livre: arraste os vídeos e as divisórias"),
                    ] {
                        if so_icone(ui, i, nome, self.cfg.modo == m).clicked() {
                            self.cfg.modo = m;
                        }
                    }
                }
                if so_icone(ui, Icone::Relogio, "Mostrar a latência", self.cfg.latencia).clicked() {
                    self.cfg.latencia = !self.cfg.latencia;
                }
            });
        });
        if antes != (self.cfg.modo, self.cfg.latencia) {
            self.salvar();
        }
    }

    fn controles(&mut self, ui: &mut Ui, r: Rect, t: &Transmissao) {
        let (estreita, minha) = (r.width() < 520.0, t.id == MINHA);
        let altura = if estreita { 84.0 } else { 50.0 };
        let faixa = r.with_min_y(r.bottom() - altura);
        ui.painter().rect_filled(faixa, 0, Color32::from_black_alpha(205));
        ui.scope_builder(egui::UiBuilder::new().max_rect(faixa.shrink2(vec2(12.0, 8.0))).id_salt(("controles", &t.id)), |ui| {
            let clipe = self.painel.lock().unwrap().clipe.clone();
            let titulo = |ui: &mut Ui| {
                ui.horizontal(|ui| {
                    // Em tela cheia a barra de baixo não está à vista.
                    if noticia_do_clipe(ui, clipe.as_ref()) {
                        return;
                    }
                    ui.label(forte(&t.quem, 15.5));
                    ui.add(egui::Label::new(egui::RichText::new(&t.app).color(CINZA)).truncate());
                });
            };
            if estreita {
                titulo(ui);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if so_icone(ui, Icone::Fechar, "Parar de ver", false).clicked() {
                    let _ = self.tx.send(if minha { Evento::VerMinha(false) } else { Evento::Assistir(t.id.clone(), false) });
                }
                if so_icone(ui, Icone::Cheia, "Tela cheia (F11 ou dois cliques)", self.tela_cheia).clicked() {
                    self.cheia(ui, !self.tela_cheia);
                }
                if !self.tela_cheia && so_icone(ui, Icone::SoVideo, "Só vídeo", self.painel_oculto).clicked() {
                    self.painel_oculto = !self.painel_oculto;
                }
                let ampliada = self.ampliada.is_some();
                if so_icone(ui, Icone::Ampliar, "Ampliar esta", ampliada).clicked() {
                    self.ampliada = (!ampliada).then(|| t.id.clone());
                }
                if self.cfg.clipes && so_icone(ui, Icone::Clipe, "Salvar os últimos 30 segundos desta", false).clicked() {
                    let _ = self.tx.send(if minha { Evento::Clipe(None) } else { Evento::ClipeDe(t.id.clone()) });
                }
                if !minha {
                    self.volume(ui, t, estreita);
                }
                if !estreita {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), titulo);
                }
            });
        });
    }

    fn volume(&mut self, ui: &mut Ui, t: &Transmissao, estreita: bool) {
                ui.add_space(6.0);
                let mut v = (t.volume * 100.0) as f32;
                let texto = if t.mudo { "mudo".into() } else { format!("{v:.0}%") };
                ui.add_sized([42.0, 18.0], egui::Label::new(egui::RichText::new(texto).small().color(if v > 100.0 && !t.mudo { LILAS } else { BRANCO })));
                ui.spacing_mut().slider_width = if estreita { 70.0 } else { 110.0 };
                let s = ui.add(egui::Slider::new(&mut v, 0.0..=300.0).step_by(5.0).trailing_fill(true).show_value(false));
                s.widget_info(|| egui::WidgetInfo::slider(true, v as f64, format!("Volume de {}", t.quem)));
                if s.double_clicked() {
                    v = 100.0;
                }
                if s.changed() || s.double_clicked() {
                    let _ = self.tx.send(Evento::Volume(t.id.clone(), v as f64 / 100.0));
                }
                let (icone, nome) = if t.mudo { (Icone::Mudo, "Ouvir") } else { (Icone::Som, "Silenciar") };
                if so_icone(ui, icone, nome, t.mudo).clicked() {
                    let _ = self.tx.send(Evento::Mudo(t.id.clone(), !t.mudo));
                }
    }
}

/// Quanto a imagem demora de lá até aqui, no canto do vídeo.
fn latencia(ui: &mut Ui, r: Rect, t: &Transmissao) {
    let l = t.medidor.as_ref().and_then(|m| m.ler());
    let texto = l.map_or("– ms".into(), |l| format!("{:.0} ms", l.total()));
    let g = ui.painter().layout_no_wrap(texto, fonte_forte(13.5), BRANCO);
    let onde = Rect::from_min_size(r.min + vec2(8.0, 8.0), g.size() + vec2(14.0, 6.0));
    ui.painter().rect_filled(onde, 4, Color32::from_black_alpha(190));
    ui.painter().galley(onde.min + vec2(7.0, 3.0), g, BRANCO);
    ui.interact(onde, egui::Id::unique(("latencia", &t.id)), Sense::hover()).on_hover_text(match l {
        Some(l) => format!("Latência estimada, da captura até aqui\nCaptura e codificação: {:.0} ms\nRede: {:.0} ms\nDecodificação: {:.0} ms\nO monitor soma mais alguns.", l.captura, l.rede, l.decodificacao),
        None => format!("Medindo. Se não aparecer, {} usa uma versão anterior à 1.0.", t.quem),
    });
}

/// Lugar da navegação. Em janela estreita sobra só o ícone.
fn item(ui: &mut Ui, larga: bool, icone: Icone, nome: &str, atual: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, atual, nome));
    if atual || resp.hovered() {
        ui.painter().rect_filled(r, CANTO, if atual { GRAFITE } else { CARVAO });
    }
    let cor = if atual { BRANCO } else { CINZA };
    let x = if larga { r.left() + 22.0 } else { r.center().x };
    icones::no_centro(ui.painter(), egui::pos2(x, r.center().y), 21.0, icone, if atual { LILAS } else { cor });
    foco(ui, &resp);
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if larga {
        ui.painter().text(egui::pos2(r.left() + 42.0, r.center().y), Align2::LEFT_CENTER, nome, egui::FontId::proportional(15.5), cor);
        resp
    } else {
        resp.on_hover_text(nome)
    }
}
