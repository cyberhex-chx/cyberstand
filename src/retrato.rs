//! O avatar: um JPEG de 256×256, recortado pela própria pessoa. Na sala ele é
//! conhecido pelo hash, que vai nos anúncios; a imagem só viaja quando alguém
//! ainda não a tem.

use anyhow::{anyhow, bail, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{codecs::jpeg::JpegEncoder, imageops::FilterType, DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbImage};
use sha2::{Digest, Sha256};
use std::io::Cursor;

pub const LADO: u32 = 256;
/// O avatar pronto. Uma mensagem da sala precisa caber nos 256 KB que todas as
/// versões aceitam, e vários avatares chegam juntos a quem entra.
pub const BYTES_MAX: usize = 64 * 1024;
/// O arquivo que a pessoa escolhe, antes do recorte.
const ARQUIVO_MAX: u64 = 64 * 1024 * 1024;
/// Transparência vira esta cor: o JPEG não a tem.
const FUNDO: [u8; 3] = [0x2b, 0x26, 0x33];

pub type Cor = [u8; 3];

/// Como a pessoa aparece para os outros, além do nome.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Rosto {
    /// Hash do avatar; vazio mostra a inicial.
    pub avatar: String,
    /// Do nome e da borda do avatar.
    pub cor: Option<Cor>,
}

impl Rosto {
    pub fn da_sala(v: &serde_json::Value) -> Self {
        Self { avatar: v["av"].as_str().filter(|h| e_hash(h)).unwrap_or_default().into(), cor: v["cor"].as_str().and_then(ler_cor) }
    }

    /// Vazia quando a pessoa não escolheu.
    pub fn cor_em_texto(&self) -> String {
        self.cor.map(|c| c.iter().map(|x| format!("{x:02x}")).collect()).unwrap_or_default()
    }
}

/// Seis algarismos hexadecimais, como `c18ae0`.
pub fn ler_cor(t: &str) -> Option<Cor> {
    if t.len() != 6 || !t.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(t, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

fn luz([r, g, b]: Cor) -> f32 {
    let l = |c: u8| { let c = c as f32 / 255.0; if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } };
    0.2126 * l(r) + 0.7152 * l(g) + 0.0722 * l(b)
}

/// Clareia só o que falta para o nome se ler no fundo mais claro em que aparece.
/// A página faz a mesma conta.
pub fn legivel(c: Cor) -> Cor {
    let mistura = |n: u32| c.map(|x| (x as u32 + (255 - x as u32) * n / 20) as u8);
    (0..=20).map(mistura).find(|m| (luz(*m) + 0.05) / (luz(FUNDO) + 0.05) >= 4.5).unwrap_or([255; 3])
}

/// O roxo do chapéu do mago.
pub const TEMA_PADRAO: Cor = [0x70, 0x20, 0x90];
/// Fundo dos painéis.
const PAINEL: Cor = [0x17, 0x14, 0x1c];

fn contraste(a: Cor, b: Cor) -> f32 {
    (luz(a).max(luz(b)) + 0.05) / (luz(a).min(luz(b)) + 0.05)
}

fn escurecida(c: Cor, n: u32) -> Cor {
    c.map(|x| (x as u32 - x as u32 * n / 40) as u8)
}

/// Da cor escolhida para o app ou para a sala, os tons em que ela aparece: fundo de
/// botão, ele sob o ponteiro, linhas e texto, e o que se escreve por cima dela. O
/// botão tem a cor exata, a menos que ela sumisse no painel: quem muda para se ler é
/// o texto, branco ou preto. A página faz a mesma conta.
pub fn tons(c: Cor) -> [Cor; 4] {
    if c == TEMA_PADRAO {
        return [c, [0x86, 0x30, 0xaa], [0xc1, 0x8a, 0xe0], [255; 3]];
    }
    let claro = |c: Cor, n: u32| c.map(|x| (x as u32 + (255 - x as u32) * n / 40) as u8);
    let cheio = (0..=40).map(|n| claro(c, n)).find(|m| contraste(*m, PAINEL) >= 1.6).unwrap_or(TEMA_PADRAO);
    let preto = luz(cheio) > 0.17;
    // Sob o ponteiro ele clareia, a menos que isso o confundisse com o texto ou não se visse.
    let vivo = if luz(cheio) > if preto { 0.7 } else { 0.1 } { escurecida(cheio, 4) } else { claro(cheio, 4) };
    [cheio, vivo, legivel(c), if preto { [0; 3] } else { [255; 3] }]
}

/// O tom escuro da cor, para o que se marca com texto branco por cima.
pub fn apagada(c: Cor) -> Cor {
    (0..=40).map(|n| escurecida(c, n)).find(|m| contraste(*m, [255; 3]) >= 5.5).unwrap_or(TEMA_PADRAO)
}

#[derive(PartialEq)]
pub struct Retrato {
    pub hash: String,
    pub jpeg: Vec<u8>,
    /// 256×256, para a tela.
    pub rgb: Vec<u8>,
}

/// Aparece no registro e na saída dos testes; os bytes não ajudariam ninguém.
impl std::fmt::Debug for Retrato {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}", self.hash)
    }
}

