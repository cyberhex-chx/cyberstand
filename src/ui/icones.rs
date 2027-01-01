//! Ícones de traço, desenhados num quadro de 24×24.

use eframe::egui::{self, pos2, Color32, Painter, Pos2, Rect, Shape, Stroke};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Icone {
    Sala,
    Sair,
    Lixeira,
    Ajustes,
    Engrenagem,
    Tela,
    Janela,
    Link,
    Certo,
    Fechar,
    Parar,
    Trocar,
    Som,
    /// As fontes do som: uma lista e uma nota. O alto-falante é só volume.
    Fontes,
    Mudo,
    Ampliar,
    /// Lupas, com mais e com menos.
    Aproximar,
    Afastar,
    Cheia,
    SoVideo,
    /// Janela com a seta para fora, e para dentro.
    Soltar,
    Recolher,
    Olho,
    Camera,
    Grade,
    Destaque,
    Livre,
    Relogio,
    Chave,
    Microfone,
    MicMudo,
    Pausar,
    Retomar,
    Clipe,
    Cadeado,
    Paleta,
    /// Barras de alturas diferentes chegando à mesma linha.
    Nivel,
    Caneta,
    Borracha,
    Pessoa,
    Bloquear,
    Qr,
    /// Seta descendo até uma linha: menos dados.
    Leve,
}

