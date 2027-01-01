use super::*;
use crate::{config::{Destino, Guardada}, espectador::Medicao, sala::Pessoa};
use egui::accesskit::Role::{Button, CheckBox};
use egui_kittest::{kittest::Queryable, Harness};

const LINK: &str = "https://x/#AAECAwQFBgcICQoLDA0ODw";
const SALA: &str = "AAECAwQFBgcICQoLDA0ODw";

fn na_do_amigo() -> Option<crate::sala::Onde> {
    Some(crate::sala::Onde { segredo: SALA.into(), ..Default::default() })
}

fn entrou(rx: &Receiver<Evento>) -> Option<Destino> {
    match rx.try_recv() {
        Ok(Evento::Entrar(d)) => Some(d),
        _ => None,
    }
}

/// Já na própria sala, salvo se o painel diz outra.
fn app(mut painel: Painel) -> (App, Receiver<Evento>) {
    painel.sala.get_or_insert(crate::sala::Onde { segredo: "x".into(), minha: true, ..Default::default() });
    let (tx, rx) = std::sync::mpsc::channel();
    let j = |i: &str, t: &str, a: &str| Janela { id: i.into(), titulo: t.into(), app: a.into(), pid: 1 };
    let a = App::novo(Config { segredo: "x".into(), ..Default::default() }, 1, tx, Arc::new(Mutex::new(painel)));
    a.vitrine.lock().unwrap().janelas = Some(Ok(vec![
        Janela::de_tela("DP-2", "Tela DP-2".into(), 1920, 1080),
        Janela::de_tela("HDMI-A-2", "Tela HDMI-A-2".into(), 2560, 2880),
        j("1", "Team Fortress 2", "gamescope"),
        j("2", "Elden Ring", "steam_app_1245620"),
        j("3", "Um título de janela comprido demais para caber num cartão só", "navegador"),
        j("4", "Bloco de notas", "editor"),
        j("5", "Terminal", "kitty"),
    ]));
    (a, rx)
}

/// As fontes só valem no quadro seguinte ao que as instala.
fn janela(tam: [f32; 2], a: App) -> Harness<'static, App> {
    com(Harness::builder().with_size(tam), a)
}

fn com(b: egui_kittest::HarnessBuilder<App>, a: App) -> Harness<'static, App> {
    let mut vestida = false;
    let mut h = b.build_ui_state(
        move |ui, a: &mut App| {
            if std::mem::replace(&mut vestida, true) {
                a.desenhar(ui);
            } else {
                vestir(ui.ctx());
            }
        },
        a,
    );
    h.run_steps(4);
    h
}

fn clicar(h: &mut Harness<'static, App>, nome: &str) {
    h.get_by_role_and_label(Button, nome).click();
    h.run_steps(4);
}

/// Um zigue-zague de duas pessoas.
fn rabiscada() -> crate::riscos::Lousa {
    let l = crate::riscos::de_teste([0xff, 0x3b, 0x4a]);
    l.lock().unwrap().riscar("caio", 1, 0, [0x7f, 0xd8, 0x8a], 90, (0..40).map(|i| [2000 + i * 100, 3000 + (i % 8) * 200]).collect());
    l
}

fn fonte(id: &str, quem: &str, vendo: bool) -> Transmissao {
    Transmissao { id: id.into(), quem: quem.into(), app: "Elden Ring".into(), vendo, volume: 1.0, ..Default::default() }
}

#[test]
fn entra_na_sala_do_link_colado_e_a_guarda() {
    let (mut a, rx) = app(Painel::default());
    a.convidado = format!(" {LINK} ");
    let mut h = janela([1120.0, 720.0], a);
    clicar(&mut h, "Salas");
    clicar(&mut h, "Entrar");
    assert!(entrou(&rx).is_some_and(|d| d.segredo == SALA && !d.minha));
    assert_eq!(h.state().pagina, Pagina::Sala);
    assert_eq!(h.state().cfg.salas[0].link, LINK);
    h.state_mut().convidado = "K7M2P 9XQ4T".into();
    clicar(&mut h, "Salas");
    clicar(&mut h, "Entrar");
    assert!(entrou(&rx).is_some_and(|d| d.segredo == "k7m2p-9xq4t"));
    assert_eq!(h.state().cfg.salas[0].segredo, "k7m2p-9xq4t");
}

#[test]
fn em_tela_larga_o_conteudo_fica_no_meio() {
    for (pagina, texto) in [(Pagina::Sala, "O que vamos assistir?"), (Pagina::Ajustes, "Ajustes"), (Pagina::Salas, "Criar uma sala")] {
        let (mut a, _rx) = app(Painel::default());
        a.pagina = pagina;
        let h = janela([1810.0, 1020.0], a);
        // Entre a lateral, de 252, e a borda direita.
        let meio = (252.0 + 1810.0) / 2.0;
        let r = h.get_all_by_label(texto).map(|n| n.rect()).max_by(|a, b| a.left().total_cmp(&b.left())).unwrap();
        if pagina == Pagina::Sala {
            assert!((r.center().x - meio).abs() < 2.0, "{r:?}");
        } else {
            assert!((r.left() - (meio - 340.0)).abs() < 24.0, "{texto}: {r:?}");
        }
    }
}

#[test]
fn lateral_se_alarga_ate_um_limite_e_lembra() {
    let (a, _rx) = app(Painel::default());
    let mut h = janela([1120.0, 720.0], a);
    let divisa = |h: &Harness<'static, App>| h.get_by_label("Largura da lateral").rect().center().x + 0.5 - 8.0; // A margem da janela de teste.
    assert_eq!(divisa(&h), 252.0);
    for (de, para, fica) in [(252.0, 300.0, 300.0), (300.0, 900.0, 340.0), (340.0, 20.0, 252.0), (252.0, 310.0, 310.0)] {
        arrastar(&mut h, egui::pos2(de + 8.0, 400.0), egui::pos2(para + 8.0, 400.0));
        assert!((divisa(&h) - fica).abs() < 2.0, "{de} a {para}: {}", divisa(&h));
    }
    assert!((h.state().cfg.lateral - 310.0).abs() < 2.0);
    // Na menor janela em que ela aparece inteira, quem não encolhe é o conteúdo.
    let (mut a, _rx) = app(Painel::default());
    a.cfg.lateral = 340.0;
    assert_eq!(divisa(&janela([876.0, 720.0], a)), 252.0);
    let (mut a, _rx) = app(Painel::default());
    a.cfg.lateral = f32::NAN;
    assert_eq!(divisa(&janela([1120.0, 720.0], a)), 252.0);
}

#[test]
fn cor_do_app_se_troca_e_se_restaura() {
    let (mut a, _rx) = app(Painel::default());
    a.pagina = Pagina::Ajustes;
    let mut h = janela([1120.0, 1900.0], a);
    let padrao = Tema::from(None);
    assert!(tema() == padrao && h.query_by_label("Restaurar a cor padrão").is_none());
    let radio = egui::accesskit::Role::RadioButton;
    h.get_by_role_and_label(radio, "Verde").click();
    h.run_steps(4);
    let verde = Some([0x7f, 0xd8, 0x8a]);
    assert!(h.state().cfg.tema == verde && h.state().tema_salvo == verde && tema() == verde.into());
    assert_eq!(h.ctx.global_style().visuals.selection.bg_fill, tema().apagado);
    assert_eq!(tema().cheio, egui::Color32::from_rgb(0x7f, 0xd8, 0x8a), "a cor aplicada é a escolhida");
    clicar(&mut h, "Restaurar a cor padrão");
    assert!(h.state().cfg.tema.is_none() && tema() == padrao);
    // Numa sala com cor, vale a dela, a menos que a pessoa não queira.
    let s = h.state_mut().cfg.criar_sala("Filmes", "");
    h.state_mut().cfg.salas[0].cor = Some([0x5c, 0xd0, 0xd6]);
    h.state().painel.lock().unwrap().sala.as_mut().unwrap().segredo = s;
    h.run_steps(4);
    assert_eq!(tema(), Some([0x5c, 0xd0, 0xd6]).into());
    h.get_by_role_and_label(CheckBox, "Usar a cor da sala").click();
    h.run_steps(4);
    assert_eq!(tema(), padrao);
}

#[test]
fn quem_criou_a_sala_muda_a_foto_e_a_cor_dela() {
    let (mut a, rx) = app(Painel::default());
    let s = a.cfg.criar_sala("Filmes", "");
    a.painel.lock().unwrap().sala.as_mut().unwrap().segredo = s.clone();
    a.pagina = Pagina::Salas;
    let mut h = janela([1120.0, 900.0], a);
    clicar(&mut h, "Mudar a sala Filmes");
    clicar(&mut h, "Foto e cor");
    let foto = crate::retrato::de_teste([20, 90, 150]);
    let imagem = image::RgbImage::from_raw(256, 256, foto.rgb).unwrap();
    let ctx = h.ctx.clone();
    h.state_mut().perfil.as_mut().unwrap().recortar(&ctx, imagem.into());
    h.run_steps(4);
    clicar(&mut h, "Usar esta foto");
    let hash = match rx.try_recv() {
        Ok(Evento::CaraDaSala(Some(a), None, _)) => a.hash.clone(),
        _ => panic!("a sala precisa saber"),
    };
    h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "Verde").click();
    h.run_steps(4);
    assert!(matches!(rx.try_recv(), Ok(Evento::CaraDaSala(Some(a), Some([0x7f, 0xd8, 0x8a]), _)) if a.hash == hash));
    assert!(rx.try_recv().is_err() && h.state().meu_avatar.is_none() && h.state().cfg.cor.is_none(), "a da pessoa não muda");
    let d = h.state().cfg.destino(&s, None).unwrap();
    assert!(!d.avatar.is_empty() && d.cor.is_some() && d.cara > 0, "vai junto ao entrar de novo");
    clicar(&mut h, "Tirar a foto");
    clicar(&mut h, "Pronto");
    assert!(matches!(rx.try_recv(), Ok(Evento::CaraDaSala(None, Some(_), v)) if v > d.cara));
}

#[test]
fn cara_da_sala_do_amigo_fica_guardada() {
    let foto = Arc::new(crate::retrato::de_teste([20, 90, 150]));
    let (mut a, _rx) = app(Painel { sala: na_do_amigo(), ..Default::default() });
    a.entrar_em(LINK, None);
    let mut p = a.painel.lock().unwrap().clone();
    let o = p.sala.as_mut().unwrap();
    (o.rosto, o.cara) = (crate::retrato::Rosto { avatar: foto.hash.clone(), cor: Some([1, 2, 3]) }, 7);
    a.lembrar(&p);
    assert!((a.cfg.salas[0].cor, a.cfg.salas[0].cara) == (Some([1, 2, 3]), 7) && a.cfg.salas[0].avatar.is_empty(), "a foto ainda não chegou");
    p.avatares.insert(foto.hash.clone(), foto.clone());
    a.lembrar(&p);
    a.cuidar_das_caras();
    assert_eq!(a.rosto_da_sala(&a.cfg.salas[0]).avatar, foto.hash);
    let h = janela([1120.0, 720.0], a);
    assert!(h.query_by_role_and_label(Button, "Mudar foto e cor").is_none(), "só quem criou muda");
    let mut a = h.into_state();
    p.sala.as_mut().unwrap().rosto = Default::default();
    p.sala.as_mut().unwrap().cara = 8;
    a.lembrar(&p);
    assert!(a.cfg.salas[0].avatar.is_empty() && a.cfg.salas[0].cor.is_none());
}

#[test]
fn perfil_tem_botao_de_fechar() {
    let (mut a, _rx) = app(Painel::default());
    a.perfil = Some(Default::default());
    let mut h = janela([1120.0, 720.0], a);
    clicar(&mut h, "Fechar");
    assert!(h.state().perfil.is_none());
}