/// O que se aceita como nome de avatar vindo da sala.
pub fn e_hash(h: &str) -> bool {
    h.len() == 32 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl Retrato {
    /// Confere tamanho e medidas antes de decodificar: pode vir de outra pessoa.
    pub fn de_jpeg(jpeg: Vec<u8>) -> Result<Self> {
        if jpeg.len() > BYTES_MAX {
            bail!("avatar grande demais");
        }
        let d = ImageReader::with_format(Cursor::new(&jpeg), ImageFormat::Jpeg).into_decoder()?;
        if d.dimensions() != (LADO, LADO) {
            bail!("avatar com outras medidas");
        }
        let rgb = DynamicImage::from_decoder(d)?.into_rgb8().into_raw();
        let hash = Sha256::digest(&jpeg)[..16].iter().map(|b| format!("{b:02x}")).collect();
        Ok(Self { hash, jpeg, rgb })
    }

    pub fn de_base64(t: &str) -> Result<Self> {
        if t.len() > BYTES_MAX * 4 / 3 + 4 {
            bail!("avatar grande demais");
        }
        Self::de_jpeg(STANDARD.decode(t)?)
    }

    pub fn em_base64(&self) -> String {
        STANDARD.encode(&self.jpeg)
    }

    /// O quadrado de lado `lado` a partir de `(x, y)`, reduzido ou ampliado.
    pub fn recortar(i: &DynamicImage, x: u32, y: u32, lado: u32) -> Result<Self> {
        let lado = lado.min(i.width()).min(i.height()).max(1);
        let (x, y) = (x.min(i.width() - lado), y.min(i.height() - lado));
        let q = i.crop_imm(x, y, lado, lado).resize_exact(LADO, LADO, FilterType::Lanczos3).into_rgba8();
        let q = RgbImage::from_fn(LADO, LADO, |x, y| {
            let [r, g, b, a] = q.get_pixel(x, y).0;
            let sobre = |c: u8, f: u8| ((c as u32 * a as u32 + f as u32 * (255 - a as u32) + 127) / 255) as u8;
            image::Rgb([sobre(r, FUNDO[0]), sobre(g, FUNDO[1]), sobre(b, FUNDO[2])])
        });
        // Uma foto comum fica em 20 KB já na primeira; só ruído puro passa disso.
        for qualidade in [88, 70, 50, 30, 10] {
            let mut v = vec![];
            q.write_with_encoder(JpegEncoder::new_with_quality(&mut v, qualidade))?;
            if v.len() <= BYTES_MAX {
                return Self::de_jpeg(v);
            }
        }
        Err(anyhow!("não consegui reduzir esta imagem"))
    }
}

/// Abre a imagem escolhida, já de pé: foto de celular traz a rotação à parte.
pub fn abrir(p: &std::path::Path) -> Result<DynamicImage> {
    if std::fs::metadata(p)?.len() > ARQUIVO_MAX {
        bail!("o arquivo passa de 64 MB");
    }
    ler(std::fs::read(p)?)
}

pub fn ler(bytes: Vec<u8>) -> Result<DynamicImage> {
    let mut r = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    if r.format().is_none() {
        bail!("não reconheci a imagem; use PNG, JPG, WebP, GIF ou BMP");
    }
    let mut limites = image::Limits::default();
    (limites.max_image_width, limites.max_image_height) = (Some(16384), Some(16384));
    r.limits(limites);
    let mut d = r.into_decoder()?;
    let de_pe = d.orientation()?;
    let mut i = DynamicImage::from_decoder(d)?;
    i.apply_orientation(de_pe);
    Ok(i)
}

#[cfg(test)]
pub fn de_teste(cor: [u8; 3]) -> Retrato {
    let i = RgbImage::from_fn(300, 300, |x, y| image::Rgb(if (x as i32 - 150).pow(2) + (y as i32 - 120).pow(2) < 3000 { [240, 220, 200] } else { cor }));
    Retrato::recortar(&i.into(), 0, 0, 300).unwrap()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn recorta_o_quadrado_pedido_em_256() {
        // Quatro cores, uma em cada quarto; o recorte pega só a de baixo, à direita.
        let i: DynamicImage = RgbImage::from_fn(1000, 600, |x, y| image::Rgb([if x < 500 { 0 } else { 250 }, if y < 300 { 0 } else { 250 }, 0])).into();
        let r = Retrato::recortar(&i, 600, 350, 200).unwrap();
        assert_eq!(r.rgb.len(), 256 * 256 * 3);
        assert!(r.rgb.chunks(3).all(|p| p[0] > 240 && p[1] > 240 && p[2] < 15));
        // Fora da imagem, encosta na borda em vez de falhar.
        assert!(Retrato::recortar(&i, 5000, 5000, 5000).is_ok());
        assert!(Retrato::recortar(&DynamicImage::new_rgb8(1, 1), 0, 0, 9).is_ok());
        let vazio = Retrato::recortar(&DynamicImage::new_rgba8(20, 20), 0, 0, 20).unwrap();
        assert!(vazio.rgb.iter().zip(FUNDO.iter().cycle()).all(|(a, b)| a.abs_diff(*b) < 4), "o transparente ganha o fundo");
    }

    #[test]
    fn cor_escura_clareia_e_a_clara_fica() {
        assert_eq!(legivel([0xc1, 0x8a, 0xe0]), [0xc1, 0x8a, 0xe0]);
        for c in [[0, 0, 0], [0, 0, 255], [0x70, 0x20, 0x90]] {
            assert!((luz(legivel(c)) + 0.05) / (luz(FUNDO) + 0.05) >= 4.5);
        }
        let r = Rosto { avatar: String::new(), cor: Some([1, 0xab, 0xff]) };
        assert_eq!(r.cor_em_texto(), "01abff");
        assert_eq!(Rosto::da_sala(&serde_json::json!({"cor": "01abff", "av": "../x"})), r);
        assert_eq!(Rosto::da_sala(&serde_json::json!({"cor": "+1abff"})), Rosto::default());
    }

    #[test]
    fn qualquer_tema_se_le() {
        let passos = [0u8, 40, 90, 128, 170, 220, 255];
        for r in passos {
            for g in passos {
                for b in passos {
                    let [cheio, vivo, claro, sobre] = tons([r, g, b]);
                    assert!(contraste(cheio, sobre) >= 4.4 && contraste(vivo, sobre) >= 4.4, "{r} {g} {b}: {cheio:?} {vivo:?} {sobre:?}");
                    assert!(cheio == [r, g, b] || contraste([r, g, b], PAINEL) < 1.6, "{r} {g} {b}: a cor aplicada é a escolhida");
                    assert!(contraste(apagada([r, g, b]), [255; 3]) >= 5.4);
                    assert!(contraste(cheio, PAINEL) >= 1.55 && contraste(claro, FUNDO) >= 4.5 && vivo != cheio, "{r} {g} {b}: {cheio:?}");
                }
            }
        }
        assert_eq!(tons(TEMA_PADRAO)[2], [0xc1, 0x8a, 0xe0]);
        // A página confere estas mesmas em testes/avatar.mjs.
        println!("{:?} {:?}", tons([0x7f, 0xd8, 0x8a]), tons([0, 0, 0]));
    }

    #[test]
    fn cabe_numa_mensagem_ate_com_ruido() {
        let i: DynamicImage = RgbImage::from_fn(256, 256, |_, _| image::Rgb(rand::random())).into();
        let r = Retrato::recortar(&i, 0, 0, 256).unwrap();
        assert!(r.jpeg.len() <= BYTES_MAX);
        assert!(e_hash(&r.hash) && !e_hash("x") && !e_hash(&"Z".repeat(32)));
        assert_eq!(Retrato::de_base64(&r.em_base64()).unwrap(), r);
    }

    #[test]
    fn avatar_de_outra_pessoa_so_vale_nas_medidas_certas() {
        let mut v = vec![];
        RgbImage::new(4000, 4000).write_with_encoder(JpegEncoder::new_with_quality(&mut v, 1)).unwrap();
        let v = v[..v.len().min(BYTES_MAX)].to_vec();
        assert!(Retrato::de_jpeg(v).unwrap_err().to_string().contains("medidas"), "recusado antes de decodificar");
        assert!(Retrato::de_jpeg(vec![0; BYTES_MAX + 1]).is_err() && Retrato::de_jpeg(b"oi".to_vec()).is_err() && Retrato::de_base64("***").is_err());
    }

    #[test]
    fn foto_deitada_de_celular_abre_de_pe() {
        // Um EXIF mínimo dizendo "gire 90 graus", logo depois do início do JPEG.
        let mut v = vec![];
        RgbImage::new(40, 20).write_with_encoder(JpegEncoder::new(&mut v)).unwrap();
        let exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        let mut com = v[..2].to_vec();
        com.extend([0xff, 0xe1, 0, exif.len() as u8 + 2]);
        com.extend(exif);
        com.extend(&v[2..]);
        let i = ler(com).unwrap();
        assert_eq!((i.width(), i.height()), (20, 40));
        assert!(ler(b"isto nao e uma imagem".to_vec()).unwrap_err().to_string().contains("não reconheci"));
    }
}
