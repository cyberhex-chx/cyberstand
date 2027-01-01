//! A janela do app: navegação à esquerda, conteúdo no meio, controles embaixo.

mod ajustes;
mod gente;
pub mod arranjo;
mod icones;
mod mesa;
mod pecas;
mod jogo;
mod rabiscos;
mod rosto;
mod salas;
mod seletor;
mod soltas;
pub mod zoom;
#[cfg(test)]
mod testes;

use crate::{
    aba::{self, Situacao},
    atualizar::{self, Atualizador, Estado},
    config::Config,
    discord,
    mesa::Mesa,
    palco::{self, Pintor},
    pessoas::{guardar_volume, relacao, Relacao},
    plataforma::{Janela, Qualidade},
    retrato::{Cor, Retrato},
    sala::{Evento, Painel, Pessoa, Sala, Transmissao, MINHA},
};
use anyhow::{anyhow, Result};
use eframe::egui::{self, vec2, Align2, Color32, Frame, Margin, Rect, Sense, Ui};
use arranjo::Modo;
use icones::Icone;
use pecas::*;
use rosto::{cor_do_nome, Perfil, Quem, Rostos};
use mesa::{noticia_do_clipe, Consulta};
use seletor::{Aba, Vitrine};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

const BARRA: f32 = 68.0;
pub const LATERAL_MIN: f32 = 252.0;
const LATERAL_MAX: f32 = 340.0;
/// O que sobra ao lado da lateral na menor janela em que ela aparece inteira.
const CONTEUDO_MIN: f32 = 608.0;
const PEDIR_LEVE: &str = "Pedir a imagem mais leve";
const LARGAR_LEVE: &str = "Voltar à imagem normal";
/// O título da janela principal.
pub const NOME: &str = "cyberspace.";
const SOLTAR: &str = "Abrir em janela separada";
const RECOLHER: &str = "Trazer para a janela principal";
const MOSTRAR_JANELA: &str = "Mostrar a janela";
const CLIPE: &str = "Clipar últimos 30 segundos";
const PERFIL: &str = "Mudar o nome, a foto e a cor";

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
    /// As que a pessoa pôs em janela própria.
    soltas: HashMap<String, soltas::Solta>,
    quais_soltas: soltas::Quais,
    /// As que estão para fechar; veja `fechar_as_que_saem`.
    saindo: HashMap<String, bool>,
    /// Se dá para pôr uma delas na frente.
    traz_janela: bool,
    /// Desenhando uma dessas janelas, e não a principal.
    na_solta: bool,
    /// A grande no arranjo de destaque.
    grande: Option<String>,
    /// As que a pessoa aproximou, só na tela dela.
    zooms: HashMap<String, zoom::Zoom>,
    painel_oculto: bool,
    rostos: Rostos,
    caneta: rabiscos::Caneta,
    jogo: Arc<Mutex<Option<crate::jogos::Aberto>>>,
    sugestao: jogo::Sugestao,
    conversa: Option<gente::Conversa>,
    chegadas: gente::Chegadas,
    meu_avatar: Option<Arc<Retrato>>,
    /// A cor que a sala já conhece.
    cor_avisada: Option<Cor>,
    /// As fotos das salas da lista, pelo código: o texto guardado e o que ele diz.
    caras: HashMap<String, (Arc<str>, Option<Arc<Retrato>>)>,
    /// Sala nossa com cor nova, a contar quando a pessoa soltar o ponteiro.
    cara_mudou: Option<String>,
    /// O tema já guardado.
    tema_salvo: Option<Cor>,
    outra_cor_do_tema: Option<(f32, f32)>,
    /// Com a janela do perfil aberta.
    perfil: Option<Perfil>,
    /// Versão cujo aviso a pessoa fechou.
    versao_dispensada: Option<String>,
    /// Clicou em reiniciar enquanto transmitia; o segundo clique confirma.
    vai_reiniciar: Option<Instant>,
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
    let quais_soltas = soltas::Quais::default();
    let sala = {
        // A janela só existe depois; até lá não há o que redesenhar.
        let (t, q) = (tela.clone(), quais_soltas.clone());
        let (t2, q2) = (tela.clone(), quais_soltas.clone());
        let avisar = move || {
            if let Some(c) = t.get() {
                soltas::redesenhar_tudo(c, &q);
            }
        };
        let ha_quadro = move |id: &str| {
            if let Some(c) = t2.get() {
                soltas::redesenhar(c, &q2, id);
            }
        };
        Sala::abrir(cfg.clone(), None, Arc::new(avisar), Arc::new(ha_quadro))?
    };
    let vitrine: Arc<Mutex<Vitrine>> = Default::default();
    seletor::vigiar(vitrine.clone(), tela.clone());
    let consulta: Arc<Mutex<Consulta>> = Default::default();
    mesa::vigiar(consulta.clone(), tela.clone());
    let jogo: Arc<Mutex<Option<crate::jogos::Aberto>>> = Default::default();
    crate::jogos::LIGADO.store(cfg.sugerir_jogo, Ordering::Relaxed);
    let t = tela.clone();
    crate::jogos::vigiar(jogo.clone(), sala.painel.clone(), move || {
        if let Some(c) = t.get() {
            c.request_repaint_of(egui::ViewportId::ROOT);
        }
    });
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
                    c.request_repaint_of(egui::ViewportId::ROOT);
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
        jogo,
        consulta,
        mesa: sala.mesa.clone(),
        quais_soltas,
        traz_janela: soltas::da_para_trazer(),
        _sala: Some(sala),
        ..App::novo(cfg, porta, tx, painel)
    };
    let icone = eframe::icon_data::from_png_bytes(include_bytes!("../../linux/cyberstand.png")).unwrap_or_default();
    let opcoes = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1120.0, 720.0]).with_min_inner_size([420.0, 480.0]).with_app_id("cyberstand").with_icon(icone),
        ..Default::default()
    };
    eframe::run_native(
        NOME,
        opcoes,
        Box::new(move |cc| {
            vestir(&cc.egui_ctx);
            if let Some(gl) = &cc.gl {
                use eframe::glow::{self, HasContext};
                let (placa, versao) = unsafe { (gl.get_parameter_string(glow::RENDERER), gl.get_parameter_string(glow::VERSION)) };
                crate::anotar!("placa: {placa}; OpenGL {versao}");
            }
            let _ = tela.set(cc.egui_ctx.clone());
            Ok(Box::new(Casa(Arc::new(Mutex::new(app)))))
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
    v.extend(p.transmissoes.iter().filter(|t| !p.pessoas.iter().any(|x| x.id == t.id)).map(|t| Pessoa { id: t.id.clone(), nome: t.quem.clone(), rosto: t.rosto.clone(), ..Default::default() }));
    v.sort_by_key(|x| !ao_vivo(&x.id));
    v
}

/// A pessoa ao vivo é um botão que abre a transmissão dela.
fn ao_vivo_na_lateral(ui: &mut Ui, larga: bool, x: &Pessoa, a: &Transmissao, detalhe: &str, rostos: &Rostos, plateia: &[Quem]) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(if larga { ui.available_width() } else { 44.0 }, if larga { 52.0 } else { 44.0 }), Sense::click());
    let nome = format!("{} {}, ao vivo: {}", if a.vendo { "Mostrar" } else { "Assistir" }, x.nome, a.app);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, a.vendo, &nome));
    let fundo = match (resp.hovered(), a.vendo) {
        (true, _) => CHUMBO,
        (_, true) => GRAFITE,
        _ => LATERAL,
    };
    ui.painter().rect_filled(r, CANTO, fundo);
    let centro = egui::pos2(r.left() + 22.0, r.center().y);
    rostos.pintar(ui, centro, 18.0, &x.nome, &x.rosto);
    let ponto = centro + vec2(13.0, -13.0);
    ui.painter().circle_filled(ponto, 6.5, fundo);
    ui.painter().circle_filled(ponto, 4.5, AO_VIVO);
    if larga {
        let (x0, mut largura) = (centro.x + 27.0, r.right() - centro.x - 33.0);
        if !plateia.is_empty() {
            let onde = Rect::from_min_max(r.min + vec2(0.0, 3.0), r.max - vec2(6.0, 25.0));
            let mut lado = ui.new_child(egui::UiBuilder::new().max_rect(onde).id_salt(("plateia", &x.id)).layout(egui::Layout::right_to_left(egui::Align::Center)));
            if let Some(q) = rostos.plateia(&mut lado, plateia, 9.0, 3, fundo) {
                largura = q.rect.left() - x0 - 6.0;
            }
        }
        cortado(ui, egui::pos2(x0, r.top() + 5.0), largura, &x.nome, egui::FontId::proportional(15.5), cor_do_nome(&x.rosto));
        let selo = ui.painter().layout_no_wrap("AO VIVO".into(), fonte_forte(11.5), BRANCO);
        let fita = Rect::from_min_size(egui::pos2(x0, r.top() + 28.0), selo.size() + vec2(8.0, 2.0));
        ui.painter().rect_filled(fita, 3, SELO);
        ui.painter().galley(fita.min + vec2(4.0, 1.0), selo, BRANCO);
        cortado(ui, egui::pos2(fita.right() + 6.0, r.top() + 27.0), r.right() - fita.right() - 12.0, &a.app, egui::FontId::proportional(13.5), CINZA);
    }
    foco(ui, &resp);
    resp.on_hover_text(format!("{nome} ({detalhe})")).on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn escolha_do_discord(cfg: &Config, porta: u16) -> discord::Escolha {
    discord::Escolha { mostrar: cfg.discord, link: cfg.discord_entrar.then(|| crate::convite::que_prefere_o_app(&cfg.link_de(porta, "{sala}"))) }
}