/// Confere os pixels: o meio do desenho da letra é o meio do círculo, a menos do
/// arredondamento, que nunca chega a um pixel.
#[test]
fn inicial_fica_no_meio_do_circulo() {
    if std::env::var_os("ARQ_IMAGENS").is_none() {
        return; // Precisa desenhar de verdade, como `imagens`.
    }
    const L: [&str; 12] = ["P", "L", "T", "J", "S", "F", "Q", "É", "Ç", "W", "I", "7"];
    let mut vestida = false;
    let mut h = Harness::builder().with_size([800.0, 200.0]).wgpu().build_ui(move |ui| {
        if !std::mem::replace(&mut vestida, true) {
            return vestir(ui.ctx());
        }
        for (i, l) in L.iter().enumerate() {
            for (y, raio) in [(50.0, 9.0), (100.0, 18.0), (160.0, 28.0)] {
                rosto::Rostos::default().pintar(ui, egui::pos2(40.0 + 60.0 * i as f32, y), raio, l, &Default::default());
            }
        }
    });
    h.run_steps(4);
    let img = h.render().unwrap();
    for (i, l) in L.iter().enumerate() {
        for (y, raio) in [(50.0f32, 9.0f32), (100.0, 18.0), (160.0, 28.0)] {
            let c = [40.0 + 60.0 * i as f32, y];
            // Quanto de branco há em cada coluna e em cada linha: a da beirada só
            // conta pela parte coberta.
            let mut tinta = [[0f32; 64]; 2];
            let fundo = *img.get_pixel(c[0] as u32, (c[1] - raio + 2.0) as u32).0[..3].iter().min().unwrap() as f32;
            for (x, y, p) in img.enumerate_pixels() {
                let d = [x as f32 + 0.5 - c[0], y as f32 + 0.5 - c[1]];
                if d[0].hypot(d[1]) < raio - 1.5 {
                    let q = (*p.0[..3].iter().min().unwrap() as f32 - fundo) / (243.0 - fundo);
                    for k in 0..2 {
                        let n = &mut tinta[k][(d[k] + 32.0) as usize];
                        *n = n.max(q);
                    }
                }
            }
            let fora = tinta.map(|t| {
                let (i, f) = (t.iter().position(|q| *q > 0.1).unwrap(), t.iter().rposition(|q| *q > 0.1).unwrap());
                ((i as f32 + 1.0 - t[i]) + (f as f32 + t[f])) / 2.0 - 32.0
            });
            println!("{l} {raio}: {fora:?}");
            assert!(fora.iter().all(|f| f.abs() < 0.8), "{l} com raio {raio} está {fora:?} fora do meio");
        }
    }
}

#[test]
fn sem_sala_so_se_escolhe_uma() {
    for tam in [1120.0, 420.0] {
        let (a, rx) = app(Painel::default());
        a.painel.lock().unwrap().sala = None;
        let mut h = janela([tam, 900.0], a);
        assert_eq!(h.state().pagina, Pagina::Salas);
        assert!(h.query_by_label("Convidar").is_none());
        clicar(&mut h, "Transmitir");
        assert!(!h.state().escolhendo && rx.try_recv().is_err());
        h.state_mut().nova.nome = " Jogatina ".into();
        h.state_mut().nova.senha = "abacate".into();
        clicar(&mut h, "Criar sala");
        let d = entrou(&rx).unwrap();
        assert!(d.minha && d.nome == "Jogatina" && d.senha == "abacate");
        assert_eq!(h.state().pagina, Pagina::Sala);
        let g = &h.state().cfg.salas;
        assert!(g.len() == 1 && g[0].segredo == d.segredo && g[0].quando > 0);
    }
}

#[test]
fn link_de_sala_com_senha_a_pede_antes_de_entrar() {
    let (mut a, rx) = app(Painel::default());
    let com = format!("{LINK}&senha");
    assert!(a.ir_para(&com) && rx.try_recv().is_err());
    a.convite.as_mut().unwrap().senha = " abacate".into();
    let mut h = janela([1120.0, 720.0], a);
    clicar(&mut h, "Entrar na sala");
    assert_eq!(entrou(&rx).unwrap().senha, "abacate");
    // Da segunda vez já sabe.
    assert!(h.state_mut().ir_para(&com));
    assert_eq!(entrou(&rx).unwrap().senha, "abacate");
    // Quem criou a sala mudou a senha.
    h.state().painel.lock().unwrap().sala = Some(crate::sala::Onde { segredo: SALA.into(), com_senha: true, senha_errada: true, ..Default::default() });
    h.state_mut().outra_senha = "abacaxi".into();
    h.run_steps(4);
    h.get_by_label("A senha não confere");
    clicar(&mut h, "Tentar de novo");
    assert_eq!(entrou(&rx).unwrap().senha, "abacaxi");
    assert_eq!((h.state().cfg.salas.len(), h.state().cfg.salas[0].senha.as_str()), (1, "abacaxi"));
}

#[test]
fn sala_nossa_se_muda_troca_de_codigo_e_apaga() {
    let (mut a, rx) = app(Painel::default());
    let s = a.cfg.criar_sala("", "");
    a.painel.lock().unwrap().sala = Some(crate::sala::Onde { segredo: s.clone(), minha: true, ..Default::default() });
    a.pagina = Pagina::Salas;
    let mut h = janela([1120.0, 900.0], a);
    clicar(&mut h, "Mudar a sala Minha sala");
    h.state_mut().edicao.as_mut().unwrap().nome = "Filmes".into();
    clicar(&mut h, "Salvar");
    assert!(matches!(rx.try_recv(), Ok(Evento::Renomear(n)) if n == "Filmes") && rx.try_recv().is_err(), "mudar o nome não desconecta ninguém");
    clicar(&mut h, "Mudar a sala Filmes");
    h.state_mut().edicao.as_mut().unwrap().senha = "abacate".into();
    h.run_steps(4); // O aviso empurra os botões.
    clicar(&mut h, "Salvar");
    let d = entrou(&rx).unwrap();
    assert_eq!((d.segredo == s, d.senha.as_str(), d.nome.as_str()), (true, "abacate", "Filmes"));
    clicar(&mut h, "Salas");
    clicar(&mut h, "Mudar a sala Filmes");
    clicar(&mut h, "Trocar o código");
    clicar(&mut h, "Trocar e desconectar");
    assert!(entrou(&rx).is_some_and(|d| d.segredo != s && d.minha && d.senha == "abacate"));
    let nova = h.state().cfg.salas[0].segredo.clone();
    h.state().painel.lock().unwrap().sala.as_mut().unwrap().segredo = nova;
    clicar(&mut h, "Salas");
    clicar(&mut h, "Mudar a sala Filmes");
    clicar(&mut h, "Apagar a sala");
    assert_eq!(h.state().cfg.salas.len(), 1);
    assert!(rx.try_recv().is_err(), "só depois de confirmar");
    clicar(&mut h, "Apagar para sempre");
    assert!(matches!(rx.try_recv(), Ok(Evento::SairDaSala)));
    assert!(h.state().cfg.salas.is_empty());
}

#[test]
fn lateral_lista_as_salas_e_troca_com_um_clique() {
    let (mut a, rx) = app(Painel::default());
    for n in 0..9 {
        a.cfg.criar_sala(&format!("s{n}"), "");
    }
    a.cfg.salas[8].quando = 5; // s0, a mais usada, no fim da lista.
    let s = a.cfg.salas[7].segredo.clone();
    a.painel.lock().unwrap().sala = Some(crate::sala::Onde { segredo: s, minha: true, ..Default::default() });
    let mut h = janela([1120.0, 720.0], a);
    let vistas = (0..9).filter(|n| h.query_by_label(&format!("Entrar na sala s{n}")).is_some()).count();
    assert_eq!(vistas, 5, "seis ao todo, com a atual");
    h.get_by_label("Ver a sala s1");
    clicar(&mut h, "Entrar na sala s0");
    assert_eq!(entrou(&rx).unwrap().nome, "s0");
    clicar(&mut h, "Desconectar");
    assert_eq!(h.state().cfg.salas.len(), 9);
    assert!(matches!(rx.try_recv(), Ok(Evento::SairDaSala)) && h.state().pagina == Pagina::Salas);
}

#[test]
fn nome_se_muda_no_perfil_e_a_sala_so_ouve_no_fim() {
    let (a, rx) = app(Painel::default());
    let mut h = janela([1120.0, 720.0], a);
    h.get_by_label("Seu perfil: Escolha seu nome");
    clicar(&mut h, PERFIL);
    let campo = |h: &Harness<'static, App>| h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Seu nome").rect().center();
    let onde = campo(&h);
    h.hover_at(onde);
    h.drag_at(onde);
    h.drop_at(onde);
    h.run_steps(2);
    h.event(egui::Event::Text("Bia".into()));
    h.run_steps(2);
    assert!(h.state().cfg.nome.contains("Bia") && rx.try_recv().is_err());
    clicar(&mut h, "Pronto");
    let nome = h.state().cfg.nome.clone();
    assert!(matches!(rx.try_recv(), Ok(Evento::Nome(n)) if n == nome));
    assert!(rx.try_recv().is_err());
}

#[test]
fn painel_de_baixo_tem_transmitir_parar_sair_e_ajustes() {
    for (tam, p) in [(1120.0, Painel::default()), (420.0, Painel::default()), (1120.0, transmitindo()), (420.0, transmitindo())] {
        let no_ar = p.no_ar.is_some();
        let (a, rx) = app(p);
        let mut h = janela([tam, 480.0], a);
        let sair = if no_ar { "Desconectar e parar de transmitir" } else { "Desconectar" };
        let mut antes: Vec<egui::Rect> = vec![];
        for nome in [if no_ar { "Parar" } else { "Transmitir" }, "Convidar", sair, PERFIL, "Ajustes"] {
            let r = h.get_by_role_and_label(Button, nome).rect();
            assert!(r.left() >= 0.0 && r.right() <= if tam > 860.0 { 260.0 } else { 68.0 } && r.top() > 150.0 && r.bottom() <= 480.0, "{nome} em {tam}: {r:?}");
            assert!(antes.iter().all(|a| !a.shrink(0.5).intersects(r)), "{nome} por cima de outro em {tam}");
            antes.push(r);
        }
        clicar(&mut h, "Ajustes");
        assert_eq!(h.state().pagina, Pagina::Ajustes);
        if no_ar {
            clicar(&mut h, "Parar");
            assert!(matches!(rx.try_recv(), Ok(Evento::Parar)));
        }
        clicar(&mut h, sair);
        assert!(matches!(rx.try_recv(), Ok(Evento::SairDaSala)));
    }
}

#[test]
fn espera_pelo_jogo_minimizado_se_cancela() {
    let jogo = Janela { id: "1".into(), app: "VALORANT".into(), ..Default::default() };
    let (a, rx) = app(Painel { esperando: Some(jogo), sinal_ok: true, ..Default::default() });
    let mut h = janela([1120.0, 720.0], a);
    h.get_by_label("Agora volte para VALORANT");
    clicar(&mut h, "Cancelar");
    assert!(rx.try_iter().any(|e| matches!(e, Evento::Desistir)));
}

#[test]
fn quem_transmite_liga_e_desliga_a_propria_imagem() {
    let no_ar = Painel { no_ar: Some(Janela { id: "1".into(), app: "Jogo".into(), ..Default::default() }), sinal_ok: true, ..Default::default() };
    let (mut a, rx) = app(no_ar.clone());
    a.pagina = Pagina::Ajustes;
    let mut h = janela([1120.0, 720.0], a);
    clicar(&mut h, "Ver a minha transmissão");
    assert!(matches!(rx.try_recv(), Ok(Evento::VerMinha(true))) && h.state().pagina == Pagina::Sala);
    h.state().painel.lock().unwrap().minha = Some(fonte(MINHA, "Você", true));
    h.run_steps(4);
    clicar(&mut h, "Parar de ver");
    assert!(matches!(rx.try_recv(), Ok(Evento::VerMinha(false))));
    assert!(h.query_by_label("Silenciar").is_none(), "a própria transmissão não tem som para regular");
}

fn oferta() -> crate::mesa::Oferta {
    use crate::mesa::{Aparelho, Oferta, Programa};
    let a = |i: &str, n: &str| Aparelho { id: i.into(), nome: n.into() };
    Oferta {
        programas: vec![Programa { pid: 70, nome: "Discord".into() }, Programa { pid: 71, nome: "Spotify".into() }],
        saidas: vec![a("fone", "Fone USB"), a("caixa", "Caixas de som")],
        microfones: vec![a("voz", "Microfone USB")],
    }
}

