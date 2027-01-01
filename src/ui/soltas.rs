//! Uma transmissão em janela própria. É escolha de quem assiste: tudo abre na janela
//! principal, e cada uma só sai dela quando a pessoa pede.
//!
//! Cada janela se redesenha sozinha, sem passar pela principal: assim ela continua
//! andando, e se fecha, com a principal minimizada ou em outra área de trabalho.

use super::{App, NOME, Painel, Transmissao};
use eframe::egui::{Context, Key, Ui, ViewportBuilder, ViewportClass, ViewportCommand, ViewportId};
use std::{
    collections::HashSet,
    sync::{atomic::AtomicBool, Arc, Mutex, Weak},
    time::{Duration, Instant},
};

/// O que na janela principal fica em `App`, aqui é de cada janela.
pub(super) struct Solta {
    tela_cheia: bool,
    mexeu: Instant,
    /// Já deixou de esperar o monitor; veja `palco::sem_esperar_o_monitor`.
    sem_espera: Arc<AtomicBool>,
}

/// Quais estão em janela própria, para a sala saber qual redesenhar.
pub(super) type Quais = Arc<Mutex<HashSet<String>>>;

pub(super) fn janela_de(id: &str) -> ViewportId {
    ViewportId::from_hash_of(("solta", id))
}

/// Chegou um quadro de `id`: só a janela em que ela está precisa mudar.
pub(super) fn redesenhar(ctx: &Context, quais: &Quais, id: &str) {
    // Com `quais` preso: pedir o desenho de uma janela que acabou de fechar criaria outra,
    // vazia, e com ela minimizada o eframe cai, chamando a si mesmo sem parar. Quem fecha a
    // tira daqui antes.
    let quais = quais.lock().unwrap();
    ctx.request_repaint_of(if quais.contains(id) { janela_de(id) } else { ViewportId::ROOT });
}

pub(super) fn redesenhar_tudo(ctx: &Context, quais: &Quais) {
    ctx.request_repaint_of(ViewportId::ROOT);
    quais.lock().unwrap().iter().for_each(|id| ctx.request_repaint_of(janela_de(id)));
}

/// Abre a janela ou, se já existe, a mantém aberta por mais um quadro.
///
/// O egui fecha a janela que a dona dela deixa de pedir, e a dona é quem pediu por último.
/// Pedindo a si mesma, ela não depende da principal para se fechar: o Wayland não desenha
/// a que está escondida.
pub(super) fn manter(ctx: &Context, app: Weak<Mutex<App>>, id: String, titulo: String) {
    pedir(ctx, app, id, titulo, false);
}

fn pedir(ctx: &Context, app: Weak<Mutex<App>>, id: String, titulo: String, dona_de_si: bool) {
    let feitio = ViewportBuilder::default().with_title(&titulo).with_app_id("cyberstand").with_inner_size([960.0, 540.0]).with_min_inner_size([360.0, 240.0]);
    ctx.show_viewport_deferred(janela_de(&id), feitio, move |ui, classe| {
        // Fraca: o egui guarda esta função, e a sala precisa se encerrar com o app.
        let Some(a) = app.upgrade() else { return };
        let novo = a.lock().unwrap().desenhar_solta(ui, &id);
        if classe != ViewportClass::Deferred {
            return;
        }
        if novo.is_none() {
            if dona_de_si {
                return;
            }
            // Ainda é da principal: passa a ser dela mesma, e se fecha no próximo quadro.
            ui.ctx().request_repaint();
        }
        pedir(ui.ctx(), app.clone(), id.clone(), novo.unwrap_or_else(|| titulo.clone()), true);
    });
}

/// No Wayland um programa não põe as próprias janelas na frente; só o Hyprland aceita
/// pedidos.
pub(super) fn da_para_trazer() -> bool {
    let tem = |v| std::env::var_os(v).is_some_and(|v| !v.is_empty());
    cfg!(windows) || !(tem("WAYLAND_DISPLAY") || tem("WAYLAND_SOCKET")) || tem("HYPRLAND_INSTANCE_SIGNATURE")
}

fn titulo(t: &Transmissao) -> String {
    format!("{}: {} - cyberspace.", t.quem, t.app)
}

impl App {
    pub(super) fn solta(&self, t: &Transmissao) -> bool {
        self.soltas.contains_key(&t.id)
    }