/// As janelas das transmissões também mexem no app.
struct Casa(Arc<Mutex<App>>);

impl eframe::App for Casa {
    /// Roda também com a janela minimizada, quando `ui` não roda.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let mut a = self.0.lock().unwrap();
        if !a.saindo.is_empty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint();
        }
        if !a.soltas.is_empty() {
            let p = a.painel.lock().unwrap().clone();
            a.cuidar_das_soltas(ctx, &p);
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    fn ui(&mut self, ui: &mut Ui, quadro: &mut eframe::Frame) {
        let mut a = self.0.lock().unwrap();
        a.desenhar(ui);
        if let Some(gl) = quadro.gl() {
            let p = a.painel.lock().unwrap();
            let vivas: Vec<&str> = p.transmissoes.iter().chain(&p.minha).filter(|t| t.imagem.is_some()).map(|t| t.id.as_str()).collect();
            palco::limpar(gl, &a.pintor, &vivas);
        }
        let mut abertas = a.soltas_abertas();
        abertas.extend(a.fechar_as_que_saem(ui.ctx()));
        drop(a);
        for (id, titulo) in abertas {
            soltas::manter(ui.ctx(), Arc::downgrade(&self.0), id, titulo);
        }
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }
}

impl App {
    fn novo(cfg: Config, porta: u16, tx: Sender<Evento>, painel: Arc<Mutex<Painel>>) -> Self {
        Self {
            nome_avisado: cfg.nome.clone(),
            cor_avisada: cfg.cor,
            tema_salvo: cfg.tema,
            meu_avatar: Some(&cfg.avatar).filter(|a| !a.is_empty()).and_then(|a| Retrato::de_base64(a).ok()).map(Arc::new),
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
            soltas: HashMap::new(),
            quais_soltas: Default::default(),
            saindo: HashMap::new(),
            traz_janela: true,
            na_solta: false,
            grande: None,
            painel_oculto: false,
            rostos: Default::default(),
            caneta: Default::default(),
            jogo: Default::default(),
            sugestao: Default::default(),
            conversa: None,
            chegadas: Default::default(),
            perfil: None,
            caras: Default::default(),
            cara_mudou: None,
            outra_cor_do_tema: None,
            versao_dispensada: None,
            vai_reiniciar: None,
            zooms: HashMap::new(),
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
        self.seguir_o_codigo(&p);
        self.cuidar_das_caras();
        self.rostos.preparar(ui.ctx(), p.avatares.values().chain(&self.meu_avatar).chain(self.caras.values().filter_map(|(_, a)| a.as_ref())));
        self.vestir_a_cor(ui, &p);
        self.indo.take_if(|d| p.sala.is_some() || d.elapsed() > Duration::from_secs(5));
        if self.pagina == Pagina::Sala && p.sala.is_none() && self.indo.is_none() {
            self.pagina = Pagina::Salas;
        }
        self.cuidar_das_soltas(ui.ctx(), &p);
        let todas: Vec<&Transmissao> = p.transmissoes.iter().filter(|t| t.vendo).chain(&p.minha).collect();
        self.zooms.retain(|id, _| todas.iter().any(|t| t.id == *id));
        // Daqui em diante, só o que aparece nesta janela.
        let vendo: Vec<&Transmissao> = todas.iter().copied().filter(|t| !self.solta(t)).collect();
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
        self.cuidar_da_caneta(ui, &todas);
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && self.tela_cheia {
            self.cheia(ui, false);
        }
        let area = ui.available_rect_before_wrap();
        ui.painter().rect_filled(area, 0, PRETO);
        if self.pagina == Pagina::Sala && !vendo.is_empty() && (self.painel_oculto || self.tela_cheia) {
            self.palco(ui, area, &vendo, &p);
        } else {
            let larga = area.width() >= 860.0;
            let x = area.left() + if larga { self.largura_da_lateral(area) } else { 60.0 };
            // Embaixo só fica o que diz respeito à transmissão, enquanto há uma.
            let y = area.bottom() - if p.no_ar.is_some() { BARRA } else { 0.0 };
            self.lateral(ui, area.with_max_x(x), larga, &p);
            if let Some(atual) = &p.no_ar {
                self.barra(ui, area.with_min_x(x).with_min_y(y), larga, &p, atual);
            }
            self.conteudo(ui, area.with_min_x(x).with_max_y(y), &p, &vendo);
            if larga {
                // Por último, para ficar por cima do que encosta na divisa.
                self.divisa_da_lateral(ui, area, x);
            }
        }
        if !(self.tela_cheia || self.painel_oculto) {
            self.aviso_de_versao(ui, area, &p);
        }
        self.cartoes_das_pessoas(ui, &p);
        self.seletor(ui, &p);
        self.paineis_da_mesa(ui, &p);
        self.convite_pendente(ui, &p);
        self.conversar(ui, &p);
        self.janela_do_perfil(ui);
        // Só depois da janela em que ele se edita: a sala não precisa de cada letra.
        if !self.editando_nome && self.cfg.nome != self.nome_avisado {
            self.nome_avisado = self.cfg.nome.clone();
            self.salvar();
            let _ = self.tx.send(Evento::Nome(self.cfg.nome.clone()));
        }
    }

    fn cor_da_sala(&self, p: &Painel) -> Option<Cor> {
        p.sala.as_ref().filter(|_| self.cfg.tema_da_sala).and_then(|o| self.cfg.sala(&o.segredo)).and_then(|g| g.cor)
    }

    /// A cor da sala em que estamos ou, sem uma, a que a pessoa escolheu.
    fn vestir_a_cor(&mut self, ui: &Ui, p: &Painel) {
        usar_tema(ui.ctx(), self.cor_da_sala(p).or(self.cfg.tema));
        // Arrastando nas barras, só a última interessa.
        if self.cfg.tema != self.tema_salvo && !ui.input(|i| i.pointer.any_down()) {
            self.tema_salvo = self.cfg.tema;
            self.salvar();
        }
    }

    fn cheia(&mut self, ui: &egui::Ui, sim: bool) {
        if self.tela_cheia != sim {
            self.tela_cheia = sim;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(sim));
        }
    }