fn transmitindo() -> Painel {
    // Sem processo, para a mesa não procurar o som de ninguém no computador.
    Painel { no_ar: Some(Janela { id: "1".into(), app: "Jogo".into(), ..Default::default() }), sinal_ok: true, ..Default::default() }
}

#[test]
fn painel_do_som_escolhe_fontes_e_o_microfone_comeca_desligado() {
    use crate::mesa::Modo;
    let (a, _rx) = app(transmitindo());
    let mut h = janela([1120.0, 900.0], a);
    h.state().consulta.lock().unwrap().oferta = oferta();
    clicar(&mut h, "O que vai no som");
    let radio = egui::accesskit::Role::RadioButton;
    assert!(!h.state().mesa.escolhas().mic_ligado && h.query_by_label("Volume de Microfone").is_none());
    h.get_by_role_and_label(radio, "Escolher programas").click();
    h.run_steps(4);
    h.get_by_role_and_label(CheckBox, "Spotify").click();
    h.run_steps(4);
    let e = h.state().mesa.escolhas();
    assert!(e.modo == Modo::Programas && e.programas.len() == 1 && e.programas[0].pid == 71);
    // O que fecha continua na lista enquanto estiver marcado.
    h.state().consulta.lock().unwrap().oferta.programas.clear();
    h.run_steps(4);
    h.get_by_role_and_label(CheckBox, "Spotify").click();
    h.run_steps(4);
    assert!(h.state().mesa.escolhas().programas.is_empty() && h.query_by_label("Spotify").is_none());
    h.get_by_role_and_label(CheckBox, "Meu microfone").click();
    h.run_steps(4);
    assert!(h.state().mesa.escolhas().mic_ligado);
    h.get_by_label("Volume de Microfone");
    clicar(&mut h, "Fechar");
    assert!(h.query_by_label("Meu microfone").is_none() && h.state().consulta.lock().unwrap().aberto.is_none());
}

#[test]
fn pausa_e_microfone_ficam_na_barra() {
    for tam in [1120.0, 420.0] {
        let (a, rx) = app(transmitindo());
        a.mesa.no_ar(&camera());
        let mut h = janela([tam, 720.0], a);
        assert!(h.query_by_label("Silenciar o microfone").is_none(), "com ele desligado não há o que silenciar");
        h.state().mesa.mudar(|e| (e.mic_ligado, e.microfone) = (true, crate::plataforma::TESTE.into()));
        h.run_steps(4);
        clicar(&mut h, "Silenciar o microfone");
        assert_eq!(h.state().mesa.microfone(), Some(true));
        clicar(&mut h, "Reativar o microfone");
        assert_eq!(h.state().mesa.microfone(), Some(false));
        clicar(&mut h, "Pausar: congela a imagem e corta o som");
        assert!(matches!(rx.try_recv(), Ok(Evento::Pausar(true))));
        h.state().painel.lock().unwrap().pausada = true;
        h.run_steps(4);
        clicar(&mut h, "Retomar a transmissão");
        assert!(matches!(rx.try_recv(), Ok(Evento::Pausar(false))));
        for nome in ["Parar", "O que vai no som", "Câmera no canto", "Convidar"] {
            let r = h.get_by_role_and_label(Button, nome).rect();
            assert!(r.left() >= 0.0 && r.right() <= tam, "{nome} fora da janela de {tam}: {r:?}");
        }
    }
}

#[test]
fn canto_da_camera_se_escolhe_na_miniatura() {
    use crate::canto::Lado;
    gst::init().unwrap();
    let (a, _rx) = app(transmitindo());
    let mut h = janela([1120.0, 720.0], a);
    h.state().consulta.lock().unwrap().cameras = vec![Janela { id: crate::plataforma::CAMERA_DE_TESTE.into(), ..camera() }];
    clicar(&mut h, "Câmera no canto");
    h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "Em cima, à esquerda").click();
    h.run_steps(4);
    assert!(h.state().cfg.canto.lado == Lado::CimaEsquerda && h.state().mesa.canto.lugar().lado == Lado::CimaEsquerda);
    assert!(!h.state().mesa.canto.ligado(), "escolher o canto não liga a câmera");
    h.get_by_role_and_label(CheckBox, "Mostrar a minha câmera").click();
    h.run_steps(4);
    assert!(h.state().mesa.canto.ligado());
    h.get_by_role_and_label(CheckBox, "Mostrar a minha câmera").click();
    h.run_steps(4);
    assert!(!h.state().mesa.canto.ligado());
}

#[test]
fn clipe_se_salva_ao_transmitir_e_diz_onde_foi_parar() {
    let (a, rx) = app(transmitindo());
    let mut h = janela([1120.0, 720.0], a);
    clicar(&mut h, "Clipar últimos 30 segundos");
    assert!(matches!(rx.try_recv(), Ok(Evento::Clipe(None))));
    let por = |h: &mut Harness<'static, App>, salvo| {
        h.state().painel.lock().unwrap().clipe = Some(crate::sala::Clipe { quando: Instant::now(), salvo });
        h.run_steps(4);
    };
    por(&mut h, Ok("/x/clipe.mp4".into()));
    h.get_by_label("Clipe salvo. Abrir a pasta");
    por(&mut h, Err("disco cheio".into()));
    h.get_by_label("Clipe não salvo: disco cheio");
    h.state_mut().cfg.clipes = false;
    h.run_steps(4);
    assert!(h.query_by_role_and_label(Button, "Clipar últimos 30 segundos").is_none());
}

#[test]
fn atalho_se_troca_apertando_as_teclas() {
    use crate::atalhos::Acao;
    let (mut a, _rx) = app(Painel::default());
    (a.pagina, a.cfg.atalhos) = (Pagina::Ajustes, true);
    let mut h = janela([1120.0, 1900.0], a);
    let apertar = |h: &mut Harness<'static, App>, m, k| {
        h.key_press_modifiers(m, k);
        h.run_steps(4);
    };
    let atual = |h: &Harness<'static, App>| h.state().cfg.teclas[&Acao::Pausar].texto();
    clicar(&mut h, "Pausar ou retomar: Ctrl+Shift+F10");
    apertar(&mut h, egui::Modifiers::NONE, egui::Key::K);
    apertar(&mut h, egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::F9);
    assert!(h.state().gravando_tecla.is_some() && atual(&h) == "Ctrl+Shift+F10", "letra sozinha e tecla de outra ação não servem");
    apertar(&mut h, egui::Modifiers::ALT, egui::Key::P);
    assert!(h.state().gravando_tecla.is_none() && atual(&h) == "Alt+P");
    clicar(&mut h, "Pausar ou retomar: Alt+P");
    apertar(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
    assert!(h.state().gravando_tecla.is_none() && atual(&h) == "Alt+P");
}

#[test]
fn clipe_do_que_se_assiste_fica_no_video() {
    let (a, rx) = app(Painel { transmissoes: vec![Transmissao { ligada: true, ..fonte("Bia", "Bia", true) }], ..Default::default() });
    let mut h = janela([1120.0, 720.0], a);
    assert!(h.query_by_role_and_label(Button, "Clipar últimos 30 segundos").is_none(), "o do painel é da própria transmissão");
    h.hover_at(egui::pos2(700.0, 300.0));
    h.run_steps(4);
    clicar(&mut h, "Clipar últimos 30 segundos");
    assert!(rx.try_iter().any(|e| matches!(e, Evento::ClipeDe(id) if id == "Bia")));
}

fn camera() -> Janela {
    Janela { id: "camera:/dev/video0".into(), titulo: "Webcam HD".into(), app: "Câmera".into(), pid: 0 }
}

#[test]
fn camera_aparece_mesmo_sem_janelas_e_so_vai_ao_ar_ao_confirmar() {
    let (a, rx) = app(Painel::default());
    let mut h = janela([1120.0, 720.0], a);
    clicar(&mut h, "Transmitir");
    {
        let mut v = h.state().vitrine.lock().unwrap();
        (v.janelas, v.cameras) = (Some(Err("sem sessão".into())), vec![camera()]);
    }
    h.run_steps(4);
    clicar(&mut h, "Câmeras (1)");
    clicar(&mut h, "Webcam HD");
    assert!(rx.try_recv().is_err());
    // Há outro "Transmitir" na barra, atrás do seletor.
    h.get_all_by_role_and_label(Button, "Transmitir").last().unwrap().click();
    h.run_steps(4);
    assert!(matches!(rx.try_recv(), Ok(Evento::Transmitir(j, _)) if j == camera()));
}

#[test]
fn quem_esta_ao_vivo_aparece_na_lateral_e_abre_com_um_clique() {
    let p = |id: &str, nome: &str| Pessoa { id: id.into(), nome: nome.into(), ..Default::default() };
    let painel = Painel { sinal_ok: true, pessoas: vec![p("a", "Ana"), p("b", "Bia")], transmissoes: vec![fonte("b", "Bia", false), fonte("c", "Caio", true), fonte("d", "Duda", true)], ..Default::default() };
    let nomes: Vec<String> = na_sala(&painel).into_iter().map(|x| x.nome).collect();
    assert_eq!(nomes, ["Bia", "Caio", "Duda", "Ana"]);
    for tam in [1120.0, 480.0] {
        let (mut a, rx) = app(painel.clone());
        a.pagina = Pagina::Ajustes;
        let mut h = janela([tam, 720.0], a);
        assert!(h.query_by_label("Assistir Ana").is_none());
        clicar(&mut h, "Assistir Bia, ao vivo: Elden Ring");
        assert!(matches!(rx.try_recv(), Ok(Evento::Assistir(i, true)) if i == "b"));
        assert_eq!((h.state().pagina, &h.state().ampliada), (Pagina::Sala, &None));
        clicar(&mut h, "Mostrar Caio, ao vivo: Elden Ring");
        assert!(rx.try_recv().is_err() && h.state().ampliada.as_deref() == Some("c"));
    }
}

fn botao_direito(h: &mut Harness<'static, App>, onde: egui::Pos2) {
    h.hover_at(onde);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: onde, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() });
        h.run_steps(1);
    }
    h.run_steps(3);
}

fn opcao(h: &mut Harness<'static, App>, nome: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::MenuItem, nome).click();
    h.run_steps(4);
}

fn avatar(cor: [u8; 3]) -> Arc<Retrato> {
    Arc::new(crate::retrato::de_teste(cor))
}

/// Bia e Caio transmitem; todos menos Edu assistem a Bia.
fn com_plateia() -> Painel {
    let (bia, duda) = (avatar([40, 120, 90]), avatar([150, 70, 40]));
    let p = |id: &str, av: &str, cor, vendo: &[&str]| Pessoa { id: id.into(), nome: id.into(), rosto: crate::retrato::Rosto { avatar: av.into(), cor }, vendo: vendo.iter().map(|x| x.to_string()).collect(), ..Default::default() };
    let pessoas = vec![p("Ana", "", Some([0xff, 0xa0, 0x5c]), &["Bia"]), p("Bia", &bia.hash, Some([0x7f, 0xd8, 0x8a]), &[]), p("Caio", "", None, &["Bia"]), p("Duda", &duda.hash, Some([0x20, 0x20, 0xa0]), &["Bia", "Caio"]), p("Edu", "", None, &[])];
    let t = |id: &str, vendo| Transmissao { ligada: vendo, rosto: pessoas.iter().find(|x| x.nome == id).unwrap().rosto.clone(), ..fonte(id, id, vendo) };
    Painel { sinal_ok: true, sala: na_do_amigo(), transmissoes: vec![t("Bia", true), t("Caio", false)], avatares: [bia, duda].map(|a| (a.hash.clone(), a)).into(), pessoas, ..Default::default() }
}

