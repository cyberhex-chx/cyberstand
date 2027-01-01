//! Desenha as transmissões recebidas. O quadro chega em NV12 e vai assim para a
//! placa de vídeo, que faz a conversão de cores: em RGB seria quase o triplo de
//! dados por quadro, para cada transmissão.

use crate::assistir::Imagem;
use eframe::{
    egui::{self, Rect},
    egui_glow,
    glow::{self, HasContext},
};
use gst_video::prelude::*;
use std::{
    collections::HashMap,
    sync::{atomic::Ordering, Arc, Mutex},
};

struct Texturas {
    y: glow::Texture,
    uv: glow::Texture,
    tamanho: (u32, u32),
    numero: u64,
    /// Coeficientes de cor: escala e deslocamento do Y, depois da crominância.
    cor: [f32; 4],
    /// Kr e Kb da matriz de cor do vídeo.
    matriz: [f32; 2],
}

#[derive(Default)]
pub struct Pintor {
    programa: Option<(glow::Program, glow::VertexArray)>,
    texturas: HashMap<String, Texturas>,
    falhou: bool,
}

const VERTICE: &str = r#"
out vec2 p;
// O pedaço da imagem que aparece: canto e tamanho.
uniform vec4 parte;
void main() {
    vec2 c = vec2(float((gl_VertexID & 1) * 2), float((gl_VertexID & 2)));
    p = parte.xy + vec2(c.x, 1.0 - c.y) * parte.zw;
    gl_Position = vec4(c * 2.0 - 1.0, 0.0, 1.0);
}"#;

const FRAGMENTO: &str = r#"
precision highp float;
in vec2 p;
out vec4 saida;
uniform sampler2D ty;
uniform sampler2D tuv;
uniform vec4 cor;
uniform vec2 k;
void main() {
    float y = (texture(ty, p).r - cor.y) * cor.x;
    vec2 c = (texture(tuv, p).rg - cor.w) * cor.z;
    float r = y + 2.0 * (1.0 - k.x) * c.y;
    float b = y + 2.0 * (1.0 - k.y) * c.x;
    float g = (y - k.x * r - k.y * b) / (1.0 - k.x - k.y);
    saida = vec4(clamp(vec3(r, g, b), 0.0, 1.0), 1.0);
}"#;

impl Pintor {
    fn preparar(&mut self, gl: &glow::Context) -> Result<(glow::Program, glow::VertexArray), String> {
        if let Some(p) = self.programa {
            return Ok(p);
        }
        let versao = egui_glow::ShaderVersion::get(gl).version_declaration();
        unsafe {
            let prog = gl.create_program()?;
            let mut partes = vec![];
            for (tipo, fonte) in [(glow::VERTEX_SHADER, VERTICE), (glow::FRAGMENT_SHADER, FRAGMENTO)] {
                let s = gl.create_shader(tipo)?;
                gl.shader_source(s, &format!("{versao}{fonte}"));
                gl.compile_shader(s);
                if !gl.get_shader_compile_status(s) {
                    return Err(gl.get_shader_info_log(s));
                }
                gl.attach_shader(prog, s);
                partes.push(s);
            }
            gl.link_program(prog);
            if !gl.get_program_link_status(prog) {
                return Err(gl.get_program_info_log(prog));
            }
            for s in partes {
                gl.delete_shader(s);
            }
            let vao = gl.create_vertex_array()?;
            self.programa = Some((prog, vao));
            Ok((prog, vao))
        }
    }