    pub(super) fn soltar(&mut self, t: &Transmissao) {
        self.quais_soltas.lock().unwrap().insert(t.id.clone());
        self.saindo.remove(&t.id);
        self.soltas.insert(t.id.clone(), Solta { tela_cheia: false, mexeu: Instant::now(), sem_espera: Default::default() });
    }

    /// De volta à janela principal, sem parar de assistir.
    pub(super) fn recolher(&mut self, ctx: &Context, id: &str) {
        if self.soltas.remove(id).is_none() {
            return;
        }
        self.quais_soltas.lock().unwrap().remove(id);
        self.saindo.insert(id.into(), false);
        ctx.request_repaint_of(janela_de(id));
        ctx.request_repaint_of(ViewportId::ROOT);
    }

    pub(super) fn mostrar_solta(&self, ctx: &Context, t: &Transmissao) {
        for c in [ViewportCommand::Minimized(false), ViewportCommand::Focus] {
            ctx.send_viewport_cmd_to(janela_de(&t.id), c);
        }
        ctx.request_repaint_of(janela_de(&t.id));
        crate::bandeja::trazer_para_frente(&titulo(t));
    }

    /// Quem parou de transmitir, ou que se deixou de ver, perde a janela. E a que foi
    /// fechada minimizada, pela barra de tarefas, não se desenha para perceber.
    pub(super) fn cuidar_das_soltas(&mut self, ctx: &Context, p: &Painel) {
        let fechada = |id: &str| ctx.input(|i| i.raw.viewports.get(&janela_de(id)).is_some_and(|j| j.close_requested()));
        let vale = |id: &str| p.transmissoes.iter().any(|t| t.vendo && t.id == id);
        let sair: Vec<String> = self.soltas.keys().filter(|id| !vale(id) || fechada(id)).cloned().collect();
        sair.iter().for_each(|id| self.recolher(ctx, id));
    }

    /// Minimizada, a janela não se desenha, e por isso não se fecha sozinha. A principal
    /// a toma para si num quadro, e no seguinte deixa de pedi-la. Devolve as do primeiro.
    pub(super) fn fechar_as_que_saem(&mut self, ctx: &Context) -> Vec<(String, String)> {
        let existe = |id: &str| ctx.input(|i| i.raw.viewports.contains_key(&janela_de(id)));
        self.saindo.retain(|id, tomada| !*tomada && existe(id));
        self.saindo.iter_mut().map(|(id, tomada)| {
            *tomada = true;
            (id.clone(), NOME.to_string())
        }).collect()
    }

    /// As que devem estar abertas agora: id e título.
    pub(super) fn soltas_abertas(&self) -> Vec<(String, String)> {
        let p = self.painel.lock().unwrap();
        p.transmissoes.iter().filter(|t| t.vendo && self.solta(t)).map(|t| (t.id.clone(), titulo(t))).collect()
    }

    /// Desenha a janela de `id` e devolve o título dela, ou `None` se é para fechar.
    pub(super) fn desenhar_solta(&mut self, ui: &mut Ui, id: &str) -> Option<String> {
        let p = self.painel.lock().unwrap().clone();
        let t = p.transmissoes.iter().find(|t| t.vendo && t.id == id);
        let (Some(t), false) = (t, ui.input(|i| i.viewport().close_requested())) else {
            self.recolher(ui.ctx(), id);
            return None;
        };
        let s = self.soltas.get(id)?;
        palco_sem_espera(ui, &s.sem_espera);
        // O palco é o mesmo da janela principal, com o estado desta.
        let daqui = (s.tela_cheia, s.mexeu, None, true);
        let de_la = self.trocar_de_janela(daqui);
        if self.rabiscando(t) {
            self.cuidar_da_caneta(ui, &[t]);
        }
        if ui.input(|i| i.key_pressed(Key::F11)) {
            self.cheia(ui, !self.tela_cheia);
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.cheia(ui, false);
        }
        self.palco(ui, ui.available_rect_before_wrap(), &[t], &p);
        let (tela_cheia, mexeu, ..) = self.trocar_de_janela(de_la);
        // Para os controles sumirem com o ponteiro parado.
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        let s = self.soltas.get_mut(id)?;
        (s.tela_cheia, s.mexeu) = (tela_cheia, mexeu);
        Some(titulo(t))
    }