#[test]
fn se_ve_quem_assiste_a_cada_transmissao() {
    let (a, _rx) = app(com_plateia());
    let mut h = janela([1120.0, 720.0], a);
    assert_eq!(h.query_all_by_label("Assistindo: Ana, Caio, Duda e você").count(), 1, "na lateral, sem mexer no vídeo");
    h.hover_at(egui::pos2(700.0, 300.0));
    h.run_steps(4);
    assert_eq!(h.query_all_by_label("Assistindo: Ana, Caio, Duda e você").count(), 2, "na lateral e nos controles");
    assert_eq!(h.query_all_by_label("Assistindo: Duda").count(), 2, "na lateral e na tira de baixo");
    h.state().painel.lock().unwrap().transmissoes.iter_mut().for_each(|t| t.vendo = false);
    h.run_steps(4);
    assert_eq!(h.query_all_by_label("Assistindo: Ana, Caio e Duda").count(), 2, "na lateral e no cartão");
    // Quem transmite vê a própria plateia na barra.
    let (a, _rx) = app(Painel { pessoas: vec![Pessoa { assistindo: true, id: "x".into(), nome: "Leo".into(), ..Default::default() }], ..transmitindo() });
    let h = janela([1120.0, 720.0], a);
    assert!(h.query_all_by_label("Assistindo: Leo").count() >= 1);
}

#[test]
fn botao_direito_numa_transmissao() {
    let (a, rx) = app(com_plateia());
    let mut h = janela([1120.0, 720.0], a);
    let video = egui::pos2(700.0, 300.0);
    botao_direito(&mut h, video);
    opcao(&mut h, "Silenciar");
    assert!(rx.try_iter().any(|e| matches!(e, Evento::Mudo(i, true) if i == "Bia")));
    assert!(h.query_by_role_and_label(egui::accesskit::Role::MenuItem, "Silenciar").is_none(), "escolher fecha o menu");
    botao_direito(&mut h, video);
    opcao(&mut h, "Parar de ver");
    assert!(rx.try_iter().any(|e| matches!(e, Evento::Assistir(i, false) if i == "Bia")));
    let lateral = h.get_by_label("Assistir Caio, ao vivo: Elden Ring").rect().left_center() + vec2(60.0, 0.0);
    botao_direito(&mut h, lateral);
    assert!(rx.try_recv().is_err(), "abrir o menu não assiste");
    opcao(&mut h, "Assistir");
    assert!(rx.try_iter().any(|e| matches!(e, Evento::Assistir(i, true) if i == "Caio")));
    // Os cartões, com nenhuma aberta.
    h.state().painel.lock().unwrap().transmissoes.iter_mut().for_each(|t| t.vendo = false);
    h.run_steps(4);
    let cartao = h.get_all_by_role_and_label(Button, "Assistir").last().unwrap().rect().left_top() + vec2(90.0, -30.0);
    botao_direito(&mut h, cartao);
    opcao(&mut h, "Assistir");
    assert!(rx.try_iter().any(|e| matches!(e, Evento::Assistir(i, true) if i == "Caio")));
}

#[test]
fn botao_direito_numa_sala() {
    let (mut a, rx) = app(Painel::default());
    let s = a.cfg.criar_sala("Filmes", "abacate");
    a.pagina = Pagina::Ajustes;
    let mut h = janela([1120.0, 900.0], a);
    let na_lateral = h.get_by_label("Entrar na sala Filmes").rect().center();
    botao_direito(&mut h, na_lateral);
    h.get_by_role_and_label(egui::accesskit::Role::MenuItem, "Copiar só o código").click();
    let mut copiou = false;
    for _ in 0..4 {
        h.step();
        copiou |= h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(t) if *t == s));
    }
    assert!(copiou && rx.try_recv().is_err());
    botao_direito(&mut h, na_lateral);
    opcao(&mut h, "Mudar nome ou senha");
    assert!(h.state().pagina == Pagina::Salas && h.state().edicao.as_ref().is_some_and(|e| e.certeza.is_none() && e.senha == "abacate"));
    // Na página, sobre o nome; apagar ainda pede confirmação.
    let onde = h.get_all_by_label("Filmes").map(|n| n.rect()).max_by(|a, b| a.left().total_cmp(&b.left())).unwrap().center();
    botao_direito(&mut h, onde);
    opcao(&mut h, "Apagar a sala…");
    assert_eq!(h.state().cfg.salas.len(), 1);
    clicar(&mut h, "Apagar para sempre");
    assert!(h.state().cfg.salas.is_empty());
}

#[test]
fn foto_se_recorta_e_vai_para_a_sala_com_a_cor() {
    for tam in [1120.0, 420.0] {
        let (mut a, rx) = app(Painel::default());
        (a.cfg.nome, a.nome_avisado) = ("Ana".into(), "Ana".into());
        let mut h = janela([tam, 760.0], a);
        clicar(&mut h, PERFIL);
        // Vermelha à esquerda e azul à direita.
        let foto = image::RgbImage::from_fn(800, 400, |x, _| image::Rgb(if x < 400 { [220, 20, 20] } else { [20, 20, 220] }));
        let ctx = h.ctx.clone();
        h.state_mut().perfil.as_mut().unwrap().recortar(&ctx, foto.into());
        h.run_steps(4);
        // O quadrado começa no meio; arrasta-se até a ponta direita.
        let meio = h.get_by_label("Tamanho do recorte").rect().center() - vec2(0.0, 200.0);
        arrastar(&mut h, meio, meio + vec2(300.0, 0.0));
        clicar(&mut h, "Usar esta foto");
        let Ok(Evento::Rosto(Some(r), None)) = rx.try_recv() else { panic!() };
        assert!(r.rgb.chunks(3).all(|p| p[2] > 190 && p[0] < 60), "só a metade azul");
        assert_eq!(h.state().cfg.avatar, r.em_base64());
        h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "Verde").click();
        h.run_steps(4);
        assert!(matches!(rx.try_recv(), Ok(Evento::Rosto(Some(_), Some([0x7f, 0xd8, 0x8a])))));
        clicar(&mut h, "Outra cor");
        let barra = h.get_by_role_and_label(egui::accesskit::Role::Slider, "Tom").rect();
        // Arrastar passa por muitas cores; a sala só sabe da última.
        arrastar(&mut h, barra.left_center() + vec2(9.0, 0.0), barra.center());
        let cores: Vec<_> = rx.try_iter().filter_map(|e| if let Evento::Rosto(_, c) = e { c } else { None }).collect();
        assert!(cores.len() == 1 && cores[0][1] > 240 && cores[0][2] > 240, "{cores:?}");
        clicar(&mut h, "Tirar a foto");
        assert!(matches!(rx.try_recv(), Ok(Evento::Rosto(None, Some(_)))) && h.state().cfg.avatar.is_empty());
        clicar(&mut h, "Pronto");
        assert!(h.state().perfil.is_none() && rx.try_recv().is_err());
    }
}

#[test]
fn versao_nova_flutua_no_topo_sem_empurrar_nada() {
    let nome = "Atualização disponível, clique para reiniciar";
    let (mut a, _rx) = app(transmitindo());
    a.pagina = Pagina::Ajustes;
    let mut h = janela([1120.0, 720.0], a);
    let titulo = |h: &Harness<'static, App>| h.get_all_by_label("Ajustes").map(|n| n.rect()).max_by(|a, b| a.left().total_cmp(&b.left())).unwrap();
    let antes = titulo(&h);
    *h.state().atualizacao.lock().unwrap() = Estado::Pronta("9.0.0".into());
    h.run_steps(4);
    assert_eq!(titulo(&h), antes);
    assert_eq!(h.get_by_label(nome).rect().top(), 0.0);
    // Com gente assistindo, um clique só não derruba a transmissão.
    clicar(&mut h, nome);
    assert!(!h.state().reabrir.load(Ordering::Relaxed));
    clicar(&mut h, "Clique de novo para reiniciar");
    assert!(h.state().reabrir.load(Ordering::Relaxed));
    clicar(&mut h, "Agora não. Entra quando você fechar o app");
    assert!(h.query_by_label(nome).is_none() && h.query_by_label("Clique de novo para reiniciar").is_none());
    *h.state().atualizacao.lock().unwrap() = Estado::Pronta("9.0.1".into());
    h.run_steps(4);
    clicar(&mut h, "Clique de novo para reiniciar");
}

fn insistindo() -> Painel {
    let problema = Some("a rede de um de vocês bloqueou a conexão direta".into());
    Painel { sinal_ok: true, transmissoes: vec![Transmissao { tentativa: 3, problema, ..fonte("b", "Bia", true) }], ..Default::default() }
}

#[test]
fn conexao_que_insiste_se_cancela() {
    for tam in [[1120.0, 720.0], [520.0, 760.0]] {
        let (a, rx) = app(insistindo());
        let mut h = janela(tam, a);
        clicar(&mut h, "Cancelar");
        assert!(rx.try_iter().any(|e| matches!(e, Evento::Assistir(i, false) if i == "b")));
    }
}

fn arrastar(h: &mut Harness<'static, App>, de: egui::Pos2, ate: egui::Pos2) {
    h.hover_at(de);
    h.run_steps(1);
    h.drag_at(de);
    h.run_steps(1);
    for t in [0.3, 0.7, 1.0] {
        h.hover_at(de + (ate - de) * t);
        h.run_steps(1);
    }
    h.drop_at(ate);
    h.run_steps(2);
}

#[test]
fn arranjos_de_tela_se_escolhem_e_se_mexem() {
    let ligada = |id: &str, quem: &str| Transmissao { ligada: true, ..fonte(id, quem, true) };
    let painel = Painel { sinal_ok: true, transmissoes: vec![ligada("a", "Ana"), ligada("b", "Bia")], ..Default::default() };
    let (a, _rx) = app(painel);
    let mut h = janela([1120.0, 720.0], a);
    clicar(&mut h, "Mostrar a latência");
    assert!(h.state().cfg.latencia);
    clicar(&mut h, "Destaque: uma grande, clique em outra para trocar");
    clicar(&mut h, "Destacar Bia");
    assert_eq!((h.state().cfg.modo, h.state().grande.as_deref()), (Modo::Destaque, Some("b")));
    clicar(&mut h, "Destacar Ana");
    clicar(&mut h, "Livre: arraste os vídeos e as divisórias");
    // O palco fica à direita da lateral; a barra só existe com algo no ar.
    let area = Rect::from_min_max(egui::pos2(252.0, 0.0), egui::pos2(1120.0, 720.0));
    let v = [("a", "Ana"), ("b", "Bia")];
    let lugar = |h: &Harness<'static, App>, id: &str| h.state().cfg.livre.dividir(&v, area).0.into_iter().find(|x| x.0 == id).unwrap().1;
    let (x, y) = (lugar(&h, "a"), lugar(&h, "b"));
    arrastar(&mut h, x.center(), y.center());
    assert_eq!((lugar(&h, "a"), lugar(&h, "b")), (y, x));
    let corte = h.state().cfg.livre.dividir(&v, area).1.remove(0);
    let para = if corte.lado_a_lado { vec2(150.0, 0.0) } else { vec2(0.0, 150.0) };
    arrastar(&mut h, corte.onde.center(), corte.onde.center() + para);
    assert!(lugar(&h, "b").area() > x.area() * 1.3);
}

fn rodar_a_roda(h: &mut Harness<'static, App>, em: egui::Pos2, quanto: f32) {
    h.hover_at(em);
    h.run_steps(1);
    h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, quanto), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: Default::default() });
    // Ela chega aos poucos.
    h.run_steps(30);
}