    /// Numa janela pequena o conteúdo não encolhe por causa dela.
    fn largura_da_lateral(&self, area: Rect) -> f32 {
        let max = (area.width() - CONTEUDO_MIN).clamp(LATERAL_MIN, LATERAL_MAX);
        // Um ajuste estragado à mão não some com a lateral.
        if self.cfg.lateral.is_finite() { self.cfg.lateral.clamp(LATERAL_MIN, max) } else { LATERAL_MIN }
    }

    /// Arrastar muda a largura; dois cliques voltam ao normal; as setas também servem.
    fn divisa_da_lateral(&mut self, ui: &mut Ui, area: Rect, x: f32) {
        let r = Rect::from_min_max(egui::pos2(x - 4.0, area.top()), egui::pos2(x + 3.0, area.bottom()));
        let resp = ui.interact(r, ui.scope_id().with("divisa da lateral"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        let atual = self.largura_da_lateral(area);
        resp.widget_info(|| egui::WidgetInfo::slider(true, atual as f64, "Largura da lateral"));
        let mut nova = atual;
        if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.dragged()) {
            nova = p.x - area.left();
        }
        if resp.double_clicked() {
            nova = LATERAL_MIN;
        }
        if resp.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
            nova += 8.0 * ui.input(|i| i.num_presses(egui::Key::ArrowRight) as f32 - i.num_presses(egui::Key::ArrowLeft) as f32);
        }
        if nova != atual {
            self.cfg.lateral = nova;
            self.cfg.lateral = self.largura_da_lateral(area);
            ui.ctx().request_repaint();
        }
        if resp.drag_stopped() || (nova != atual && !resp.dragged()) {
            self.salvar();
        }
        if resp.hovered() || resp.dragged() || resp.has_focus() {
            ui.painter().vline(x, area.y_range(), egui::Stroke::new(2.0, tema().claro));
        }
    }