    fn trocar_de_janela(&mut self, (cheia, mexeu, ampliada, na_solta): (bool, Instant, Option<String>, bool)) -> (bool, Instant, Option<String>, bool) {
        use std::mem::replace;
        (replace(&mut self.tela_cheia, cheia), replace(&mut self.mexeu, mexeu), replace(&mut self.ampliada, ampliada), replace(&mut self.na_solta, na_solta))
    }
}

/// Uma janela esperando o monitor atrasa as outras, que são da mesma thread: com duas,
/// cada uma ficaria com metade dos quadros. Só a principal espera.
#[cfg(windows)]
fn palco_sem_espera(ui: &Ui, feito: &Arc<AtomicBool>) {
    crate::palco::sem_esperar_o_monitor(ui, feito);
}

/// No Wayland o eframe já não espera em janela nenhuma.
#[cfg(not(windows))]
fn palco_sem_espera(_: &Ui, _: &Arc<AtomicBool>) {}

#[cfg(all(test, target_os = "linux"))]
mod testes {
    use super::*;
    use crate::{assistir::Imagem, config::Config, sala::Onde, ui::{pecas::vestir, Casa}};
    use std::{process::Command, sync::{atomic::{AtomicBool, Ordering}, mpsc::channel, OnceLock}};
    use winit::platform::{wayland, x11};

    /// Um quadro de uma cor só, em NV12.
    fn quadro(y: u8, u: u8, v: u8) -> Arc<Imagem> {
        gst::init().unwrap();
        let info = gst_video::VideoInfo::builder(gst_video::VideoFormat::Nv12, 320, 180).build().unwrap();
        let mut dados = vec![y; 320 * 180];
        dados.extend([u, v].repeat(160 * 90));
        let i = Imagem::default();
        *i.tamanho.lock().unwrap() = (320, 180);
        *i.quadro.lock().unwrap() = Some(gst::Sample::builder().buffer(&gst::Buffer::from_slice(dados)).caps(&info.to_caps().unwrap()).build());
        i.numero.store(1, Ordering::Relaxed);
        Arc::new(i)
    }

    fn sway(pedido: &str) -> String {
        String::from_utf8(Command::new("swaymsg").args(pedido.split('|')).output().unwrap().stdout).unwrap()
    }