#[test]
fn zoom_pela_roda_arrasta_e_se_tira() {
    let t = |id: &str, quem: &str| Transmissao { ligada: true, rabiscavel: true, ..fonte(id, quem, true) };
    let ana = t("a", "Ana");
    let (mut a, rx) = app(Painel { sinal_ok: true, sala: na_do_amigo(), transmissoes: vec![ana.clone(), t("b", "Bia")], ..Default::default() });
    a.cfg.modo = Modo::Livre;
    let mut h = janela([1120.0, 720.0], a);
    // Ao lado da lateral, e dentro da margem da janela de teste.
    let area = Rect::from_min_max(egui::pos2(260.0, 8.0), egui::pos2(1112.0, 712.0));
    let v = [("a", "Ana"), ("b", "Bia")];
    let lugar = |h: &Harness<'static, App>| h.state().cfg.livre.dividir(&v, area).0.into_iter().find(|x| x.0 == "a").unwrap().1;
    let r = lugar(&h);
    let onde = |h: &Harness<'static, App>| h.state().zooms["a"].lugar(r, r);
    rodar_a_roda(&mut h, r.center(), 320.0);
    let z = h.state().zooms["a"];
    assert!(z.vezes > 2.0 && h.state().zooms.len() == 1, "{z:?}");
    // Aproximada, arrastar passeia pela imagem, mesmo no arranjo livre.
    let antes = onde(&h);
    arrastar(&mut h, r.center(), r.center() + vec2(60.0, 0.0));
    assert!((onde(&h).left() - antes.left() - 60.0).abs() < 1.0, "{antes:?} {:?}", onde(&h));
    assert_eq!(lugar(&h), r, "ela não troca de lugar");
    // O rabisco cai no ponto da imagem que está sob a caneta.
    h.state_mut().pegar_a_caneta(&ana);
    h.run_steps(2);
    while rx.try_recv().is_ok() {}
    let (de, img) = (r.center(), onde(&h));
    arrastar(&mut h, de, de + vec2(40.0, 10.0));
    let x = rx.try_iter().find_map(|e| match e { Evento::Pedir(_, v) => Some(v["x"].clone()), _ => None }).unwrap();
    let certo = (de - img.min) / img.size() * 10000.0;
    assert!((x[0].as_f64().unwrap() as f32 - certo.x).abs() < 60.0 && (x[1].as_f64().unwrap() as f32 - certo.y).abs() < 60.0, "{x} {certo:?}");
    assert_eq!(onde(&h), img, "com a caneta, arrastar não passeia");
    clicar(&mut h, "Pronto");
    h.hover_at(r.center());
    h.run_steps(2);
    let placa = format!("{:.0}%", z.vezes * 100.0);
    clicar(&mut h, &placa);
    assert!(h.state().zooms.is_empty());
    // Pelo botão direito também; quem sai da sala não deixa o zoom para trás.
    botao_direito(&mut h, r.center());
    opcao(&mut h, "Aproximar (roda do mouse)");
    assert_eq!(h.state().zooms["a"].vezes, zoom::PASSO);
    h.state().painel.lock().unwrap().transmissoes.remove(0);
    h.run_steps(2);
    assert!(h.state().zooms.is_empty());
}

#[test]
fn som_de_uma_aba_so_se_oferece_em_navegador() {
    let (a, _rx) = app(Painel { sinal_ok: true, ..Default::default() });
    let mut h = janela([1120.0, 720.0], a);
    let p = h.state().painel.lock().unwrap().clone();
    h.state_mut().abrir_seletor(&p);
    let mut escolher = |app: &str| {
        h.state_mut().escolhida = Some(Janela { id: "2".into(), app: app.into(), ..Default::default() });
        h.run_steps(3);
        h.query_all_by_label("Só o som de uma aba").count()
    };
    assert_eq!(escolher("ELDEN RING"), 0);
    assert_eq!(escolher("firefox"), 0);
    assert!(escolher("Google Chrome") > 0);
}

#[test]
fn link_errado_explica_e_nao_sai_da_pagina() {
    let (mut a, rx) = app(Painel::default());
    (a.convidado, a.pagina) = ("https://exemplo.com".into(), Pagina::Salas);
    let mut h = janela([1120.0, 720.0], a);
    clicar(&mut h, "Entrar");
    assert!(rx.try_recv().is_err() && h.state().link_ruim && h.state().pagina == Pagina::Salas);
    assert!(h.state().cfg.salas.is_empty());
}

#[test]
fn sala_de_amigo_ganha_os_nomes_e_nao_se_repete() {
    let (mut a, rx) = app(Painel { transmissoes: vec![fonte("a", "Bia", false)], sala: na_do_amigo(), ..Default::default() });
    a.entrar_em(LINK, None);
    a.entrar_em(&format!("cyberstand://sala/{SALA}"), None);
    let mut p = a.painel.lock().unwrap().clone();
    a.lembrar(&p);
    assert_eq!((a.cfg.salas.len(), a.cfg.salas[0].titulo().as_str()), (1, "Bia"));
    p.transmissoes.clear();
    a.lembrar(&p);
    assert_eq!(a.cfg.salas[0].nomes, ["Bia"], "quem sai não apaga o nome da sala");
    p.sala.as_mut().unwrap().nome = "Jogatina".into();
    a.lembrar(&p);
    assert_eq!(a.cfg.salas[0].titulo(), "Jogatina");
    while rx.try_recv().is_ok() {}
    a.painel.lock().unwrap().sala = None;
    a.pagina = Pagina::Salas;
    let mut h = janela([1120.0, 720.0], a);
    clicar(&mut h, "Entrar em Jogatina");
    assert!(entrou(&rx).is_some());
    clicar(&mut h, "Salas");
    clicar(&mut h, "Sair da sala Jogatina");
    clicar(&mut h, "Cancelar");
    assert_eq!(h.state().cfg.salas.len(), 1);
    clicar(&mut h, "Sair da sala Jogatina");
    clicar(&mut h, "Sair da sala");
    assert!(h.state().cfg.salas.is_empty());
}

#[test]
fn cada_transmissao_tem_os_proprios_controles() {
    let (a, rx) = app(Painel { transmissoes: vec![fonte("a", "Bia", true), fonte("b", "Caio", false)], ..Default::default() });
    let mut h = janela([1360.0, 900.0], a);
    clicar(&mut h, "Assistir");
    assert!(matches!(rx.try_recv(), Ok(Evento::Assistir(id, true)) if id == "b"));
    clicar(&mut h, "Silenciar");
    assert!(matches!(rx.try_recv(), Ok(Evento::Mudo(id, true)) if id == "a"));
    clicar(&mut h, "Parar de ver");
    assert!(matches!(rx.try_recv(), Ok(Evento::Assistir(id, false)) if id == "a"));
}

/// Só a janela separada de `id`.
fn janela_solta(a: App, tam: [f32; 2], id: &'static str) -> Harness<'static, App> {
    let mut vestida = false;
    let mut h = Harness::builder().with_size(tam).build_ui_state(
        move |ui, a: &mut App| {
            if std::mem::replace(&mut vestida, true) {
                a.desenhar_solta(ui, id);
            } else {
                vestir(ui.ctx());
            }
        },
        a,
    );
    h.run_steps(4);
    h
}

fn duas_abertas() -> Painel {
    let ligada = |id: &str, quem: &str| Transmissao { ligada: true, rabiscavel: true, ..fonte(id, quem, true) };
    Painel { transmissoes: vec![ligada("a", "Ana"), ligada("b", "Bia")], ..Default::default() }
}

#[test]
fn janela_separada_so_quando_a_pessoa_pede() {
    let (a, rx) = app(duas_abertas());
    let mut h = janela([1120.0, 720.0], a);
    assert!(h.state().soltas_abertas().is_empty(), "sem pedir, tudo fica numa janela só");
    let (esquerda, direita) = (egui::pos2(450.0, 300.0), egui::pos2(900.0, 300.0));
    let lado_a_lado = h.state().cfg.modo == Modo::Grade;
    assert!(lado_a_lado);
    botao_direito(&mut h, esquerda);
    opcao(&mut h, SOLTAR);
    assert_eq!(h.state().soltas_abertas(), [("a".to_string(), "Ana: Elden Ring - cyberspace.".to_string())]);
    // A outra fica com o espaço todo, e a separada não aparece mais aqui.
    h.hover_at(esquerda);
    h.run_steps(4);
    clicar(&mut h, "Parar de ver");
    assert!(matches!(rx.try_recv(), Ok(Evento::Assistir(id, false)) if id == "b"));
    // Com todas separadas, a página da sala diz onde elas estão.
    h.hover_at(direita);
    h.run_steps(4);
    clicar(&mut h, SOLTAR);
    assert_eq!(h.state().soltas_abertas().len(), 2);
    assert_eq!(h.get_all_by_role_and_label(Button, MOSTRAR_JANELA).count(), 2);
    assert!(h.query_by_role_and_label(Button, "Assistir").is_none());
    let lateral = h.get_by_label("Mostrar Ana, ao vivo: Elden Ring").rect().left_center() + vec2(60.0, 0.0);
    botao_direito(&mut h, lateral);
    let item = egui::accesskit::Role::MenuItem;
    for t in ["Tela cheia", "Aproximar (roda do mouse)", "Rabiscar nesta tela", "Ampliar esta", SOLTAR] {
        assert!(h.query_by_role_and_label(item, t).is_none(), "{t} é coisa da janela em que ela está");
    }
    opcao(&mut h, RECOLHER);
    assert_eq!(h.state().soltas_abertas().len(), 1);
    // Onde o sistema não deixa pôr uma janela na frente, não se oferece isso.
    h.hover_at(direita);
    h.run_steps(4);
    clicar(&mut h, SOLTAR);
    h.state_mut().traz_janela = false;
    h.run_steps(4);
    assert!(h.query_by_role_and_label(Button, MOSTRAR_JANELA).is_none());
    assert_eq!(h.get_all_by_role_and_label(Button, RECOLHER).count(), 2);
    h.get_by_label("Mostrar Ana, ao vivo: Elden Ring").click();
    h.run_steps(4);
    assert_eq!(h.state().soltas_abertas()[0].0, "b", "clicar na pessoa a traz para a principal");
    // Quem para de transmitir leva a janela junto, e ao voltar abre na principal.
    h.state().painel.lock().unwrap().transmissoes[1].vendo = false;
    h.run_steps(2);
    h.state().painel.lock().unwrap().transmissoes[1].vendo = true;
    h.run_steps(2);
    assert!(h.state().soltas_abertas().is_empty() && h.state().quais_soltas.lock().unwrap().is_empty());
    assert!(rx.try_recv().is_err(), "nada disso para ou recomeça a transmissão");
}

#[test]
fn janela_separada_tem_os_proprios_controles() {
    let (mut a, rx) = app(duas_abertas());
    a.pagina = Pagina::Ajustes;
    a.ampliada = Some("b".into());
    a.soltar(&fonte("a", "Ana", true));
    let mut h = janela_solta(a, [960.0, 540.0], "a");
    h.hover_at(egui::pos2(400.0, 200.0));
    h.run_steps(4);
    for t in [SOLTAR, "Só vídeo", "Ampliar esta"] {
        assert!(h.query_by_role_and_label(Button, t).is_none(), "{t}");
    }
    clicar(&mut h, "Silenciar");
    assert!(matches!(rx.try_recv(), Ok(Evento::Mudo(id, true)) if id == "a"));
    // Tela cheia, caneta e zoom são desta janela; a principal segue como estava.
    h.key_press(egui::Key::F11);
    h.run_steps(4);
    assert!(h.query_by_role_and_label(Button, "Tela cheia (F11 ou dois cliques)").is_some());
    botao_direito(&mut h, egui::pos2(400.0, 200.0));
    opcao(&mut h, "Sair da tela cheia");
    botao_direito(&mut h, egui::pos2(400.0, 200.0));
    opcao(&mut h, "Aproximar (roda do mouse)");
    assert!(h.state().zooms["a"].vezes > 1.0);
    clicar(&mut h, "Rabiscar nesta tela");
    assert_eq!(h.state().caneta.em.as_deref(), Some("a"));
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(h.state().caneta.em.is_none());
    let s = h.state();
    assert!(!s.tela_cheia && !s.na_solta && s.pagina == Pagina::Ajustes && s.ampliada.as_deref() == Some("b") && s.grande.is_none());
    clicar(&mut h, RECOLHER);
    assert!(h.state().soltas.is_empty() && rx.try_recv().is_err(), "volta à principal sem parar de assistir");
}

#[test]
fn escolhe_a_janela_e_transmite() {
    let (a, rx) = app(Painel::default());
    let vitrine = a.vitrine.clone();
    let mut h = janela([1120.0, 720.0], a);
    assert!(!vitrine.lock().unwrap().aberta, "não fotografa janelas à toa");
    clicar(&mut h, "Transmitir");
    assert!(vitrine.lock().unwrap().aberta);
    clicar(&mut h, "Elden Ring");
    assert!(rx.try_recv().is_err(), "escolher ainda não põe no ar");
    // O da barra fica atrás do seletor.
    h.get_all_by_role_and_label(Button, "Transmitir").last().unwrap().click();
    h.run_steps(4);
    assert!(matches!(rx.try_recv(), Ok(Evento::Transmitir(j, _)) if j.id == "2"));
    assert!(!vitrine.lock().unwrap().aberta && !h.state().escolhendo);
}

#[test]
fn telas_ficam_em_aba_propria_e_fechar_nao_transmite() {
    let (a, rx) = app(Painel::default());
    let mut h = janela([1120.0, 720.0], a);
    clicar(&mut h, "Transmitir");
    assert!(h.query_by_label("Tela DP-2").is_none());
    clicar(&mut h, "Telas (2)");
    assert!(h.query_by_label("Elden Ring").is_none());
    clicar(&mut h, "Tela DP-2");
    clicar(&mut h, "Fechar");
    assert!(rx.try_recv().is_err() && !h.state().vitrine.lock().unwrap().aberta);
}

#[test]
fn botao_copia_o_link() {
    let (a, _rx) = app(Painel::default());
    let link = a.cfg.link(1);
    let mut h = janela([560.0, 720.0], a);
    h.get_by_label("Convidar").click();
    let mut copiou = false;
    for _ in 0..4 {
        h.step();
        copiou |= h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(t) if *t == link));
    }
    assert!(copiou);
}