    fn lateral(&mut self, ui: &mut Ui, area: Rect, larga: bool, p: &Painel) {
        ui.painter().rect_filled(area, 0, LATERAL);
        let mago = self.mago.get_or_insert_with(|| {
            let i = eframe::icon_data::from_png_bytes(include_bytes!("../../marca/mago-vazado.png")).unwrap_or_default();
            let img = egui::ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba);
            let opcoes = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
            ui.ctx().load_texture("mago", img, opcoes)
        });
        let mago = (mago.id(), mago.resolution_vec2());
        let area = area.with_max_y(self.meu_painel(ui, area, larga, p));
        ui.scope_builder(egui::UiBuilder::new().max_rect(area.shrink2(vec2(if larga { 12.0 } else { 8.0 }, 14.0))).id_salt("lateral"), |ui| {
            ui.horizontal(|ui| {
                let altura = if larga { 38.0 } else { 30.0 };
                ui.add(egui::Image::new((mago.0, mago.1 * (altura / mago.1.y))).max_width(44.0 + if larga { 40.0 } else { 0.0 }).alt_text("Mago, símbolo da cyberhex."));
                if larga {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(forte("cyberspace.", 19.0));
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
                self.salas_na_lateral(ui, p, if area.height() < 476.0 { 3 } else { 6 });
            } else if p.sala.is_some() && item(ui, larga, Icone::Sala, "Ver a sala", self.pagina == Pagina::Sala).clicked() {
                self.pagina = Pagina::Sala;
            }
            ui.add_space(12.0);
            ui.spacing_mut().item_spacing.y = 8.0;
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
                    let vendo: Vec<&str> = p.transmissoes.iter().filter(|t| x.vendo.contains(&t.id)).map(|t| t.quem.as_str()).collect();
                    let t = if x.assistindo && x.medicao.perda >= 0.01 {
                        format!("vê você, {:.0} ms, perde {:.0}%", x.medicao.rtt_ms, x.medicao.perda * 100.0)
                    } else if x.assistindo {
                        format!("vê você, {:.0} ms", x.medicao.rtt_ms)
                    } else if !vendo.is_empty() {
                        format!("vê {}", vendo.join(" e "))
                    } else if x.recusada {
                        "não pode ver você".into()
                    } else {
                        "na sala".into()
                    };
                    let t = if x.assistindo && x.leve { format!("{t}, qualidade leve") } else { t };
                    let amiga = relacao(&self.cfg.pessoas, &x.chave) == Some(Relacao::Amiga);
                    let t = if amiga { format!("de amigos, {t}") } else { t };
                    if let Some(a) = ao_vivo {
                        let r = ao_vivo_na_lateral(ui, larga, x, a, &t, &self.rostos, &self.plateia_de(p, a));
                        self.menu_da_transmissao(&r, a, p);
                        if r.clicked() {
                            self.abrir_transmissao(ui, a, p);
                        }
                        continue;
                    }
                    let linha = ui.scope_builder(egui::UiBuilder::new().id_salt(("pessoa", &x.id)).sense(Sense::click()), |ui| {
                        // Texto que se pode selecionar ficaria com o botão direito.
                        ui.style_mut().interaction.selectable_labels = false;
                        ui.horizontal(|ui| {
                        ui.add_space(4.0);
                        self.rostos.mostrar(ui, 18.0, &x.nome, &x.rosto);
                        if !larga {
                            return;
                        }
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.add(egui::Label::new(egui::RichText::new(&x.nome).color(cor_do_nome(&x.rosto))).truncate());
                            ui.add(egui::Label::new(fraco(&t)).truncate());
                        });
                        });
                    });
                    self.menu_da_pessoa(&linha.response, x, p);
                    linha.response.on_hover_text(format!("{}: {t}\nBotão direito para as opções", x.nome));
                }
            });
        });
    }

    /// Botão direito numa transmissão, onde quer que ela apareça.
    fn menu_da_transmissao(&mut self, r: &egui::Response, t: &Transmissao, p: &Painel) {
        menu(r, |ui| {
            let minha = t.id == MINHA;
            ui.add(egui::Label::new(fraco(format!("{}: {}", t.quem, t.app))).truncate());
            let ver = |sim| if minha { Evento::VerMinha(sim) } else { Evento::Assistir(t.id.clone(), sim) };
            if !t.vendo {
                if opcao_do_menu(ui, Icone::Sala, "Assistir") {
                    self.abrir_transmissao(ui, t, p);
                }
                if let Some(x) = p.pessoas.iter().find(|x| x.id == t.id) {
                    ui.separator();
                    self.opcoes_da_pessoa(ui, x, p);
                }
                return;
            }
            if !minha {
                if opcao_do_menu(ui, if t.mudo { Icone::Som } else { Icone::Mudo }, if t.mudo { "Ouvir" } else { "Silenciar" }) {
                    let _ = self.tx.send(Evento::Mudo(t.id.clone(), !t.mudo));
                }
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    self.regua_do_volume(ui, t, 160.0);
                });
                if t.tem_leve && opcao_do_menu(ui, Icone::Leve, if t.leve { LARGAR_LEVE } else { PEDIR_LEVE }) {
                    let _ = self.tx.send(Evento::PedirLeve(t.id.clone(), !t.leve));
                }
                if opcao_do_menu(ui, Icone::Nivel, if self.cfg.nivelar { "Parar de nivelar o volume" } else { "Nivelar o volume" }) {
                    self.cfg.nivelar = !self.cfg.nivelar;
                    crate::nivelador::LIGADO.store(self.cfg.nivelar, Ordering::Relaxed);
                    self.salvar();
                }
                ui.separator();
            }
            let solta = self.solta(t);
            if solta && !self.na_solta && self.traz_janela && opcao_do_menu(ui, Icone::Janela, MOSTRAR_JANELA) {
                self.mostrar_solta(ui.ctx(), t);
            }
            if solta && opcao_do_menu(ui, Icone::Recolher, RECOLHER) {
                self.recolher(ui.ctx(), &t.id);
            }
            if !solta && !minha && opcao_do_menu(ui, Icone::Soltar, SOLTAR) {
                self.soltar(t);
            }
            // O que mexe na imagem se faz na janela em que ela está.
            let aqui = solta == self.na_solta;
            let varias = !solta && p.transmissoes.iter().filter(|t| t.vendo && !self.solta(t)).chain(&p.minha).count() > 1;
            let ampliada = self.ampliada.as_ref() == Some(&t.id);
            if varias && opcao_do_menu(ui, Icone::Ampliar, if ampliada { "Mostrar todas" } else { "Ampliar esta" }) {
                self.ampliada = (!ampliada).then(|| t.id.clone());
                self.pagina = Pagina::Sala;
            }
            if aqui && opcao_do_menu(ui, Icone::Cheia, if self.tela_cheia { "Sair da tela cheia" } else { "Tela cheia" }) {
                self.ir_ao_palco();
                if !self.tela_cheia && varias {
                    self.ampliada = Some(t.id.clone());
                }
                self.cheia(ui, !self.tela_cheia);
            }
            if aqui && t.ligada && opcao_do_menu(ui, Icone::Aproximar, "Aproximar (roda do mouse)") {
                self.ir_ao_palco();
                if !solta {
                    self.grande = Some(t.id.clone());
                }
                let z = self.zooms.entry(t.id.clone()).or_default();
                z.vezes = (z.vezes * zoom::PASSO).min(zoom::MAXIMO);
            }
            if self.com_zoom(t) && opcao_do_menu(ui, Icone::Afastar, "Tirar o zoom") {
                self.zooms.remove(&t.id);
            }
            if self.cfg.clipes && opcao_do_menu(ui, Icone::Clipe, CLIPE) {
                let _ = self.tx.send(if minha { Evento::Clipe(None) } else { Evento::ClipeDe(t.id.clone()) });
            }
            if aqui && t.rabiscavel && opcao_do_menu(ui, Icone::Caneta, "Rabiscar nesta tela") {
                self.ir_ao_palco();
                self.pegar_a_caneta(t);
            }
            ui.separator();
            if opcao_do_menu(ui, Icone::Fechar, "Parar de ver") {
                let _ = self.tx.send(ver(false));
            }
            // O que elas abrem aparece na janela principal.
            if let Some(x) = p.pessoas.iter().find(|x| x.id == t.id && !self.na_solta) {
                ui.separator();
                self.opcoes_da_pessoa(ui, x, p);
            }
            if minha {
                let (icone, nome) = if p.pausada { (Icone::Retomar, "Retomar a transmissão") } else { (Icone::Pausar, "Pausar a transmissão") };
                if opcao_do_menu(ui, icone, nome) {
                    let _ = self.tx.send(Evento::Pausar(!p.pausada));
                }
                if opcao_do_menu(ui, Icone::Parar, "Parar de transmitir") {
                    let _ = self.tx.send(Evento::Parar);
                }
            }
        });
    }

    /// A página da sala, se o que se pediu acontece na janela principal.
    fn ir_ao_palco(&mut self) {
        if !self.na_solta {
            self.pagina = Pagina::Sala;
        }
    }

    fn abrir_transmissao(&mut self, ui: &Ui, t: &Transmissao, p: &Painel) {
        if self.solta(t) {
            if self.traz_janela {
                return self.mostrar_solta(ui.ctx(), t);
            }
            self.recolher(ui.ctx(), &t.id);
        }
        self.pagina = Pagina::Sala;
        // Entre várias já abertas, clicar destaca a da pessoa.
        self.ampliada = None;
        self.grande = Some(t.id.clone());
        if self.cfg.modo != Modo::Destaque && t.vendo && p.transmissoes.iter().filter(|t| t.vendo && !self.solta(t)).count() > 1 {
            self.ampliada = Some(t.id.clone());
        }
        if !t.vendo {
            let _ = self.tx.send(Evento::Assistir(t.id.clone(), true));
        }
    }

    /// Canto inferior esquerdo, como no Discord: a sala e as ações dela em cima;
    /// embaixo, a pessoa e os ajustes. Devolve onde começa.
    fn meu_painel(&mut self, ui: &mut Ui, area: Rect, larga: bool, p: &Painel) -> f32 {
        let botoes = if p.sala.is_none() { 1 } else { 4 };
        let altura = match (larga, p.sala.is_some()) {
            (true, true) => 164.0,
            (true, false) => 112.0,
            _ => (botoes + 2) as f32 * 42.0 + 14.0,
        };
        let r = Rect::from_min_max(egui::pos2(area.left(), area.bottom() - altura), area.max).shrink(if larga { 8.0 } else { 4.0 });
        let topo = match self.jogo_a_sugerir(p) {
            Some(a) => {
                let alto = if larga { jogo::ALTURA } else { jogo::ALTURA_ESTREITA };
                let onde = Rect::from_min_max(egui::pos2(r.left(), r.top() - alto), egui::pos2(r.right(), r.top() - 6.0));
                self.sugerir_jogo(ui, onde, larga, &a);
                onde.top()
            }
            None => r.top(),
        };
        ui.painter().rect_filled(r, CANTO + 2, CARVAO);
        ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink2(vec2(if larga { 8.0 } else { 4.0 }, 4.0))).id_salt("meu painel"), |ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, if larga { 6.0 } else { 2.0 });
            if !larga {
                return ui.vertical_centered(|ui| {
                    self.acoes_estreitas(ui, p);
                    self.meu_circulo(ui);
                    self.engrenagem(ui);
                });
            }
            if let Some(sala) = &p.sala {
                self.conexao(ui, sala, p);
            }
            self.acoes(ui, p);
            ui.painter().hline(r.x_range(), ui.cursor().top() + 1.0, egui::Stroke::new(1.0, GRAFITE));
            ui.add_space(4.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.engrenagem(ui);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    self.meu_circulo(ui);
                    self.meu_nome(ui, p);
                });
            })
        });
        topo
    }

    /// Se estamos ligados à sala, em qual, e como convidar ou desconectar.
    fn conexao(&mut self, ui: &mut Ui, sala: &crate::sala::Onde, p: &Painel) {
        let titulo = self.cfg.sala(&sala.segredo).map(|g| g.titulo()).unwrap_or_else(|| if sala.nome.is_empty() { "Sala".into() } else { sala.nome.clone() });
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            self.porta_de_saida(ui, p);
            self.convidar(ui, p);
            let r = ui.available_rect_before_wrap();
            let (t, cor) = match (p.sinal_ok, &p.no_ar) {
                (false, _) => ("Entrando…", CINZA),
                (_, Some(_)) if p.pausada => ("Pausada", CINZA),
                (_, Some(_)) => ("No ar", AO_VIVO_TEXTO),
                _ => ("Conectado", LIGADO),
            };
            ui.painter().circle_filled(egui::pos2(r.left() + 8.0, r.top() + 12.0), 4.0, cor);
            cortado_no_meio(ui, r.min + vec2(18.0, 12.0), r.width() - 20.0, t, fonte_forte(14.5), cor);
            cortado(ui, r.min + vec2(4.0, 20.0), r.width() - 6.0, &titulo, egui::FontId::proportional(13.5), CINZA);
        });
    }

    fn acoes(&mut self, ui: &mut Ui, p: &Painel) {
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 38.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if p.no_ar.is_some() {
                if quadrado(ui, Icone::Trocar, "Trocar", false).clicked() {
                    self.abrir_seletor(p);
                }
                if self.cfg.clipes && quadrado(ui, Icone::Clipe, CLIPE, false).clicked() {
                    let _ = self.tx.send(Evento::Clipe(None));
                }
                if largo(ui, Icone::Parar, "Parar", false).on_hover_text("Parar de transmitir").clicked() {
                    let _ = self.tx.send(Evento::Parar);
                }
                return;
            }
            if p.sala.is_some() && quadrado(ui, Icone::Fontes, "O que vai no som", false).clicked() {
                self.abrir_painel(mesa::Aberto::Som, p);
            }
            let r = ui.add_enabled_ui(p.sala.is_some(), |ui| largo(ui, Icone::Tela, "Transmitir", true)).inner;
            if r.on_disabled_hover_text("Entre em uma sala para transmitir").clicked() {
                self.abrir_seletor(p);
            }
        });
    }

    fn acoes_estreitas(&mut self, ui: &mut Ui, p: &Painel) {
        if p.no_ar.is_some() {
            if quadrado(ui, Icone::Parar, "Parar", false).clicked() {
                let _ = self.tx.send(Evento::Parar);
            }
            if quadrado(ui, Icone::Trocar, "Trocar", false).clicked() {
                self.abrir_seletor(p);
            }
        } else {
            if ui.add_enabled_ui(p.sala.is_some(), |ui| quadrado(ui, Icone::Tela, "Transmitir", p.sala.is_some())).inner.clicked() {
                self.abrir_seletor(p);
            }
            if p.sala.is_some() && quadrado(ui, Icone::Fontes, "O que vai no som", false).clicked() {
                self.abrir_painel(mesa::Aberto::Som, p);
            }
        }
        if p.sala.is_some() {
            self.convidar(ui, p);
            self.porta_de_saida(ui, p);
        }
    }

    fn porta_de_saida(&mut self, ui: &mut Ui, p: &Painel) {
        let nome = if p.no_ar.is_some() { "Desconectar e parar de transmitir" } else { "Desconectar" };
        if so_icone(ui, Icone::Sair, nome, false).clicked() {
            self.sair_da_sala();
        }
    }

    fn engrenagem(&mut self, ui: &mut Ui) {
        if so_icone(ui, Icone::Engrenagem, "Ajustes", self.pagina == Pagina::Ajustes).clicked() {
            self.pagina = Pagina::Ajustes;
        }
    }

    /// Como os amigos nos veem. Abre o perfil, onde se mudam nome, foto e cor.
    fn meu_circulo(&mut self, ui: &mut Ui) {
        let (r, resp) = ui.allocate_exact_size(vec2(38.0, 40.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, PERFIL));
        self.rostos.pintar(ui, r.center(), 17.0, &self.cfg.nome, &self.meu_rosto());
        if resp.hovered() || resp.has_focus() {
            ui.painter().circle_filled(r.center(), 17.0, Color32::from_black_alpha(140));
            icones::no_centro(ui.painter(), r.center(), 18.0, Icone::Ajustes, BRANCO);
        }
        foco(ui, &resp);
        if resp.on_hover_text(PERFIL).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.perfil = Some(Default::default());
        }
    }

    /// Ao lado do círculo: o nome e o que estamos fazendo. Também abre o perfil.
    fn meu_nome(&mut self, ui: &mut Ui, p: &Painel) {
        let r = ui.available_rect_before_wrap();
        let resp = ui.interact(r.with_max_y(r.top() + 22.0), ui.scope_id().with("meu nome"), Sense::click());
        let resp = resp.on_hover_text(PERFIL).on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.clicked() {
            self.perfil = Some(Default::default());
        }
        foco(ui, &resp);
        let vazio = self.cfg.nome.trim().is_empty();
        let (nome, cor) = if vazio { ("Escolha seu nome", tema().claro) } else { (self.cfg.nome.as_str(), cor_do_nome(&self.meu_rosto())) };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Seu perfil: {nome}")));
        cortado(ui, r.min + vec2(2.0, 1.0), r.width() - 4.0, nome, fonte_forte(15.0), cor);
        let mut baixo = ui.new_child(egui::UiBuilder::new().max_rect(r.with_min_y(r.top() + 20.0).translate(vec2(2.0, 0.0))).id_salt("estado"));
        // No ar, quem dá a notícia é a barra.
        if p.no_ar.is_none() && noticia_do_clipe(&mut baixo, p.clipe.as_ref()) {
            return;
        }
        let vendo: Vec<&str> = p.transmissoes.iter().filter(|t| t.vendo).map(|t| t.quem.as_str()).collect();
        let t = match &p.no_ar {
            Some(j) => format!("Transmitindo {}", j.nome()),
            None if !vendo.is_empty() => format!("Assistindo {}", vendo.join(" e ")),
            None if vazio => "Clique para mudar".into(),
            None if p.sala.is_some() => "Na sala".into(),
            None => "Fora de qualquer sala".into(),
        };
        baixo.add(egui::Label::new(fraco(t)).truncate().selectable(false));
    }

    fn campo_do_nome(&mut self, ui: &mut Ui, largura: f32) {
        let r = ui.add(egui::TextEdit::singleline(&mut self.cfg.nome).char_limit(24).hint_text("Como quer aparecer?").desired_width(largura));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Seu nome"));
        self.editando_nome |= r.has_focus();
    }

    /// O que estamos transmitindo e como.
    fn barra(&mut self, ui: &mut Ui, area: Rect, larga: bool, p: &Painel, atual: &Janela) {
        ui.painter().rect_filled(area, 0, LATERAL);
        let estreita = area.width() < 620.0;
        ui.scope_builder(egui::UiBuilder::new().max_rect(area.shrink2(vec2(16.0, 12.0))).id_salt("barra").layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
            if aba::situacao() == Situacao::SemJanela {
                let nome = "Escolher a aba do som";
                if (if estreita { so_icone(ui, Icone::Som, nome, false) } else { secundario(ui, Some(Icone::Som), nome) }).clicked() {
                    aba::reabrir(atual);
                }
            }
            self.botoes_da_mesa(ui, p);
            // Com a lateral larga ele fica ao lado de "Parar"; na janela estreita, na
            // bandeja e no atalho.
            if !larga && !estreita && self.cfg.clipes && so_icone(ui, Icone::Clipe, CLIPE, false).clicked() {
                let _ = self.tx.send(Evento::Clipe(None));
            }
            if !estreita {
                self.botoes_dos_rabiscos(ui, p, atual);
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
                let eu = Transmissao { id: MINHA.into(), ..Default::default() };
                // Na estreita espremeria o texto; a página da sala já mostra.
                if !estreita {
                    self.rostos.plateia(ui, &self.plateia_de(p, &eu), 13.0, 4, LATERAL);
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
        });
    }

    /// Deixar os outros rabiscarem, e limpar o que fizeram.
    fn botoes_dos_rabiscos(&mut self, ui: &mut Ui, p: &Painel, atual: &Janela) {
        if atual.e_camera() {
            return;
        }
        let deixa = self.cfg.rabiscos;
        if so_icone(ui, Icone::Caneta, if deixa { "Não deixar mais rabiscarem na minha tela" } else { "Deixar quem assiste rabiscar na minha tela" }, deixa).clicked() {
            self.cfg.rabiscos = !deixa;
            self.mudar_rabiscos();
        }
        if deixa && !p.riscos.lock().unwrap().riscos.is_empty() && so_icone(ui, Icone::Borracha, "Limpar os rabiscos", false).clicked() {
            let _ = self.tx.send(Evento::LimparRabiscos);
        }
    }

    fn mudar_rabiscos(&mut self) {
        self.salvar();
        let _ = self.tx.send(Evento::Rabiscos(self.cfg.rabiscos.then_some(self.cfg.rabiscos_somem)));
    }

    fn convidar(&mut self, ui: &mut Ui, p: &Painel) {
        let Some(sala) = &p.sala else { return };
        let copiado = self.copiado.is_some_and(|t| t.elapsed() < Duration::from_secs(2));
        let (icone, nome) = match (copiado, sala.com_senha) {
            (true, true) => (Icone::Certo, "Link copiado, sem a senha"),
            (true, false) => (Icone::Certo, "Link copiado"),
            _ => (Icone::Link, "Convidar"),
        };
        let dica = if sala.com_senha { "Copia o link da sala. A senha não vai nele: mande à parte." } else { "Copia o link da sala para mandar aos amigos" };
        if so_icone(ui, icone, nome, false).on_hover_text(dica).clicked() {
            self.copiar_link(ui, &sala.segredo);
        }
    }

    fn copiar_link(&mut self, ui: &Ui, segredo: &str) {
        ui.ctx().copy_text(self.cfg.link_de(self.porta, segredo));
        self.copiado = Some(Instant::now());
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
                    self.outras(ui, tira, &resto, p);
                }
                return self.palco(ui, palco, vendo, p);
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
        p.aviso.is_some() || p.esperando.is_some() || p.sala.as_ref().is_some_and(|o| o.senha_errada) || self.cfg.pagina.trim() == "local"
    }

    /// Avisos, no alto de qualquer página.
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
            faixa(ui, tema().vivo, |ui| {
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
        if self.tem_faixas(p) && self.pagina != Pagina::Sala {
            ui.add_space(10.0);
        }
    }

    /// Versão nova: por cima do que estiver no alto, sem empurrar nada. O aviso
    /// inteiro é o botão, e quem o fecha só volta a vê-lo na próxima.
    fn aviso_de_versao(&mut self, ui: &mut Ui, area: Rect, p: &Painel) {
        let e = self.atualizacao.lock().unwrap().clone();
        let (v, manual) = match e {
            Estado::Pronta(v) => (v, false),
            Estado::Manual(v) => (v, true),
            _ => return,
        };
        if self.versao_dispensada.as_ref() == Some(&v) {
            return;
        }
        let confirmar = self.vai_reiniciar.is_some_and(|t| t.elapsed() < Duration::from_secs(8)) && p.no_ar.is_some();
        let (t, detalhe) = match (manual, confirmar) {
            (true, _) => ("Atualização disponível, clique para baixar", format!("Versão {v}. Use-a no lugar desta, que não se atualiza sozinha.")),
            (_, true) => ("Clique de novo para reiniciar", "A sua transmissão vai parar.".into()),
            _ => ("Atualização disponível, clique para reiniciar", format!("Versão {v}, já baixada.")),
        };
        let largura = (area.width() - 16.0).min(460.0);
        let onde = egui::pos2((area.center().x - largura / 2.0).round(), ui.ctx().content_rect().top());
        egui::Area::new(egui::Id::unique("versao")).order(egui::Order::Middle).fixed_pos(onde).show(ui.ctx(), |ui| {
            let (r, resp) = ui.allocate_exact_size(vec2(largura, 52.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t));
            let canto = egui::CornerRadius { nw: 0, ne: 0, sw: 10, se: 10 };
            ui.painter().add(egui::Shadow { offset: [0, 3], blur: 14, spread: 0, color: Color32::from_black_alpha(150) }.as_shape(r, canto));
            ui.painter().rect_filled(r, canto, if resp.hovered() { tema().vivo } else { tema().cheio });
            cortado(ui, r.min + vec2(16.0, 6.0), r.width() - 64.0, t, fonte_forte(16.0), tema().sobre);
            cortado(ui, r.min + vec2(16.0, 28.0), r.width() - 64.0, &detalhe, egui::FontId::proportional(13.5), tema().sobre);
            foco(ui, &resp);
            let x = Rect::from_center_size(egui::pos2(r.right() - 28.0, r.center().y), vec2(36.0, 34.0));
            let mut lado = ui.new_child(egui::UiBuilder::new().max_rect(x).id_salt("dispensar"));
            if so_icone(&mut lado, Icone::Fechar, "Agora não. Entra quando você fechar o app", false).clicked() {
                self.versao_dispensada = Some(v);
            } else if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                if manual {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(atualizar::pagina_do_release()));
                } else if p.no_ar.is_some() && !confirmar {
                    self.vai_reiniciar = Some(Instant::now());
                } else {
                    self.reabrir.store(true, Ordering::Relaxed);
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        });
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
                        let r = ui.scope_builder(egui::UiBuilder::new().id_salt(&t.id).sense(Sense::click()), |ui| {
                            // Texto que se pode selecionar ficaria com o botão direito.
                            ui.style_mut().interaction.selectable_labels = false;
                            Frame::new().fill(CARVAO).corner_radius(CANTO).inner_margin(Margin::same(16)).show(ui, |ui| {
                                ui.set_width(l - 32.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 12.0;
                                    ui.horizontal(|ui| {
                                        self.rostos.mostrar(ui, 22.0, &t.quem, &t.rosto);
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 2.0;
                                            ui.add(egui::Label::new(forte(&t.quem, 18.0).color(cor_do_nome(&t.rosto))).truncate());
                                            ui.add(egui::Label::new(egui::RichText::new(t.problema.as_deref().unwrap_or(&t.app)).color(CINZA)).truncate());
                                        });
                                    });
                                    ui.horizontal(|ui| {
                                        if self.solta(t) && !self.traz_janela {
                                            if secundario(ui, Some(Icone::Recolher), RECOLHER).clicked() {
                                                self.recolher(ui.ctx(), &t.id);
                                            }
                                        } else if self.solta(t) {
                                            if secundario(ui, Some(Icone::Janela), MOSTRAR_JANELA).clicked() {
                                                self.mostrar_solta(ui.ctx(), t);
                                            }
                                            if so_icone(ui, Icone::Recolher, RECOLHER, false).clicked() {
                                                self.recolher(ui.ctx(), &t.id);
                                            }
                                        } else if principal(ui, Some(Icone::Sala), "Assistir").clicked() {
                                            let _ = self.tx.send(Evento::Assistir(t.id.clone(), true));
                                        }
                                        self.rostos.plateia(ui, &self.plateia_de(p, t), 13.0, 4, CARVAO);
                                    });
                                });
                            });
                        });
                        self.menu_da_transmissao(&r.response, t, p);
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
        if sala.do_lado_de_fora {
            ui.add_space(((area.height() - 200.0) / 2.0 - 30.0).max(0.0));
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
                icones::no_centro(ui.painter(), r.center(), 52.0, Icone::Cadeado, tema().claro);
                ui.add(egui::Label::new(forte("Esperando aprovação", 27.0)).wrap());
                ui.add(egui::Label::new(egui::RichText::new("Só entra nesta sala quem a pessoa que a criou deixar. Fique por aqui: você entra assim que ela aprovar.").color(CINZA)).wrap());
            });
            return;
        }
        let titulo = self.cfg.sala(&sala.segredo).map(|g| g.titulo()).unwrap_or_default();
        let no_ar = p.no_ar.is_some();
        ui.add_space(((area.height() - 250.0) / 2.0 - 30.0).max(0.0));
        ui.vertical_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
            let rosto = self.cfg.sala(&sala.segredo).map(|g| self.rosto_da_sala(g)).filter(|r| !r.avatar.is_empty());
            match rosto {
                Some(x) if !no_ar => self.rostos.pintar(ui, r.center(), 32.0, &titulo, &x),
                _ => icones::no_centro(ui.painter(), r.center(), 56.0, if no_ar { Icone::Certo } else { Icone::Tela }, tema().claro),
            }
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
                let quem = self.plateia_de(p, &Transmissao { id: MINHA.into(), ..Default::default() });
                if !quem.is_empty() {
                    ui.add_space(8.0);
                    self.rostos.plateia(ui, &quem, 18.0, 8, PRETO);
                }
                ui.add_space(8.0);
                if secundario(ui, Some(Icone::Olho), "Ver o que os amigos veem").clicked() {
                    self.ver_minha(true);
                }
            }
            ui.add_space(8.0);
            let copiado = self.copiado.is_some_and(|t| t.elapsed() < Duration::from_secs(2));
            let (icone, nome) = if copiado { (Icone::Certo, "Copiado") } else { (Icone::Link, "Copiar o link da sala") };
            if secundario(ui, Some(icone), nome).clicked() {
                self.copiar_link(ui, &sala.segredo);
            }
            if secundario(ui, Some(Icone::Qr), "Mostrar código QR").on_hover_text("Para entrar pelo celular").clicked() {
                self.mostrar_qr(&sala.segredo);
            }
        });
    }

    /// Transmissões que ainda não abrimos, numa tira sob os vídeos.
    fn outras(&mut self, ui: &mut Ui, area: Rect, resto: &[&Transmissao], p: &Painel) {
        ui.painter().rect_filled(area, 0, PRETO);
        ui.scope_builder(egui::UiBuilder::new().max_rect(area.shrink2(vec2(12.0, 10.0))).id_salt("outras"), |ui| {
            egui::ScrollArea::horizontal().id_salt("tira").show(ui, |ui| {
                ui.allocate_ui_with_layout(vec2(ui.available_width(), 42.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.label(fraco("Também ao vivo:"));
                    for t in resto {
                        let r = self.rostos.mostrar(ui, 15.0, &t.quem, &t.rosto);
                        let quem = self.plateia_de(p, t);
                        let texto = ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            if !quem.is_empty() {
                                self.rostos.plateia(ui, &quem, 8.5, 5, PRETO);
                            }
                            ui.horizontal(|ui| {
                                ui.add(egui::Label::new(forte(&t.quem, 15.0).color(cor_do_nome(&t.rosto))).selectable(false));
                                ui.add(egui::Label::new(fraco(t.problema.as_deref().unwrap_or(&t.app))).selectable(false));
                            }).response.rect
                        });
                        // Sem cobrir os círculos, que dizem os nomes sob o ponteiro.
                        let r = ui.interact(texto.inner.with_min_x(r.rect.left()), ui.scope_id().with(("outra", &t.id)), Sense::click());
                        self.menu_da_transmissao(&r, t, p);
                        if secundario(ui, Some(Icone::Sala), "Assistir").clicked() {
                            let _ = self.tx.send(Evento::Assistir(t.id.clone(), true));
                        }
                        ui.add_space(12.0);
                    }
                });
            });
        });
    }

    fn palco(&mut self, ui: &mut egui::Ui, area: egui::Rect, vendo: &[&Transmissao], p: &Painel) {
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
            let pequena = modo == Modo::Destaque && i > 0;
            let sentido = if modo == Modo::Livre || (!pequena && self.com_zoom(t)) { Sense::click_and_drag() } else { Sense::click() };
            let fundo = ui.interact(r, egui::Id::unique(("fonte", &t.id)), sentido);
            self.menu_da_transmissao(&fundo, t, p);
            let mut imagem = t.imagem.as_ref().map_or(r, |i| palco::lugar(r, i));
            // Numa pequena a roda não faz nada, e ela aparece inteira.
            if t.ligada && !pequena {
                imagem = self.cuidar_do_zoom(ui, &fundo, ponteiro, imagem, t);
            }
            let (a_vista, parte) = zoom::a_vista(r, imagem);
            if let Some(i) = &t.imagem {
                palco::desenhar(ui, a_vista, parte, &t.id, i, &self.pintor);
            }
            rabiscos::mostrar(ui, imagem, a_vista, &t.riscos);
            let esperando = t.esperando.then(|| format!("Esperando {} deixar você assistir", t.quem));
            if let Some(x) = t.problema.as_deref().or(esperando.as_deref()).or((!t.ligada).then_some("Conectando")) {
                let x = match t.tentativa {
                    _ if t.esperando => x.to_string(),
                    0 | 1 => x.to_string(),
                    n => format!("Tentando conectar, {n}ª tentativa\n{}.{}", com_maiuscula(x), if x.contains("bloqueou") { " Insistir costuma resolver." } else { "" }),
                };
                let g = ui.painter().layout_job(egui::text::LayoutJob { halign: egui::Align::Center, ..egui::text::LayoutJob::simple(x, egui::FontId::proportional(15.5), CINZA, (r.width() - 40.0).max(60.0)) });
                let (alto, cancelar) = (g.size().y, vec2(110.0, 34.0));
                // Pequena demais, cancela-se pelo botão direito.
                let cabe = t.vendo && !t.ligada && t.id != MINHA && r.width() > 200.0 && r.height() > alto + 130.0;
                let topo = r.center().y - (alto + if cabe { cancelar.y + 14.0 } else { 0.0 }) / 2.0;
                ui.painter().galley(egui::pos2(r.center().x, topo), g, CINZA);
                if cabe {
                    let onde = Rect::from_min_size(egui::pos2(r.center().x - cancelar.x / 2.0, topo + alto + 14.0), cancelar);
                    let mut meio = ui.new_child(egui::UiBuilder::new().max_rect(onde).id_salt(("cancelar", &t.id)).layout(egui::Layout::top_down(egui::Align::Center)));
                    if secundario(&mut meio, None, "Cancelar").clicked() {
                        let _ = self.tx.send(Evento::Assistir(t.id.clone(), false));
                    }
                }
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
            if pequena {
                let nome = format!("Destacar {}", t.quem);
                fundo.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &nome));
                if fundo.clicked() {
                    self.grande = Some(t.id.clone());
                }
                if ponteiro {
                    ui.painter().rect_stroke(r, 0, egui::Stroke::new(2.0, tema().claro), egui::StrokeKind::Inside);
                }
                // Pequena demais para os controles: eles ficam na grande.
                cortado(ui, r.left_bottom() + vec2(8.0, -24.0), r.width() - 16.0, &t.quem, fonte_forte(13.5), BRANCO);
                continue;
            }
            if self.rabiscando(t) {
                self.rabiscar(ui, imagem, a_vista, t);
                self.estojo(ui, r, t);
                self.placa_do_zoom(ui, r, t);
                continue;
            }
            if fundo.double_clicked() {
                self.cheia(ui, !self.tela_cheia);
            }
            // Aproximada, arrastar passeia por ela em vez de trocá-la de lugar.
            if !self.com_zoom(t) && (fundo.dragged() || fundo.drag_stopped()) {
                ui.painter().rect_filled(r, 0, Color32::from_black_alpha(130));
                let alvo = ui.ctx().pointer_interact_pos().and_then(|p| lugares.iter().position(|l| l.contains(p))).filter(|a| *a != i);
                if let Some(a) = alvo {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    if fundo.drag_stopped() {
                        trocar = Some((t.id.clone(), mostrar[a].id.clone()));
                    } else {
                        ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("alvo"))).rect_stroke(lugares[a], 0, egui::Stroke::new(3.0, tema().claro), egui::StrokeKind::Inside);
                    }
                }
            } else if acordado && (ponteiro || !t.ligada || ui.memory(|m| m.focused().is_some())) {
                self.controles(ui, r, t, p);
                self.placa_do_zoom(ui, r, t);
            }
        }
        let mut mudou = trocar.is_some();
        if let Some((a, b)) = trocar {
            self.cfg.livre.trocar(&a, &b);
        }
        for d in divisorias {
            let r = ui.interact(d.onde.expand(3.0), egui::Id::unique(("divisoria", &d.caminho)), Sense::drag());
            if r.hovered() || r.dragged() {
                ui.painter().rect_filled(d.onde.shrink(1.0), 0, tema().claro);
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

    fn controles(&mut self, ui: &mut Ui, r: Rect, t: &Transmissao, p: &Painel) {
        let (estreita, minha) = (r.width() < 520.0, t.id == MINHA);
        let altura = if estreita { 84.0 } else { 50.0 };
        let faixa = r.with_min_y(r.bottom() - altura);
        ui.painter().rect_filled(faixa, 0, Color32::from_black_alpha(205));
        // Em cima do nome: ao lado dele, pareceria parte do título.
        let quem = self.plateia_de(p, t);
        if !quem.is_empty() {
            let mut acima = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(faixa.left_top() - vec2(0.0, 32.0), vec2(faixa.width(), 32.0))).id_salt(("plateia", &t.id)).layout(egui::Layout::left_to_right(egui::Align::Center)));
            let fundo = acima.painter().add(egui::Shape::Noop);
            acima.add_space(10.0);
            let (olho, _) = acima.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
            icones::no_centro(acima.painter(), olho.center(), 16.0, Icone::Olho, CINZA);
            if let Some(q) = self.rostos.plateia(&mut acima, &quem, 11.0, 8, Color32::from_rgb(0x14, 0x12, 0x18)) {
                let aba = Rect::from_min_max(faixa.left_top() - vec2(0.0, 32.0), egui::pos2(q.rect.right() + 10.0, faixa.top()));
                let canto = egui::CornerRadius { ne: CANTO, ..Default::default() };
                acima.painter().set(fundo, egui::Shape::rect_filled(aba, canto, Color32::from_black_alpha(205)));
            }
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(faixa.shrink2(vec2(12.0, 8.0))).id_salt(("controles", &t.id)), |ui| {
            let (rostos, rosto) = (std::mem::take(&mut self.rostos), if minha { self.meu_rosto() } else { t.rosto.clone() });
            let nome = if minha { self.cfg.nome.clone() } else { t.quem.clone() };
            let titulo = |ui: &mut Ui| {
                ui.horizontal(|ui| {
                    // Em tela cheia a barra de baixo não está à vista.
                    if noticia_do_clipe(ui, p.clipe.as_ref()) {
                        return;
                    }
                    rostos.mostrar(ui, 13.0, &nome, &rosto);
                    ui.label(forte(&t.quem, 15.5).color(cor_do_nome(&rosto)));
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
                if self.na_solta && so_icone(ui, Icone::Recolher, RECOLHER, false).clicked() {
                    self.recolher(ui.ctx(), &t.id);
                }
                // Com menos largura não cabe; no menu está sempre.
                if !self.na_solta && !minha && r.width() >= 600.0 && so_icone(ui, Icone::Soltar, SOLTAR, false).clicked() {
                    self.soltar(t);
                }
                if !self.na_solta && !self.tela_cheia && so_icone(ui, Icone::SoVideo, "Só vídeo", self.painel_oculto).clicked() {
                    self.painel_oculto = !self.painel_oculto;
                }
                let ampliada = self.ampliada.is_some();
                if !self.na_solta && so_icone(ui, Icone::Ampliar, "Ampliar esta", ampliada).clicked() {
                    self.ampliada = (!ampliada).then(|| t.id.clone());
                }
                if self.cfg.clipes && so_icone(ui, Icone::Clipe, CLIPE, false).clicked() {
                    let _ = self.tx.send(if minha { Evento::Clipe(None) } else { Evento::ClipeDe(t.id.clone()) });
                }
                if t.rabiscavel && so_icone(ui, Icone::Caneta, "Rabiscar nesta tela", false).clicked() {
                    self.pegar_a_caneta(t);
                }
                // Na janela estreita não cabem as duas; no menu ela está sempre.
                if t.tem_leve && !(estreita && t.rabiscavel) && so_icone(ui, Icone::Leve, if t.leve { LARGAR_LEVE } else { PEDIR_LEVE }, t.leve).clicked() {
                    let _ = self.tx.send(Evento::PedirLeve(t.id.clone(), !t.leve));
                }
                if !minha {
                    self.volume(ui, t, estreita);
                }
                if !estreita {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), titulo);
                }
            });
            self.rostos = rostos;
        });
    }

    /// O valor e a régua, que nos controles vêm da direita para a esquerda.
    fn regua_do_volume(&mut self, ui: &mut Ui, t: &Transmissao, largura: f32) {
        let mut v = (t.volume * 100.0) as f32;
        let texto = if t.mudo { "mudo".into() } else { format!("{v:.0}%") };
        ui.add_sized([42.0, 18.0], egui::Label::new(egui::RichText::new(texto).small().color(if v > 100.0 && !t.mudo { tema().claro } else { BRANCO })));
        ui.spacing_mut().slider_width = largura;
        let s = deslizante(ui, egui::Slider::new(&mut v, 0.0..=300.0).step_by(5.0).show_value(false));
        s.widget_info(|| egui::WidgetInfo::slider(true, v as f64, format!("Volume de {}", t.quem)));
        if s.double_clicked() {
            v = 100.0;
        }
        if s.changed() || s.double_clicked() {
            let v = v as f64 / 100.0;
            guardar_volume(&mut self.cfg.volumes, &t.chave, &t.app, v);
            let _ = self.tx.send(Evento::Volume(t.id.clone(), v));
        }
        // Arrastando, só grava ao soltar.
        if s.drag_stopped() || ((s.changed() || s.double_clicked()) && !s.dragged()) {
            self.salvar();
        }
    }

    fn volume(&mut self, ui: &mut Ui, t: &Transmissao, estreita: bool) {
        ui.add_space(6.0);
        self.regua_do_volume(ui, t, if estreita { 70.0 } else { 110.0 });
        let (icone, nome) = if t.mudo { (Icone::Mudo, "Ouvir") } else { (Icone::Som, "Silenciar") };
        if so_icone(ui, icone, nome, t.mudo).clicked() {
            let _ = self.tx.send(Evento::Mudo(t.id.clone(), !t.mudo));
        }
    }
}

/// Quanto a imagem demora de lá até aqui, no canto do vídeo.
fn com_maiuscula(t: &str) -> String {
    let mut c = t.chars();
    c.next().map(|p| p.to_uppercase().chain(c).collect()).unwrap_or_default()
}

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
    icones::no_centro(ui.painter(), egui::pos2(x, r.center().y), 21.0, icone, if atual { tema().claro } else { cor });
    foco(ui, &resp);
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if larga {
        ui.painter().text(egui::pos2(r.left() + 42.0, r.center().y), Align2::LEFT_CENTER, nome, egui::FontId::proportional(15.5), cor);
        resp
    } else {
        resp.on_hover_text(nome)
    }
}