    fn enviar(&mut self, gl: &glow::Context, id: &str, imagem: &Imagem) -> Result<(), String> {
        let numero = imagem.numero.load(Ordering::Relaxed);
        if self.texturas.get(id).is_some_and(|t| t.numero == numero) {
            return Ok(());
        }
        // O quadro é só emprestado: a decodificação segue enquanto enviamos.
        let Some(amostra) = imagem.quadro.lock().unwrap().clone() else { return Ok(()) };
        let info = amostra.caps().and_then(|c| gst_video::VideoInfo::from_caps(c).ok()).ok_or("quadro sem formato")?;
        let f = gst_video::VideoFrameRef::from_buffer_ref_readable(amostra.buffer().ok_or("quadro vazio")?, &info).map_err(|e| e.to_string())?;
        let tamanho = (info.width(), info.height());
        unsafe {
            if self.texturas.get(id).is_none_or(|t| t.tamanho != tamanho) {
                self.apagar(gl, id);
                let nova = |formato: u32, l: u32, a: u32, canais: u32| -> Result<glow::Texture, String> {
                    let t = gl.create_texture()?;
                    gl.bind_texture(glow::TEXTURE_2D, Some(t));
                    for (k, v) in [
                        (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                        (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                        (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                        (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                    ] {
                        gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
                    }
                    gl.tex_image_2d(glow::TEXTURE_2D, 0, formato as i32, l as i32, a as i32, 0, canais, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
                    Ok(t)
                };
                let (l, a) = tamanho;
                let y = nova(glow::R8, l, a, glow::RED)?;
                let uv = nova(glow::RG8, l.div_ceil(2), a.div_ceil(2), glow::RG)?;
                let c = info.colorimetry();
                let cor = if c.range() == gst_video::VideoColorRange::Range0_255 {
                    [1.0, 0.0, 1.0, 128.0 / 255.0]
                } else {
                    [255.0 / 219.0, 16.0 / 255.0, 255.0 / 224.0, 128.0 / 255.0]
                };
                let matriz = if c.matrix() == gst_video::VideoColorMatrix::Bt601 { [0.299, 0.114] } else { [0.2126, 0.0722] };
                self.texturas.insert(id.into(), Texturas { y, uv, tamanho, numero: 0, cor, matriz });
            }
            let t = self.texturas.get_mut(id).unwrap();
            gl.bind_buffer(glow::PIXEL_UNPACK_BUFFER, None);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            for (plano, tex, l, a, canais, bytes) in [
                (0u32, t.y, tamanho.0, tamanho.1, glow::RED, 1),
                (1, t.uv, tamanho.0.div_ceil(2), tamanho.1.div_ceil(2), glow::RG, 2),
            ] {
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, f.plane_stride()[plano as usize] / bytes);
                let dados = f.plane_data(plano).map_err(|e| e.to_string())?;
                gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, l as i32, a as i32, canais, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(dados)));
            }
            gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            t.numero = numero;
        }
        Ok(())
    }

    fn pintar(&mut self, gl: &glow::Context, id: &str, imagem: &Imagem, parte: Rect) -> Result<(), String> {
        let (prog, vao) = self.preparar(gl)?;
        self.enviar(gl, id, imagem)?;
        let Some(t) = self.texturas.get(id) else { return Ok(()) };
        unsafe {
            gl.use_program(Some(prog));
            gl.bind_vertex_array(Some(vao));
            gl.disable(glow::BLEND);
            for (i, (nome, tex)) in [("ty", t.y), ("tuv", t.uv)].into_iter().enumerate() {
                gl.active_texture(glow::TEXTURE0 + i as u32);
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.uniform_1_i32(gl.get_uniform_location(prog, nome).as_ref(), i as i32);
            }
            gl.uniform_4_f32_slice(gl.get_uniform_location(prog, "cor").as_ref(), &t.cor);
            gl.uniform_2_f32_slice(gl.get_uniform_location(prog, "k").as_ref(), &t.matriz);
            gl.uniform_4_f32(gl.get_uniform_location(prog, "parte").as_ref(), parte.left(), parte.top(), parte.width(), parte.height());
            // Um triângulo que cobre o recorte inteiro.
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.active_texture(glow::TEXTURE0);
            gl.enable(glow::BLEND);
        }
        Ok(())
    }

    fn apagar(&mut self, gl: &glow::Context, id: &str) {
        if let Some(t) = self.texturas.remove(id) {
            unsafe {
                gl.delete_texture(t.y);
                gl.delete_texture(t.uv);
            }
        }
    }
}

/// Onde a imagem fica em `area`, descontadas as faixas pretas.
pub fn lugar(area: Rect, imagem: &Imagem) -> Rect {
    let (l, a) = *imagem.tamanho.lock().unwrap();
    if l == 0 || a == 0 { area } else { encaixar(area, l as f32 / a as f32) }
}

/// Desenha em `r` uma parte do último quadro, dada de 0 a 1.
pub fn desenhar(ui: &egui::Ui, r: Rect, parte: Rect, id: &str, imagem: &Arc<Imagem>, pintor: &Arc<Mutex<Pintor>>) {
    if imagem.tamanho.lock().unwrap().0 == 0 {
        return;
    }
    let (id, imagem, pintor) = (id.to_string(), imagem.clone(), pintor.clone());
    let f = egui_glow::CallbackFn::new(move |_, p| {
        let mut pintor = pintor.lock().unwrap();
        if let Err(e) = pintor.pintar(p.gl(), &id, &imagem, parte) {
            if !std::mem::replace(&mut pintor.falhou, true) {
                crate::anotar!("desenhando a transmissão: {e}");
            }
        }
    });
    ui.painter().add(egui::PaintCallback { rect: r, callback: Arc::new(f) });
}

/// Troca a janela que `ui` desenha para não esperar o monitor a cada quadro.
#[cfg(windows)]
pub fn sem_esperar_o_monitor(ui: &egui::Ui, feito: &Arc<std::sync::atomic::AtomicBool>) {
    use windows::{core::{s, BOOL}, Win32::Graphics::OpenGL::wglGetProcAddress};
    if feito.load(Ordering::Relaxed) {
        return;
    }
    let feito = feito.clone();
    // Vale para a janela do contexto atual, e só durante a pintura ele é o dela.
    let f = egui_glow::CallbackFn::new(move |_, _| {
        if feito.swap(true, Ordering::Relaxed) {
            return;
        }
        // Seguro: é a assinatura da extensão, e sem ela (ou sem WGL) não vem endereço.
        unsafe {
            if let Some(f) = wglGetProcAddress(s!("wglSwapIntervalEXT")).filter(|f| !matches!(*f as usize as isize, -1..=3)) {
                let trocar: unsafe extern "system" fn(i32) -> BOOL = std::mem::transmute(f);
                let _ = trocar(0);
            }
        }
    });
    ui.painter().add(egui::PaintCallback { rect: ui.max_rect(), callback: Arc::new(f) });
}

/// Libera as texturas de quem parou de ser visto.
pub fn limpar(gl: &glow::Context, pintor: &Mutex<Pintor>, vivas: &[&str]) {
    let mut p = pintor.lock().unwrap();
    let mortas: Vec<String> = p.texturas.keys().filter(|k| !vivas.contains(&k.as_str())).cloned().collect();
    for id in mortas {
        p.apagar(gl, &id);
    }
}

fn encaixar(area: Rect, proporcao: f32) -> Rect {
    let l = area.width().min(area.height() * proporcao);
    Rect::from_center_size(area.center(), egui::vec2(l, l / proporcao))
}

/// Divide a área em espaços iguais, com o número de colunas que deixa os
/// vídeos 16:9 maiores.
pub fn grade(area: Rect, n: usize, vao: f32) -> Vec<Rect> {
    let linhas = |c: usize| n.div_ceil(c);
    let largura = |c: usize| (area.width() / c as f32).min(area.height() / linhas(c) as f32 * 16.0 / 9.0);
    let Some(c) = (1..=n).max_by(|a, b| largura(*a).total_cmp(&largura(*b)).then(b.cmp(a))) else { return vec![] };
    let cel = egui::vec2((area.width() - vao * (c - 1) as f32) / c as f32, (area.height() - vao * (linhas(c) - 1) as f32) / linhas(c) as f32);
    (0..n)
        .map(|i| {
            let (x, y) = (i % c, i / c);
            // A última linha, se incompleta, fica no centro.
            let faltam = if y == linhas(c) - 1 { linhas(c) * c - n } else { 0 };
            let recuo = faltam as f32 * (cel.x + vao) / 2.0;
            Rect::from_min_size(area.min + egui::vec2(recuo + x as f32 * (cel.x + vao), y as f32 * (cel.y + vao)), cel)
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn grade_aproveita_a_janela() {
        let area = |l, a| Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(l, a));
        let colunas = |r: Rect, n| grade(r, n, 4.0).iter().filter(|c| c.top() == r.top()).count();
        assert!(grade(area(100.0, 100.0), 0, 4.0).is_empty());
        assert_eq!(colunas(area(1280.0, 720.0), 1), 1);
        assert_eq!(colunas(area(1280.0, 720.0), 4), 2);
        assert_eq!(colunas(area(2560.0, 720.0), 2), 2);
        assert_eq!(colunas(area(500.0, 900.0), 2), 1);
        let r = area(1280.0, 720.0);
        let g = grade(r, 3, 4.0);
        assert!(g.iter().all(|c| r.expand(0.1).contains_rect(*c)));
        assert!((g[2].center().x - r.center().x).abs() < 0.1, "a que sobra fica no centro");
    }

    #[test]
    fn encaixe_mantem_a_proporcao() {
        let r = encaixar(Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1000.0, 1000.0)), 2.0);
        assert_eq!((r.width(), r.height(), r.top()), (1000.0, 500.0, 250.0));
    }
}