#[test]
fn discord_so_liga_com_um_clique_e_avisa() {
    let (mut a, _rx) = app(Painel::default());
    assert!(!a.cfg.discord && !escolha_do_discord(&a.cfg, 1).mostrar);
    a.pagina = Pagina::Ajustes;
    let mut h = janela([1120.0, 2400.0], a);
    h.get_by_role_and_label(CheckBox, "Mostrar minha atividade no Discord").click();
    h.run_steps(4);
    let e = h.state().no_discord.lock().unwrap().clone();
    assert!(e.mostrar && e.link.is_some());
    h.get_by_role_and_label(CheckBox, "Botão para entrar na minha sala").click();
    h.run_steps(4);
    assert!(h.state().no_discord.lock().unwrap().link.is_none());
}

#[test]
fn convite_entra_direto_mas_pergunta_a_quem_transmite() {
    let abrir = |p: Painel| {
        let (mut a, rx) = app(p);
        let (tx, convites) = std::sync::mpsc::channel();
        a.convites = convites;
        tx.send(LINK.to_string()).unwrap();
        (janela([560.0, 900.0], a), rx)
    };
    let (_h, rx) = abrir(Painel::default());
    assert!(entrou(&rx).is_some_and(|d| d.segredo == SALA));
    let (mut h, rx) = abrir(Painel { no_ar: Some(Janela::de_teste()), ..Default::default() });
    assert!(rx.try_recv().is_err(), "não troca de sala sem perguntar");
    clicar(&mut h, "Trocar de sala");
    assert!(entrou(&rx).is_some_and(|d| d.segredo == SALA));
}

/// Desenho qualquer no lugar das janelas de verdade.
fn foto(ctx: &egui::Context, l: usize, a: usize, n: usize) -> egui::TextureHandle {
    let cor = [[70, 110, 90], [150, 90, 50], [60, 80, 150], [120, 120, 130], [30, 30, 40], [90, 50, 110]][n % 6];
    let px = (0..l * a).map(|i| {
        let (x, y) = (i % l, i / l);
        let k = if (x / 40 + y / 40) % 2 == 0 { 1.0 } else { 0.8 } * (0.5 + y as f32 / a as f32 / 2.0);
        Color32::from_rgb((cor[0] as f32 * k) as u8, (cor[1] as f32 * k) as u8, (cor[2] as f32 * k) as u8)
    });
    ctx.load_texture("t", egui::ColorImage::new([l, a], px.collect()), egui::TextureOptions::LINEAR)
}

#[test]
fn qualidade_leve_se_oferece_nos_ajustes_e_se_pede_assistindo() {
    let (mut a, rx) = app(Painel::default());
    assert!(!a.cfg.leve, "desligada por padrão");
    a.pagina = Pagina::Ajustes;
    let mut h = janela([1120.0, 1900.0], a);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Oferecer uma segunda qualidade, mais leve").click();
    h.run_steps(4);
    assert!(h.state().cfg.leve && matches!(rx.try_iter().last(), Some(Evento::OferecerLeve(true))));

    let t = |tem_leve, leve| Transmissao { ligada: true, tem_leve, leve, ..fonte("Bia", "Bia", true) };
    for (tem, leve, nome) in [(false, false, None), (true, false, Some("Pedir a imagem mais leve")), (true, true, Some("Voltar à imagem normal"))] {
        let (a, rx) = app(Painel { sala: na_do_amigo(), transmissoes: vec![t(tem, leve)], ..Default::default() });
        let mut h = janela([1120.0, 720.0], a);
        h.hover_at(egui::pos2(700.0, 300.0));
        h.run_steps(3);
        let Some(nome) = nome else {
            assert!(h.query_by_label("Pedir a imagem mais leve").is_none());
            continue;
        };
        clicar(&mut h, nome);
        assert!(rx.try_iter().any(|e| matches!(e, Evento::PedirLeve(id, sim) if id == "Bia" && sim != leve)));
    }
}

#[test]
fn caneta_so_com_permissao_e_cada_um_apaga_os_seus() {
    let t = |rabiscavel| Transmissao { ligada: true, rabiscavel, ..fonte("Bia", "Bia", true) };
    let (a, rx) = app(Painel { sala: na_do_amigo(), transmissoes: vec![t(false)], ..Default::default() });
    let mut h = janela([1120.0, 720.0], a);
    let mudar = |h: &mut Harness<'static, App>, t: Transmissao| {
        h.state().painel.lock().unwrap().transmissoes = vec![t];
        h.hover_at(egui::pos2(700.0, 300.0));
        h.run_steps(3);
    };
    mudar(&mut h, t(false));
    assert!(h.query_by_label("Rabiscar nesta tela").is_none());
    let deixa = t(true);
    mudar(&mut h, deixa.clone());
    clicar(&mut h, "Rabiscar nesta tela");
    assert!(h.query_by_label("Volume de Bia").is_none(), "o estojo toma o lugar dos controles");
    while rx.try_recv().is_ok() {}
    let pedidos = || rx.try_iter().filter_map(|e| match e { Evento::Pedir(a, v) => Some((a, v)), _ => None }).collect::<Vec<_>>();
    arrastar(&mut h, egui::pos2(500.0, 200.0), egui::pos2(800.0, 300.0));
    h.run_steps(2);
    let v = pedidos();
    assert!(!v.is_empty() && v.iter().all(|(a, v)| a == "Bia" && v["t"] == "risco" && v["r"] == 1), "{v:?}");
    let mandados: usize = v.iter().map(|(_, v)| v["x"].as_array().unwrap().len() / 2).sum();
    let meus = |t: &Transmissao| t.riscos.lock().unwrap().riscos.iter().map(|r| (r.quem.clone(), r.pontos().count())).collect::<Vec<_>>();
    assert_eq!(meus(&deixa), [(String::new(), mandados)], "a sala recebe os mesmos pontos que se veem");
    // A borracha passa pelo nosso e pelo de outra pessoa: só o nosso sai.
    deixa.riscos.lock().unwrap().riscar("caio", 1, 0, [0, 255, 0], 90, vec![[0, 0], [9999, 9999]]);
    clicar(&mut h, "Borracha: apaga os seus rabiscos");
    arrastar(&mut h, egui::pos2(500.0, 300.0), egui::pos2(700.0, 200.0));
    assert_eq!(pedidos().iter().map(|(_, v)| v["r"].clone()).collect::<Vec<_>>(), [serde_json::json!([1])]);
    assert_eq!(meus(&deixa).len(), 1);
    clicar(&mut h, "Pronto");
    assert!(h.query_by_label("Rabiscar nesta tela").is_some());
    // Quem transmite desiste no meio: a caneta se guarda sozinha.
    clicar(&mut h, "Rabiscar nesta tela");
    mudar(&mut h, t(false));
    assert!(h.state().caneta.em.is_none());
}

#[test]
fn quem_transmite_deixa_rabiscar_e_limpa() {
    let no_ar = Painel { no_ar: Some(Janela { id: "1".into(), app: "gamescope".into(), ..Default::default() }), ..Default::default() };
    let (a, rx) = app(no_ar);
    assert!(!a.cfg.rabiscos, "desligado por padrão");
    let mut h = janela([1120.0, 720.0], a);
    let ultimo = || rx.try_iter().last();
    clicar(&mut h, "Deixar quem assiste rabiscar na minha tela");
    assert!(matches!(ultimo(), Some(Evento::Rabiscos(Some(5)))));
    assert!(h.query_by_label("Limpar os rabiscos").is_none());
    h.state().painel.lock().unwrap().riscos = crate::riscos::de_teste([255, 0, 0]);
    h.run_steps(3);
    clicar(&mut h, "Limpar os rabiscos");
    assert!(matches!(ultimo(), Some(Evento::LimparRabiscos)));
    clicar(&mut h, "Não deixar mais rabiscarem na minha tela");
    assert!(matches!(ultimo(), Some(Evento::Rabiscos(None))));

    // A mesma escolha está onde se decide o que transmitir, menos nas câmeras.
    let p = h.state().painel.lock().unwrap().clone();
    h.state_mut().abrir_seletor(&p);
    h.run_steps(3);
    h.get_by_role_and_label(CheckBox, "Deixar rabiscarem na minha tela").click();
    h.run_steps(4);
    assert!(matches!(ultimo(), Some(Evento::Rabiscos(Some(5)))));
    h.state_mut().aba = super::seletor::Aba::Cameras;
    h.run_steps(3);
    assert!(h.query_by_label("Deixar rabiscarem na minha tela").is_none());
}

fn elden() -> crate::jogos::Aberto {
    let lado = crate::jogos::LADO as usize;
    let icone: Vec<u8> = (0..lado * lado).flat_map(|i| if (i % lado + i / lado) / 16 % 2 == 0 { [0xc8, 0xa0, 0x50, 255] } else { [0x20, 0x18, 0x10, 255] }).collect();
    crate::jogos::Aberto { id: "1".into(), nome: "ELDEN RING".into(), janela: Janela { id: "2".into(), titulo: "ELDEN RING™".into(), app: "Elden Ring".into(), pid: 1 }, icone: icone.into() }
}

#[test]
fn jogo_aberto_se_transmite_com_um_clique() {
    for tam in [[1120.0, 720.0], [520.0, 480.0]] {
        let (a, rx) = app(Painel::default());
        let mut h = janela(tam, a);
        assert!(h.query_by_label("Transmitir ELDEN RING").is_none());
        *h.state().jogo.lock().unwrap() = Some(elden());
        h.run_steps(4);
        let r = h.get_by_role_and_label(Button, "Transmitir ELDEN RING").rect();
        assert!(r.top() >= 0.0 && r.bottom() < h.get_by_label("Ajustes").rect().top(), "{r:?}");
        clicar(&mut h, "Transmitir ELDEN RING");
        assert!(matches!(rx.try_iter().last(), Some(Evento::Transmitir(j, _)) if j.id == "2"));
        // No ar, ou fora de uma sala, não há o que sugerir.
        h.state().painel.lock().unwrap().no_ar = Some(elden().janela);
        h.run_steps(4);
        assert!(h.query_by_label("Transmitir ELDEN RING").is_none());
        h.state().painel.lock().unwrap().no_ar = None;
        h.run_steps(4);
        assert!(h.query_by_label("Transmitir ELDEN RING").is_some());
        clicar(&mut h, "Agora não. Volta quando você abrir o jogo de novo");
        assert!(rx.try_iter().next().is_none(), "dispensar não transmite");
        assert!(h.query_by_label("Transmitir ELDEN RING").is_none());
        *h.state().jogo.lock().unwrap() = None;
        h.run_steps(4);
        *h.state().jogo.lock().unwrap() = Some(elden());
        h.run_steps(4);
        assert!(h.query_by_label("Transmitir ELDEN RING").is_some(), "aberto de novo, volta");
        h.state_mut().cfg.sugerir_jogo = false;
        h.run_steps(4);
        assert!(h.query_by_label("Transmitir ELDEN RING").is_none());
    }
}