pub fn desenhar(p: &Painter, r: Rect, icone: Icone, cor: Color32) {
    let k = r.width() / 24.0;
    let em = |x: f32, y: f32| r.min + egui::vec2(x, y) * k;
    let traco = Stroke::new((1.9 * k).max(1.3), cor);
    let linha = |v: &[(f32, f32)]| {
        p.add(Shape::line(v.iter().map(|(x, y)| em(*x, *y)).collect(), traco));
    };
    let quadro = |x: f32, y: f32, x2: f32, y2: f32| {
        p.rect_stroke(Rect::from_min_max(em(x, y), em(x2, y2)), 2.0 * k, traco, egui::StrokeKind::Middle);
    };
    let arco = |c: (f32, f32), raio: f32, de: f32, ate: f32| {
        let v: Vec<Pos2> = (0..=16)
            .map(|i| (de + (ate - de) * i as f32 / 16.0).to_radians())
            .map(|g| em(c.0 + raio * g.cos(), c.1 + raio * g.sin()))
            .collect();
        p.add(Shape::line(v, traco));
    };
    let caixa_de_som = || {
        p.add(Shape::closed_line([(4.0, 9.5), (8.0, 9.5), (12.5, 5.5), (12.5, 18.5), (8.0, 14.5), (4.0, 14.5)].map(|(x, y)| em(x, y)).to_vec(), traco));
    };
    match icone {
        Icone::Tela => {
            quadro(3.0, 4.0, 21.0, 16.5);
            linha(&[(12.0, 16.5), (12.0, 20.5)]);
            linha(&[(8.0, 20.5), (16.0, 20.5)]);
        }
        Icone::Janela => {
            quadro(3.0, 4.5, 21.0, 19.5);
            linha(&[(3.0, 9.0), (21.0, 9.0)]);
        }
        Icone::Sala => {
            quadro(3.0, 5.0, 21.0, 19.0);
            p.add(Shape::convex_polygon(vec![em(10.0, 8.8), em(15.5, 12.0), em(10.0, 15.2)], cor, Stroke::NONE));
        }
        Icone::Sair => {
            // A porta à esquerda e a seta passando por ela para fora.
            linha(&[(11.0, 4.0), (4.0, 4.0), (4.0, 20.0), (11.0, 20.0)]);
            linha(&[(9.5, 12.0), (20.5, 12.0)]);
            linha(&[(16.5, 8.0), (20.5, 12.0), (16.5, 16.0)]);
        }
        Icone::Lixeira => {
            linha(&[(4.0, 7.0), (20.0, 7.0)]);
            linha(&[(9.0, 7.0), (9.0, 4.0), (15.0, 4.0), (15.0, 7.0)]);
            linha(&[(6.0, 7.0), (7.0, 20.0), (17.0, 20.0), (18.0, 7.0)]);
            linha(&[(10.0, 11.0), (10.0, 16.5)]);
            linha(&[(14.0, 11.0), (14.0, 16.5)]);
        }
        Icone::Engrenagem => {
            // Cheia, com o furo no meio: um anel entre o furo e os dentes.
            let dente = [(-15.0f32, 6.8f32), (-9.5, 9.6), (0.0, 9.6), (9.5, 9.6), (15.0, 6.8)];
            let em_volta = |g: f32, raio: f32| em(12.0 + raio * g.to_radians().cos(), 12.0 + raio * g.to_radians().sin());
            let (fora, furo): (Vec<_>, Vec<_>) = (0..8).flat_map(|i| dente.map(|(g, raio)| (em_volta(i as f32 * 45.0 + g, raio), em_volta(i as f32 * 45.0 + g, 3.9)))).unzip();
            let mut m = egui::Mesh::default();
            let n = fora.len() as u32;
            for (f, d) in fora.iter().zip(&furo) {
                m.colored_vertex(*f, cor);
                m.colored_vertex(*d, cor);
            }
            for i in 0..n {
                let (a, b) = (i * 2, (i + 1) % n * 2);
                m.add_triangle(a, a + 1, b);
                m.add_triangle(b, a + 1, b + 1);
            }
            p.add(m);
            // O anel não tem a beirada suavizada; o contorno fino a suaviza.
            let beirada = Stroke::new(1.0, cor);
            p.add(Shape::closed_line(fora, beirada));
            p.add(Shape::closed_line(furo, beirada));
        }
        Icone::Ajustes => {
            // Dois controles deslizantes: lê melhor que uma engrenagem em 20 px.
            for (y, x) in [(7.5, 15.5), (16.5, 8.5)] {
                linha(&[(3.0, y), (x - 3.0, y)]);
                linha(&[(x + 3.0, y), (21.0, y)]);
                p.circle_stroke(em(x, y), 3.0 * k, traco);
            }
        }
        Icone::Link => {
            arco((8.0, 12.0), 4.2, 60.0, 300.0);
            arco((16.0, 12.0), 4.2, -120.0, 120.0);
            linha(&[(8.5, 12.0), (15.5, 12.0)]);
        }
        Icone::Certo => linha(&[(4.5, 12.5), (10.0, 18.0), (20.0, 6.5)]),
        Icone::Fechar => {
            linha(&[(6.0, 6.0), (18.0, 18.0)]);
            linha(&[(18.0, 6.0), (6.0, 18.0)]);
        }
        Icone::Parar => {
            p.rect_filled(Rect::from_min_max(em(6.0, 6.0), em(18.0, 18.0)), 2.0 * k, cor);
        }
        Icone::Trocar => {
            linha(&[(4.0, 8.5), (19.0, 8.5)]);
            linha(&[(15.5, 5.0), (19.0, 8.5), (15.5, 12.0)]);
            linha(&[(20.0, 15.5), (5.0, 15.5)]);
            linha(&[(8.5, 12.0), (5.0, 15.5), (8.5, 19.0)]);
        }
        Icone::Som => {
            caixa_de_som();
            arco((12.5, 12.0), 4.0, -45.0, 45.0);
            arco((12.5, 12.0), 7.5, -45.0, 45.0);
        }
        Icone::Mudo => {
            caixa_de_som();
            linha(&[(16.0, 9.5), (21.0, 14.5)]);
            linha(&[(21.0, 9.5), (16.0, 14.5)]);
        }
        Icone::Ampliar => {
            quadro(3.0, 5.0, 21.0, 19.0);
            p.rect_filled(Rect::from_min_max(em(6.0, 8.0), em(14.5, 16.0)), 1.0 * k, cor);
        }
        Icone::Aproximar | Icone::Afastar => {
            arco((10.5, 10.5), 6.5, 0.0, 360.0);
            linha(&[(15.2, 15.2), (20.5, 20.5)]);
            linha(&[(7.5, 10.5), (13.5, 10.5)]);
            if icone == Icone::Aproximar {
                linha(&[(10.5, 7.5), (10.5, 13.5)]);
            }
        }
        Icone::Cheia => {
            for (x, y, dx, dy) in [(4.0, 4.0, 1.0, 1.0), (20.0, 4.0, -1.0, 1.0), (20.0, 20.0, -1.0, -1.0), (4.0, 20.0, 1.0, -1.0)] {
                linha(&[(x + 5.0 * dx, y), (x, y), (x, y + 5.0 * dy)]);
            }
        }
        Icone::SoVideo => {
            quadro(3.0, 5.0, 21.0, 19.0);
            linha(&[(9.0, 5.0), (9.0, 19.0)]);
            linha(&[(16.5, 9.5), (14.0, 12.0), (16.5, 14.5)]);
        }
        Icone::Soltar | Icone::Recolher => {
            linha(&[(12.0, 5.0), (3.5, 5.0), (3.5, 20.0), (19.0, 20.0), (19.0, 12.5)]);
            linha(&[(11.0, 12.5), (20.5, 3.5)]);
            linha(&if icone == Icone::Soltar { [(15.0, 3.5), (20.5, 3.5), (20.5, 9.0)] } else { [(11.0, 7.0), (11.0, 12.5), (16.5, 12.5)] });
        }
        Icone::Camera => {
            quadro(2.5, 6.0, 15.5, 18.0);
            linha(&[(15.5, 10.5), (21.5, 7.0), (21.5, 17.0), (15.5, 13.5)]);
        }
        Icone::Grade => {
            for (x, y) in [(3.5, 5.0), (13.5, 5.0), (3.5, 13.5), (13.5, 13.5)] {
                quadro(x, y, x + 7.0, y + 5.5);
            }
        }
        Icone::Destaque => {
            quadro(3.0, 5.0, 15.0, 19.0);
            quadro(18.0, 5.0, 21.5, 10.5);
            quadro(18.0, 13.5, 21.5, 19.0);
        }
        Icone::Livre => {
            quadro(3.0, 5.0, 21.0, 19.0);
            linha(&[(10.0, 5.0), (10.0, 19.0)]);
            linha(&[(10.0, 10.5), (21.0, 10.5)]);
        }
        Icone::Chave => {
            arco((7.5, 12.0), 4.0, 0.0, 360.0);
            linha(&[(11.5, 12.0), (21.0, 12.0), (21.0, 16.0)]);
            linha(&[(17.0, 12.0), (17.0, 15.0)]);
        }
        Icone::Microfone | Icone::MicMudo => {
            p.rect_stroke(Rect::from_min_max(em(9.0, 3.0), em(15.0, 14.0)), 3.0 * k, traco, egui::StrokeKind::Middle);
            arco((12.0, 11.0), 6.5, 0.0, 180.0);
            linha(&[(12.0, 17.5), (12.0, 21.0)]);
            if icone == Icone::MicMudo {
                linha(&[(4.0, 4.0), (20.0, 20.0)]);
            }
        }
        Icone::Pausar => {
            for x in [7.0, 13.5] {
                p.rect_filled(Rect::from_min_max(em(x, 5.5), em(x + 3.5, 18.5)), 1.0 * k, cor);
            }
        }
        Icone::Retomar => {
            p.add(Shape::convex_polygon(vec![em(7.5, 5.0), em(19.0, 12.0), em(7.5, 19.0)], cor, Stroke::NONE));
        }
        Icone::Clipe => {
            // Claquete: o quadro, e a régua listrada aberta em cima.
            quadro(3.5, 11.0, 20.5, 20.5);
            let (a, b) = ((3.2, 8.6), (19.4, 3.4));
            let na_regua = |t: f32, desce: f32| (a.0 + (b.0 - a.0) * t + desce * 0.31, a.1 + (b.1 - a.1) * t - 1.6 + desce);
            let (cima, baixo) = (0.0, 3.4);
            linha(&[na_regua(0.0, cima), na_regua(1.0, cima), na_regua(1.0, baixo), na_regua(0.0, baixo), na_regua(0.0, cima)]);
            for t in [0.3, 0.62] {
                linha(&[na_regua(t, cima), na_regua(t + 0.1, baixo)]);
            }
        }
        Icone::Fontes => {
            linha(&[(3.0, 6.0), (13.0, 6.0)]);
            linha(&[(3.0, 11.5), (11.0, 11.5)]);
            linha(&[(3.0, 17.0), (8.5, 17.0)]);
            p.circle_filled(em(14.3, 17.5), 2.9 * k, cor);
            linha(&[(16.4, 17.5), (16.4, 5.5), (21.0, 7.8), (21.0, 11.0)]);
        }
        Icone::Cadeado => {
            quadro(4.5, 10.5, 19.5, 20.5);
            arco((12.0, 8.0), 4.5, 180.0, 360.0);
            linha(&[(7.5, 8.0), (7.5, 10.5)]);
            linha(&[(16.5, 8.0), (16.5, 10.5)]);
        }
        Icone::Paleta => {
            arco((12.0, 12.0), 8.8, 60.0, 360.0);
            // A borda volta para dentro, onde se segura a paleta.
            linha(&[(20.8, 12.0), (19.6, 14.4), (16.2, 14.4), (14.6, 16.2), (16.4, 19.6)]);
            for (x, y) in [(8.0, 14.0), (8.2, 9.4), (12.2, 7.4), (16.0, 9.6)] {
                p.circle_filled(em(x, y), 1.4 * k, cor);
            }
        }
        Icone::Nivel => {
            linha(&[(3.0, 7.0), (21.0, 7.0)]);
            for (x, y) in [(6.0, 15.5), (12.0, 10.5), (18.0, 13.0)] {
                linha(&[(x, 20.0), (x, y)]);
            }
        }
        Icone::Caneta => {
            linha(&[(4.0, 20.0), (5.2, 15.4), (16.2, 4.4), (19.6, 7.8), (8.6, 18.8), (4.0, 20.0)]);
            linha(&[(13.6, 7.0), (17.0, 10.4)]);
        }
        Icone::Borracha => {
            linha(&[(9.0, 19.5), (4.0, 14.5), (13.5, 5.0), (20.0, 11.5), (12.0, 19.5), (9.0, 19.5)]);
            linha(&[(8.6, 9.9), (15.1, 16.4)]);
            linha(&[(9.0, 19.5), (20.5, 19.5)]);
        }
        Icone::Pessoa => {
            arco((12.0, 8.0), 4.0, 0.0, 360.0);
            arco((12.0, 21.0), 7.5, 180.0, 360.0);
        }
        Icone::Bloquear => {
            arco((12.0, 12.0), 8.5, 0.0, 360.0);
            linha(&[(6.0, 6.0), (18.0, 18.0)]);
        }
        Icone::Leve => {
            linha(&[(12.0, 4.0), (12.0, 15.0)]);
            linha(&[(7.0, 10.5), (12.0, 15.5), (17.0, 10.5)]);
            linha(&[(5.0, 20.0), (19.0, 20.0)]);
        }
        Icone::Qr => {
            for (x, y) in [(3.5, 3.5), (14.0, 3.5), (3.5, 14.0)] {
                quadro(x, y, x + 6.5, y + 6.5);
            }
            linha(&[(14.0, 14.0), (14.0, 17.0), (17.5, 17.0)]);
            linha(&[(20.5, 13.5), (20.5, 20.5), (14.0, 20.5)]);
        }
        Icone::Relogio => {
            arco((12.0, 12.0), 8.5, 0.0, 360.0);
            linha(&[(12.0, 7.0), (12.0, 12.0), (15.5, 14.0)]);
        }
        Icone::Olho => {
            // Duas curvas que se encontram nos cantos, e a pupila.
            for s in [-1.0, 1.0] {
                p.add(Shape::line((0..=16).map(|i| i as f32 / 16.0).map(|t| em(2.5 + 19.0 * t, 12.0 + s * 6.5 * (t * std::f32::consts::PI).sin())).collect(), traco));
            }
            p.circle_filled(em(12.0, 12.0), 2.8 * k, cor);
        }
    }
}

pub fn no_centro(p: &Painter, c: Pos2, lado: f32, icone: Icone, cor: Color32) {
    // Alinhado ao pixel, para os traços retos não borrarem.
    let c = pos2(c.x.round(), c.y.round());
    desenhar(p, Rect::from_center_size(c, egui::Vec2::splat(lado)), icone, cor);
}