    fn ate(oque: &str, f: impl Fn() -> bool) {
        let inicio = Instant::now();
        while !f() {
            assert!(inicio.elapsed() < Duration::from_secs(10), "esperando: {oque}\n{}", sway("-t|get_tree"));
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// O roteiro corre noutra thread: se ele falhasse, a janela ficaria aberta para sempre.
    struct Encerrar;
    impl Drop for Encerrar {
        fn drop(&mut self) {
            if std::thread::panicking() {
                std::process::exit(101);
            }
        }
    }

    fn aberta(titulo: &str) -> bool {
        sway("-t|get_tree").contains(&format!("\"name\": \"{titulo}\""))
    }

    /// Janelas de verdade, num compositor só delas: `testes/janelas.sh` abre um sem
    /// monitor e roda este. Nunca na sessão de alguém.
    #[test]
    #[ignore]
    fn janela_separada_vive_com_a_principal_escondida() {
        assert!(std::env::var("CYBERSTAND_COMPOSITOR_DE_TESTE").is_ok(), "rode por testes/janelas.sh");
        rodar(move |app, ctx, quais, fim| {
            let mudar = |f: &dyn Fn(&mut App)| {
                f(&mut app.lock().unwrap());
                redesenhar_tudo(ctx, quais);
            };
            let soltar = |i: usize| mudar(&|a| {
                let t = a.painel.lock().unwrap().transmissoes[i].clone();
                a.soltar(&t);
            });
            let fotografar = |nome: &str| {
                let arquivo = std::path::PathBuf::from(std::env::var_os("ARQ_IMAGENS").unwrap_or_else(|| std::env::temp_dir().into())).join(format!("{nome}.png"));
                assert!(Command::new("grim").arg(&arquivo).status().unwrap().success());
                image::open(&arquivo).unwrap().to_rgb8()
            };
            let cores = |nome: &str| {
                let f = fotografar(nome);
                let conta = |c: [u8; 3]| f.pixels().filter(|p| p.0.iter().zip(c).all(|(a, b)| a.abs_diff(b) < 40)).count();
                (conta([255, 0, 0]), conta([0, 0, 255]))
            };
            assert!(!aberta(ANA) && !aberta(BIA), "sem pedir, uma janela só");
            soltar(0);
            ate("a da Ana", || aberta(ANA));
            ate("as duas imagens, cada uma na sua janela", || cores("lado-a-lado").0 > 50_000 && cores("lado-a-lado").1 > 50_000);

            // A principal vai para uma área de trabalho que ninguém vê, e a da Ana segue andando.
            let esconder = || sway("[title=\"^cyberspace[.]$\"] move to workspace 2");
            let mostrar = || sway("[title=\"^cyberspace[.]$\"] move to workspace 1");
            esconder();
            ate("só a da Ana", || cores("so-a-ana").1 == 0);
            let passos = || ctx.cumulative_pass_nr_for(janela_de("a"));
            let antes = passos();
            for _ in 0..30 {
                redesenhar(ctx, quais, "a");
                std::thread::sleep(Duration::from_millis(33));
            }
            println!("{} desenhos em 30 quadros, com a principal escondida", passos() - antes);
            assert!(passos() - antes >= 20);
            // Fechá-la não espera a principal aparecer, e a imagem volta para lá.
            sway("[title=\"^Ana\"] kill");
            ate("fechar a da Ana", || !aberta(ANA));
            assert!(app.lock().unwrap().soltas.is_empty() && aberta("cyberspace."));
            mostrar();
            ate("as duas na principal", || cores("de-volta").0 > 50_000 && cores("de-volta").1 > 50_000);

            // Quem para de transmitir leva a janela, mesmo com a principal escondida.
            soltar(1);
            ate("a da Bia", || aberta(BIA));
            esconder();
            std::thread::sleep(Duration::from_millis(300));
            mudar(&|a| {
                a.painel.lock().unwrap().transmissoes.pop();
            });
            ate("fim da Bia", || !aberta(BIA));

            // A principal a recolhe mesmo quando é ela que está escondida.
            mostrar();
            soltar(0);
            ate("a da Ana, de novo", || aberta(ANA));
            sway("[title=\"^Ana\"] move to workspace 2");
            std::thread::sleep(Duration::from_millis(1500));
            mudar(&|a| a.recolher(ctx, "a"));
            ate("recolher a escondida", || !aberta(ANA));

            // Fechar a principal encerra o app, com janela separada e tudo.
            soltar(0);
            ate("a da Ana, pela última vez", || aberta(ANA));
            drop(app);
            sway("[title=\"^cyberspace[.]$\"] kill");
            ate("fim do app", || fim.load(Ordering::Relaxed));
        });
    }

    /// Minimizada, o eframe não desenha a janela, e ela não notaria que é para fechar.
    /// O gerenciador é o openbox: no Wayland não se sabe quem está minimizada.
    #[test]
    #[ignore]
    fn janela_separada_minimizada_se_fecha() {
        assert!(std::env::var("CYBERSTAND_X11_DE_TESTE").is_ok(), "rode por testes/janelas.sh");
        rodar(move |app, ctx, quais, fim| {
            let ha = |quem: &str| Command::new("xdotool").args(["search", "--name", &format!("^{quem}")]).output().unwrap().status.success();
            let comando = |j: ViewportId, c: ViewportCommand| {
                ctx.send_viewport_cmd_to(j, c);
                redesenhar_tudo(ctx, quais);
            };
            // Quadros chegando o tempo todo, também enquanto as janelas abrem e fecham.
            let (c, q) = (ctx.clone(), quais.clone());
            std::thread::spawn(move || loop {
                ["a", "b"].iter().for_each(|id| redesenhar(&c, &q, id));
                std::thread::sleep(Duration::from_millis(2));
            });
            let (principal, ana) = (ViewportId::ROOT, janela_de("a"));
            let minimizada = |j: ViewportId| ctx.input_for(principal, |i| i.raw.viewports.get(&j).is_some_and(|v| v.minimized == Some(true)));
            let soltar = |i: usize, quem: &str| {
                let mut a = app.lock().unwrap();
                let t = a.painel.lock().unwrap().transmissoes[i].clone();
                a.soltar(&t);
                drop(a);
                redesenhar_tudo(ctx, quais);
                ate("abrir", || ha(quem));
            };
            // Fechada pela barra de tarefas, com a principal à vista e depois sem ela.
            for esconder in [false, true] {
                soltar(0, ANA);
                comando(ana, ViewportCommand::Minimized(true));
                ate("minimizar a da Ana", || minimizada(ana));
                if esconder {
                    comando(principal, ViewportCommand::Minimized(true));
                    ate("minimizar a principal", || minimizada(principal));
                }
                comando(ana, ViewportCommand::Close);
                ate("fechar a minimizada", || !ha(ANA));
                assert!(app.lock().unwrap().soltas.is_empty());
                comando(principal, ViewportCommand::Minimized(false));
                ate("a principal de volta", || !minimizada(principal));
            }
            // As duas minimizadas, e quem transmitia parou.
            soltar(1, BIA);
            comando(janela_de("b"), ViewportCommand::Minimized(true));
            ate("minimizar a da Bia", || minimizada(janela_de("b")));
            comando(principal, ViewportCommand::Minimized(true));
            ate("minimizar a principal", || minimizada(principal));
            app.lock().unwrap().painel.lock().unwrap().transmissoes.pop();
            redesenhar_tudo(ctx, quais);
            ate("fim da Bia", || !ha(BIA));
            // "Sair", na bandeja, com as duas minimizadas.
            comando(principal, ViewportCommand::Minimized(false));
            ate("a principal de volta", || !minimizada(principal));
            soltar(0, ANA);
            for j in [ana, principal] {
                comando(j, ViewportCommand::Minimized(true));
                ate("minimizar as duas", || minimizada(j));
            }
            drop(app);
            comando(principal, ViewportCommand::Close);
            ate("fim do app", || fim.load(Ordering::Relaxed));
        });
    }

    const ANA: &str = "Ana: Elden Ring - cyberspace.";
    const BIA: &str = "Bia: Elden Ring - cyberspace.";

    /// Abre o app de verdade, assistindo a Ana e a Bia, e segue o roteiro noutra thread.
    fn rodar(roteiro: impl FnOnce(Arc<Mutex<App>>, &Context, &Quais, &AtomicBool) + Send + 'static) {
        let t = |id: &str, quem: &str, imagem| Transmissao { id: id.into(), quem: quem.into(), app: "Elden Ring".into(), vendo: true, ligada: true, volume: 1.0, imagem: Some(imagem), ..Default::default() };
        // Vermelho e azul, para saber o que cada janela mostra.
        let transmissoes = vec![t("a", "Ana", quadro(63, 102, 240)), t("b", "Bia", quadro(32, 240, 118))];
        let painel = Painel { sala: Some(Onde::default()), transmissoes, ..Default::default() };
        let (tx, _rx) = channel();
        let app = Arc::new(Mutex::new(App::novo(Config::default(), 1, tx, Arc::new(Mutex::new(painel)))));
        let (fraca, tela) = (Arc::downgrade(&app), Arc::new(OnceLock::<Context>::new()));
        let (acabou, a, c) = (Arc::new(AtomicBool::new(false)), fraca.clone(), tela.clone());
        let fim = acabou.clone();
        let fio = std::thread::spawn(move || {
            let _encerrar = Encerrar;
            ate("principal", || c.get().is_some());
            let (app, ctx) = (a.upgrade().unwrap(), c.get().unwrap());
            let quais = app.lock().unwrap().quais_soltas.clone();
            roteiro(app, ctx, &quais, &fim);
        });
        let opcoes = eframe::NativeOptions {
            viewport: ViewportBuilder::default().with_inner_size([1120.0, 720.0]),
            event_loop_builder: Some(Box::new(|b| {
                wayland::EventLoopBuilderExtWayland::with_any_thread(b, true);
                x11::EventLoopBuilderExtX11::with_any_thread(b, true);
            })),
            ..Default::default()
        };
        eframe::run_native("cyberspace.", opcoes, Box::new(move |cc| {
            vestir(&cc.egui_ctx);
            let _ = tela.set(cc.egui_ctx.clone());
            Ok(Box::new(Casa(app)))
        })).unwrap();
        acabou.store(true, Ordering::Relaxed);
        fio.join().unwrap();
        assert!(fraca.upgrade().is_none(), "nada pode segurar o app: a sala se encerra com ele");
    }
}