/// Ana e Bia com a versão nova; Edu com uma antiga.
fn conhecidos() -> Painel {
    let p = |id: &str, pessoa: &str, chave: &str| Pessoa { id: id.into(), nome: id.into(), pessoa: pessoa.into(), chave: chave.into(), ..Default::default() };
    Painel { sinal_ok: true, eu: "e".repeat(32), pessoas: vec![p("Ana", &"a".repeat(32), &"a".repeat(32)), p("Bia", &"b".repeat(32), &"b".repeat(32)), p("Edu", "", "c:9")], ..Default::default() }
}

#[test]
fn botao_direito_numa_pessoa() {
    use crate::pessoas::{relacao, Relacao};
    let (a, rx) = app(conhecidos());
    let mut h = janela([1120.0, 720.0], a);
    let onde = |h: &Harness<'static, App>, n: &str| h.get_all_by_label(n).map(|x| x.rect()).min_by(|a, b| a.left().total_cmp(&b.left())).unwrap().center();
    let (ana, bia, edu) = (onde(&h, "Ana"), onde(&h, "Bia"), onde(&h, "Edu"));
    botao_direito(&mut h, ana);
    opcao(&mut h, "Adicionar aos amigos");
    assert_eq!(relacao(&h.state().cfg.pessoas, &"a".repeat(32)), Some(Relacao::Amiga));
    assert!(rx.try_iter().any(|e| matches!(e, Evento::Pessoas(v, _) if v.len() == 1)));
    botao_direito(&mut h, bia);
    opcao(&mut h, "Não deixar me assistir");
    assert!(rx.try_iter().any(|e| matches!(e, Evento::TirarDaPlateia(i) if i == "Bia")));
    botao_direito(&mut h, bia);
    opcao(&mut h, "Código de segurança");
    h.get_by_label(&crate::identidade::codigo_de_seguranca(&"e".repeat(32), &"b".repeat(32)));
    clicar(&mut h, "Pronto");
    // Tirar da sala não tem volta: pergunta antes.
    botao_direito(&mut h, bia);
    opcao(&mut h, "Tirar da sala…");
    assert!(rx.try_recv().is_err());
    clicar(&mut h, "Tirar da sala");
    assert!(rx.try_iter().any(|e| matches!(e, Evento::Expulsar(i) if i == "Bia")));
    // Sem identidade não há como ser de amigos, mas dá para bloquear.
    botao_direito(&mut h, edu);
    assert!(h.query_by_role_and_label(egui::accesskit::Role::MenuItem, "Adicionar aos amigos").is_none());
    opcao(&mut h, "Bloquear");
    assert_eq!(relacao(&h.state().cfg.pessoas, "c:9"), Some(Relacao::Bloqueada));
}

#[test]
fn pedidos_se_respondem_no_cartao() {
    let pedido = |id: &str, entrar| crate::sala::Pedido { id: id.into(), nome: id.into(), pessoa: id.to_lowercase(), chave: id.to_lowercase(), entrar, ..Default::default() };
    let (a, rx) = app(Painel { pedidos: vec![pedido("Caio", false), pedido("Duda", true)], ..transmitindo() });
    let mut h = janela([1120.0, 720.0], a);
    clicar(&mut h, "Não deixar: Duda");
    assert!(matches!(rx.try_iter().last(), Some(Evento::Decidir(i, false)) if i == "Duda"));
    clicar(&mut h, "Deixar sempre: Caio");
    let v: Vec<Evento> = rx.try_iter().collect();
    assert!(matches!(&v[..], [Evento::Decidir(i, true), Evento::Pessoas(p, _)] if i == "Caio" && p[0].chave == "caio"));
    assert!(h.query_by_label("Deixar: Caio").is_none());
}

#[test]
fn quem_comeca_a_assistir_se_tira_na_hora() {
    let (a, rx) = app(transmitindo());
    let mut h = janela([1120.0, 720.0], a);
    let leo = Pessoa { id: "l".into(), nome: "Leo".into(), assistindo: true, ..Default::default() };
    h.state().painel.lock().unwrap().pessoas = vec![leo];
    h.run_steps(4);
    clicar(&mut h, "Não deixar Leo assistir");
    assert!(rx.try_iter().any(|e| matches!(e, Evento::TirarDaPlateia(i) if i == "l")));
    assert!(h.query_by_label("Não deixar Leo assistir").is_none());
}

#[test]
fn ajustes_dizem_quem_ve_e_quem_esta_nas_listas() {
    use crate::pessoas::{Conhecida, QuemVe, Relacao};
    let (mut a, rx) = app(Painel::default());
    a.pagina = Pagina::Ajustes;
    a.cfg.pessoas = vec![Conhecida { chave: "z".into(), nome: "Zeca".into(), relacao: Relacao::Bloqueada }];
    let mut h = janela([1120.0, 2400.0], a);
    h.get_by_label("Só amigos").click();
    h.run_steps(4);
    assert!(rx.try_iter().any(|e| matches!(e, Evento::Pessoas(_, QuemVe::Amigos))));
    clicar(&mut h, "Desbloquear Zeca");
    assert!(h.state().cfg.pessoas.is_empty());
    clicar(&mut h, "Criar nova identidade");
    assert!(rx.try_iter().all(|e| matches!(e, Evento::Pessoas(..))), "ainda pergunta");
    h.get_all_by_role_and_label(Button, "Criar nova identidade").last().unwrap().click();
    h.run_steps(4);
    assert!(rx.try_iter().any(|e| matches!(e, Evento::Identidade(_))));
}

#[test]
fn sala_se_fecha_e_segue_o_codigo_novo() {
    let (mut a, rx) = app(Painel { eu: "e".repeat(32), ..Default::default() });
    let s = a.cfg.criar_sala("Filmes", "");
    a.pagina = Pagina::Salas;
    let mut h = janela([1120.0, 900.0], a);
    clicar(&mut h, "Mudar a sala Filmes");
    h.get_by_role_and_label(CheckBox, "Só entra quem eu aprovar").click();
    h.run_steps(4);
    clicar(&mut h, "Salvar");
    let g = h.state().cfg.sala(&s).unwrap().clone();
    assert!(g.regras.fechada && g.regras.v > 0 && g.dono == "e".repeat(32));
    // Nela, quem muda as regras é a sala; e o código novo leva todos junto.
    {
        let p = h.state().painel.clone();
        let mut p = p.lock().unwrap();
        p.sala = Some(crate::sala::Onde { segredo: s.clone(), minha: true, dono: g.dono.clone(), regras: g.regras.clone(), ..Default::default() });
        p.codigo_novo = Some("k7m2p-9xq4t".into());
    }
    h.run_steps(4);
    assert!(entrou(&rx).is_some_and(|d| d.segredo == "k7m2p-9xq4t" && d.regras.fechada && d.minha));
    assert!(h.state().cfg.sala(&s).is_none() && h.state().pagina == Pagina::Salas);
}

#[test]
fn de_fora_da_sala_fechada_so_se_espera() {
    let (a, _rx) = app(Painel { sinal_ok: true, sala: na_do_amigo().map(|o| crate::sala::Onde { do_lado_de_fora: true, ..o }), ..Default::default() });
    let h = janela([1120.0, 720.0], a);
    h.get_by_label("Esperando aprovação");
}

/// Gera imagens da interface sem abrir janela: ARQ_IMAGENS=/pasta cargo test
#[test]
fn imagens() {
    let Some(pasta) = std::env::var_os("ARQ_IMAGENS") else { return };
    let pes = |n: &str, a| Pessoa { id: n.into(), nome: n.into(), assistindo: a, medicao: Medicao { perda: 0.002, rtt_ms: 24.0 }, ..Default::default() };
    let gente = vec![pes("Bia", true), pes("Caio", true), pes("Duda", false)];
    let parado = Painel { sinal_ok: true, ..Default::default() };
    let ao_vivo = Painel {
        no_ar: Some(Janela { id: "1".into(), titulo: "Team Fortress 2".into(), app: "gamescope".into(), pid: 1 }),
        com_audio: true,
        pessoas: gente.clone(),
        kbps: 10_000,
        fps: 60.0,
        ..parado.clone()
    };
    let visita = Painel { sala: na_do_amigo(), pessoas: gente.clone(), ..parado.clone() };
    let vendo = Painel { transmissoes: vec![fonte("Bia", "Bia", true), fonte("Caio", "Caio", false)], ..visita.clone() };
    let ligada = |id: &str| Transmissao { ligada: true, medidor: Some(Default::default()), ..fonte(id, id, true) };
    let tres = Painel { transmissoes: vec![ligada("Bia"), ligada("Caio"), ligada("Duda")], ..visita.clone() };
    let (g, p) = ([1120.0, 720.0], [520.0, 760.0]);
    use Pagina::*;
    for (nome, painel, pagina, sel, tam) in [
        ("sala", parado.clone(), Sala, false, g),
        ("no-ar", ao_vivo.clone(), Sala, false, g),
        ("no-ar-rabiscos", Painel { riscos: rabiscada(), ..ao_vivo.clone() }, Sala, false, g),
        ("rabisco", Painel { transmissoes: vec![Transmissao { rabiscavel: true, riscos: rabiscada(), ..ligada("Bia") }], ..visita.clone() }, Sala, false, g),
        ("p-rabisco", Painel { transmissoes: vec![Transmissao { rabiscavel: true, riscos: rabiscada(), ..ligada("Bia") }], ..visita.clone() }, Sala, false, p),
        ("controles-rabisco", Painel { transmissoes: vec![Transmissao { rabiscavel: true, ..ligada("Bia") }], ..visita.clone() }, Sala, false, g),
        ("controles-leve", Painel { transmissoes: vec![Transmissao { rabiscavel: true, tem_leve: true, leve: true, ..ligada("Bia") }], ..visita.clone() }, Sala, false, g),
        ("p-controles-leve", Painel { transmissoes: vec![Transmissao { rabiscavel: true, tem_leve: true, ..ligada("Bia") }], ..visita.clone() }, Sala, false, p),
        ("escolher", Painel { transmissoes: vec![fonte("Bia", "Bia", false), fonte("Caio", "Caio", false)], ..visita.clone() }, Sala, false, g),
        ("vendo", vendo.clone(), Sala, false, g),
        ("insistindo", insistindo(), Sala, false, g),
        ("p-insistindo", insistindo(), Sala, false, p),
        ("destaque", tres.clone(), Sala, false, g),
        ("todas-separadas", tres.clone(), Sala, false, g),
        ("livre", tres, Sala, false, g),
        ("janelas", parado.clone(), Sala, true, g),
        ("navegador", parado.clone(), Sala, true, g),
        ("p-navegador", parado.clone(), Sala, true, p),
        ("telas", ao_vivo.clone(), Sala, true, g),
        ("cameras", parado.clone(), Sala, true, g),
        ("salas", visita.clone(), Salas, false, [1120.0, 900.0]),
        ("p-salas", visita.clone(), Salas, false, [520.0, 1100.0]),
        ("larga", parado.clone(), Sala, false, [1810.0, 1020.0]),
        ("larga-salas", parado.clone(), Salas, false, [1810.0, 1020.0]),
        ("qr", parado.clone(), Sala, false, g),
        ("p-qr", parado.clone(), Sala, false, p),
        ("sem-sala", parado.clone(), Salas, false, g),
        ("editar", parado.clone(), Salas, false, [1120.0, 1000.0]),
        ("pede-senha", ao_vivo.clone(), Sala, false, g),
        ("senha-errada", Painel { pessoas: vec![], sala: na_do_amigo().map(|o| crate::sala::Onde { senha_errada: true, ..o }), ..parado.clone() }, Sala, false, g),
        ("ajustes", parado.clone(), Ajustes, false, [1120.0, 1900.0]),
        ("esperando", Painel { esperando: Some(Janela { id: "1".into(), app: "VALORANT".into(), ..Default::default() }), ..parado.clone() }, Sala, false, g),
        ("faixas", Painel { aviso: Some("falha na captura: a janela foi fechada".into()), ..parado.clone() }, Sala, false, g),
        ("som", ao_vivo.clone(), Sala, false, g),
        ("som-aparelho", ao_vivo.clone(), Sala, false, g),
        ("p-som", ao_vivo.clone(), Sala, false, p),
        ("canto", ao_vivo.clone(), Sala, false, g),
        ("pausada", Painel { pausada: true, transmissoes: vec![Transmissao { pausada: true, ..ligada("Bia") }], ..ao_vivo.clone() }, Sala, false, g),
        ("minha", Painel { minha: Some(Transmissao { ligada: true, ..fonte(MINHA, "Você", true) }), ..ao_vivo.clone() }, Sala, false, g),
        ("plateia", com_plateia(), Sala, false, g),
        ("lateral-larga", com_plateia(), Sala, false, g),
        ("sala-com-cara", visita.clone(), Sala, false, g),
        ("salas-com-cara", visita.clone(), Salas, false, [1120.0, 900.0]),
        ("menu-sala-minha", visita.clone(), Salas, false, [1120.0, 900.0]),
        ("perfil-da-sala", visita.clone(), Sala, false, g),
        ("pedidos", Painel { pedidos: vec![crate::sala::Pedido { id: "e".into(), nome: "Edu".into(), pessoa: "e".into(), ..Default::default() }, crate::sala::Pedido { id: "f".into(), nome: "Fernanda".into(), entrar: true, ..Default::default() }], ..ao_vivo.clone() }, Sala, false, g),
        ("p-pedidos", Painel { pedidos: vec![crate::sala::Pedido { id: "e".into(), nome: "Edu".into(), pessoa: "e".into(), ..Default::default() }], ..ao_vivo.clone() }, Sala, false, p),
        ("chegou", ao_vivo.clone(), Sala, false, g),
        ("fora", Painel { sala: na_do_amigo().map(|o| crate::sala::Onde { do_lado_de_fora: true, ..o }), ..parado.clone() }, Sala, false, g),
        ("menu-pessoa", conhecidos(), Sala, false, g),
        ("codigo-de-seguranca", conhecidos(), Sala, false, g),
        ("jogo", Painel { pessoas: gente.clone(), ..parado.clone() }, Sala, false, g),
        ("p-jogo", parado.clone(), Sala, false, p),
        ("tema-azul", ao_vivo.clone(), Ajustes, false, [1120.0, 1000.0]),
        ("tema-azul-janelas", parado.clone(), Sala, true, g),
        ("tema-verde", ao_vivo.clone(), Ajustes, false, [1120.0, 1000.0]),
        ("plateia-controles", com_plateia(), Sala, false, g),
        ("p-plateia-controles", com_plateia(), Sala, false, p),
        ("plateia-cartoes", { let mut p = com_plateia(); p.transmissoes.iter_mut().for_each(|t| t.vendo = false); p }, Sala, false, g),
        ("p-plateia", com_plateia(), Sala, false, p),
        ("menu", com_plateia(), Sala, false, g),
        ("menu-sala", visita.clone(), Salas, false, [1120.0, 900.0]),
        ("perfil", com_plateia(), Sala, false, g),
        ("perfil-cor", com_plateia(), Sala, false, g),
        ("recorte", com_plateia(), Sala, false, g),
        ("p-recorte", com_plateia(), Sala, false, p),
        ("versao", com_plateia(), Sala, false, g),
        ("p-versao", ao_vivo.clone(), Sala, false, p),
        ("p-sala", ao_vivo, Sala, false, p),
        ("p-janelas", parado.clone(), Sala, true, p),
        ("p-vendo", vendo, Sala, false, p),
        ("p-ajustes", parado, Ajustes, false, p),
    ] {
        let (mut a, _rx) = app(painel);
        a.pagina = pagina;
        a.cfg.discord = nome.contains("ajustes");
        a.cfg.latencia = true;
        a.cfg.lateral = if nome == "lateral-larga" { 340.0 } else { LATERAL_MIN };
        a.cfg.modo = match nome {
            "destaque" => Modo::Destaque,
            "livre" => Modo::Livre,
            _ => Modo::Grade,
        };
        let r = |s: &str, minha, nome: &str, senha: &str, n: &[&str], h: u64| Guardada {
            segredo: s.into(),
            minha,
            nome: nome.into(),
            senha: senha.into(),
            numero: 1,
            link: if minha { String::new() } else { LINK.into() },
            nomes: n.iter().map(|x| x.to_string()).collect(),
            quando: std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() - h * 3600,
            ..Default::default()
        };
        a.cfg.salas = vec![r("x", true, "", "", &[], 1), r("y", true, "Jogatina de sexta", "abacate", &[], 50), r(SALA, false, "", "", &["Bia", "Caio", "Duda"], 0), r("b", false, "Cinema do Edu", "x", &["Edu"], 30), r("c", false, "", "", &[], 200)];
        if nome == "todas-separadas" {
            let t = a.painel.lock().unwrap().transmissoes.clone();
            t.iter().for_each(|t| a.soltar(t));
        }
        match nome {
            "sala-com-cara" | "salas-com-cara" | "perfil-da-sala" => {
                let g = &mut a.cfg.salas[2];
                (g.nome, g.minha, g.cor, g.cara) = ("Cinema de sábado".into(), true, Some([0x5c, 0xd0, 0xd6]), 1);
                g.avatar = avatar([20, 90, 150]).em_base64().into();
                a.cfg.salas[1].cor = Some([0xff, 0xa0, 0x5c]);
            }
            "tema-azul" | "tema-azul-janelas" => a.cfg.tema = Some([0, 0xc3, 0xff]),
            "tema-verde" => a.cfg.tema = Some([0x7f, 0xd8, 0x8a]),
            "sem-sala" => {
                a.painel.lock().unwrap().sala = None;
                a.cfg.salas.clear();
            }
            "editar" => a.edicao = Some(salas::Edicao { segredo: "y".into(), nome: "Jogatina de sexta".into(), senha: "abacaxi".into(), fechada: true, certeza: None }),
            "salas" => a.edicao = Some(salas::Edicao { segredo: SALA.into(), nome: String::new(), senha: String::new(), fechada: false, certeza: Some(salas::Certeza::Apagar) }),
            "pede-senha" => a.convite = Some(salas::Convite { link: LINK.into(), senha: String::new(), falta_senha: true }),
            _ => {}
        }
        if nome.contains("plateia") || nome.contains("perfil") || nome.contains("recorte") || nome.contains("menu") {
            (a.cfg.nome, a.cfg.cor, a.cor_avisada) = ("Leo".into(), Some([0xc1, 0x8a, 0xe0]), Some([0xc1, 0x8a, 0xe0]));
            a.meu_avatar = Some(avatar([90, 50, 150]));
        }
        if nome == "faixas" || nome.contains("versao") {
            *a.atualizacao.lock().unwrap() = Estado::Pronta("9.0.0".into());
        }
        let mut h = com(Harness::builder().with_size(tam).wgpu(), a);
        let ctx = h.ctx.clone();
        {
            let v = h.state().vitrine.clone();
            let mut v = v.lock().unwrap();
            for (n, id) in ["tela:DP-2", "tela:HDMI-A-2", "1", "2", "3", "4"].iter().enumerate() {
                let (l, al) = [(480, 270), (480, 540), (480, 270), (480, 270), (480, 555), (480, 300)][n];
                v.fotos.insert(id.to_string(), (n != 5).then(|| foto(&ctx, l, al, n)));
            }
        }
        if sel {
            let p = h.state().painel.lock().unwrap().clone();
            h.state_mut().abrir_seletor(&p);
            if nome == "cameras" {
                h.state_mut().aba = Aba::Cameras;
                h.state().vitrine.lock().unwrap().cameras = vec![camera()];
                h.state_mut().escolhida = Some(camera());
            } else if nome == "telas" {
                h.state_mut().aba = Aba::Telas;
            } else if nome.contains("navegador") {
                h.state_mut().escolhida = Some(Janela { id: "3".into(), app: "vivaldi-stable".into(), ..Default::default() });
                h.state_mut().cfg.som_da_aba = nome == "navegador";
            } else {
                h.state_mut().escolhida = Some(Janela { id: "2".into(), ..Default::default() });
            }
        }
        if nome.contains("controles") {
            h.hover_at(egui::pos2(tam[0] - 200.0, 300.0));
            h.run_steps(2);
        }
        if nome.contains("som") || nome == "canto" {
            use crate::mesa::{Modo, Programa};
            let a = h.state_mut();
            a.mesa.no_ar(&Janela::de_teste());
            a.mesa.mudar(|e| {
                (e.mic_ligado, e.microfone) = (true, crate::plataforma::TESTE.into());
                e.modo = if nome == "som-aparelho" { Modo::Aparelho } else { Modo::Programas };
                e.programas = vec![Programa { pid: u32::MAX - 1, nome: "Spotify".into() }];
            });
            let mut c = a.consulta.lock().unwrap();
            (c.oferta, c.cameras) = (oferta(), vec![camera()]);
            c.oferta.programas[1].pid = u32::MAX - 1;
            c.aberto = Some(if nome == "canto" { mesa::Aberto::Camera } else { mesa::Aberto::Som });
        }
        if nome.contains("perfil") || nome.contains("recorte") {
            let mut e = Perfil::default();
            if nome.contains("recorte") {
                e.recortar(&ctx, image::RgbImage::from_fn(1600, 900, |x, y| image::Rgb([(x / 8) as u8, (y / 5) as u8, if (x / 100 + y / 100) % 2 == 0 { 90 } else { 160 }])).into());
            }
            e.dono = (nome == "perfil-da-sala").then(|| SALA.into());
            h.state_mut().perfil = Some(e);
        }
        if nome == "perfil-cor" {
            h.run_steps(4);
            clicar(&mut h, "Outra cor");
        }
        if nome.ends_with("jogo") {
            *h.state().jogo.lock().unwrap() = Some(elden());
        }
        h.state_mut().cfg.rabiscos = nome.contains("rabiscos") || nome.ends_with("telas") || nome == "p-janelas";
        if nome.ends_with("rabisco") && !nome.contains("controles") {
            h.state_mut().caneta.em = Some("Bia".into());
        }
        if nome.starts_with("menu") && nome != "menu-pessoa" {
            botao_direito(&mut h, egui::pos2(700.0, match nome { "menu" => 250.0, "menu-sala-minha" => 395.0, _ => 520.0 }));
        }
        if nome == "menu-pessoa" {
            let onde = h.get_by_label("Ana").rect().center();
            botao_direito(&mut h, onde);
        }
        if nome == "codigo-de-seguranca" {
            h.state_mut().conversa = Some(gente::Conversa::Codigo { nome: "Ana".into(), codigo: crate::identidade::codigo_de_seguranca("a", "b") });
        }
        if nome.ends_with("qr") {
            h.state_mut().mostrar_qr(SALA);
        }
        h.run_steps(12);
        h.render().unwrap().save(std::path::Path::new(&pasta).join(format!("{nome}.png"))).unwrap();
    }
}

/// Usa a sessão de verdade, mas só confere números: `cargo test -- --ignored vitrine`
#[test]
#[ignore]
fn vitrine_fotografa_so_enquanto_aberta() {
    let v: Arc<Mutex<Vitrine>> = Default::default();
    let ctx: Arc<OnceLock<egui::Context>> = Default::default();
    let _ = ctx.set(Default::default());
    seletor::vigiar(v.clone(), ctx);
    std::thread::sleep(Duration::from_millis(600));
    assert!(v.lock().unwrap().janelas.is_none());
    let antes = Instant::now();
    v.lock().unwrap().aberta = true;
    while v.lock().unwrap().janelas.is_none() {
        std::thread::sleep(Duration::from_millis(5));
    }
    println!("lista em {} ms", antes.elapsed().as_millis());
    std::thread::sleep(Duration::from_secs(5));
    let s = v.lock().unwrap();
    println!("{} itens, {} fotos", s.janelas.clone().unwrap().unwrap().len(), s.fotos.values().filter(|f| f.is_some()).count());
    assert!(s.fotos.values().any(|f| f.is_some()));
}
