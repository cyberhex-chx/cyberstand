//! Câmeras: listar e transmitir uma delas, sozinha ou no canto da imagem, igual
//! nos dois sistemas. Só a imagem: o som dela nunca é aberto por aqui.

use super::{codificar_da_memoria, tamanho_de_saida, Janela, Qualidade};
use crate::canto::Quadro;
use anyhow::{anyhow, bail, Result};
use gst::prelude::*;

/// Prefixo do id quando o que se transmite é uma câmera.
pub const CAMERA: &str = "camera:";

/// Câmera simulada, para conferir o pacote onde não há câmera nenhuma.
pub const CAMERA_DE_TESTE: &str = "camera:teste";

const PROVEDOR: &str = if cfg!(windows) { "mfdeviceprovider" } else { "v4l2deviceprovider" };

fn dispositivos() -> Vec<gst::Device> {
    let Some(p) = gst::DeviceProviderFactory::by_name(PROVEDOR) else { return vec![] };
    let mut v: Vec<gst::Device> = p.devices().into_iter().filter(|d| d.has_classes("Video/Source")).collect();
    // Placas de TV e afins aparecem como câmera sem oferecer formato nenhum.
    v.retain(|d| d.caps().is_some_and(|c| !formatos(&c).is_empty()));
    v
}

fn id(d: &gst::Device) -> String {
    let onde = d.properties().and_then(|p| ["device.path", "api.v4l2.path"].iter().find_map(|c| p.get::<String>(*c).ok()));
    format!("{CAMERA}{}", onde.unwrap_or_else(|| d.display_name().into()))
}

/// Consulta os aparelhos sem ligar nenhum.
pub fn cameras() -> Vec<Janela> {
    dispositivos().iter().map(|d| Janela { id: id(d), titulo: d.display_name().into(), app: "Câmera".into(), pid: 0 }).collect()
}

#[derive(Clone, Debug, PartialEq)]
struct Formato {
    jpeg: bool,
    largura: i32,
    altura: i32,
    /// O maior que a câmera faz neste tamanho.
    fps: gst::Fraction,
}

fn formatos(caps: &gst::Caps) -> Vec<Formato> {
    let maior = |s: &gst::StructureRef| -> Option<gst::Fraction> {
        let v = s.value("framerate").ok()?;
        if let Ok(f) = v.get::<gst::Fraction>() {
            Some(f)
        } else if let Ok(l) = v.get::<gst::List>() {
            l.iter().filter_map(|f| f.get::<gst::Fraction>().ok()).max_by(|a, b| quadros(*a).total_cmp(&quadros(*b)))
        } else {
            v.get::<gst::FractionRange>().ok().map(|r| r.max())
        }
    };
    let mut v = vec![];
    for (s, recursos) in caps.iter_with_features() {
        let jpeg = s.name() == "image/jpeg";
        if !jpeg && (s.name() != "video/x-raw" || !(recursos.is_empty() || recursos.contains("memory:SystemMemory"))) {
            continue;
        }
        // Drivers que aceitam qualquer tamanho dão um intervalo.
        let medida = |n: &str, ideal: i32| {
            s.get::<i32>(n).ok().or_else(|| s.get::<gst::IntRange<i32>>(n).ok().map(|r| ideal.clamp(r.min(), r.max())))
        };
        if let (Some(largura), Some(altura), Some(fps)) = (medida("width", 1280), medida("height", 720), maior(s)) {
            if largura > 0 && altura > 0 && quadros(fps) >= 1.0 {
                v.push(Formato { jpeg, largura, altura, fps });
            }
        }
    }
    v
}

fn quadros(f: gst::Fraction) -> f64 {
    f.numer() as f64 / f.denom().max(1) as f64
}

/// Muitas câmeras só passam de 5 quadros por segundo em alta resolução usando
/// JPEG. Primeiro a fluidez, depois o tamanho, e cru quando dá no mesmo.
fn melhor(formatos: &[Formato], q: Qualidade) -> Option<Formato> {
    let nota = |f: &Formato| {
        let fps = quadros(f.fps).round().min(q.fps.min(30) as f64) as i32;
        let altura = f.altura.min(q.altura_max as i32);
        (fps, altura, -(f.altura - altura), quadros(f.fps).round().min(q.fps as f64) as i32, !f.jpeg, f.largura)
    };
    formatos.iter().max_by_key(|f| nota(f)).cloned()
}

pub fn montar_camera(j: &Janela, q: Qualidade) -> Result<gst::Bin> {
    if j.id == CAMERA_DE_TESTE {
        return montar(simulada(true)?, &SIMULADA, q);
    }
    let d = dispositivos().into_iter().find(|d| id(d) == j.id).ok_or_else(|| anyhow!("a câmera não está mais ligada"))?;
    let f = melhor(&formatos(&d.caps().unwrap_or_else(gst::Caps::new_empty)), q).ok_or_else(|| anyhow!("a câmera não oferece um formato conhecido"))?;
    crate::anotar!("câmera: {}x{} {:.0} fps {}", f.largura, f.altura, quadros(f.fps), if f.jpeg { "jpeg" } else { "cru" });
    montar(d.create_element(Some("camera"))?, &f, q)
}

fn montar(camera: gst::Element, f: &Formato, q: Qualidade) -> Result<gst::Bin> {
    let fps = (quadros(f.fps).round() as u32).clamp(1, q.fps.max(1));
    let (l, a) = tamanho_de_saida(f.largura as u32, f.altura as u32, q.altura_max);
    let bin = gst::parse::bin_from_description(
        &format!(
            "capsfilter name=formato caps=\"{},width={},height={},framerate={}/{}\" ! {} \
             queue max-size-buffers=2 max-size-time=0 max-size-bytes=0 leaky=downstream ! \
             videoconvert ! videoscale add-borders=true ! videorate drop-only=true ! \
             video/x-raw,format=NV12,width={l},height={a},framerate=[1/1,{fps}/1],pixel-aspect-ratio=1/1,\
             interlace-mode=(string){{progressive,interleaved,mixed,fields}} ! {}",
            if f.jpeg { "image/jpeg" } else { "video/x-raw" },
            f.largura,
            f.altura,
            f.fps.numer(),
            f.fps.denom(),
            if f.jpeg { "jpegdec !" } else { "" },
            codificar_da_memoria(Qualidade { fps, ..q })?
        ),
        true,
    )?;
    let entrada = bin.by_name("formato").unwrap();
    // A entrada solta vira a da câmera; só a saída do bin fica para fora.
    if let Some(p) = bin.static_pad("sink") {
        bin.remove_pad(&p)?;
    }
    bin.add(&camera)?;
    if camera.link(&entrada).is_err() {
        bail!("a câmera recusou o formato que ela mesma anunciou");
    }
    Ok(bin)
}

/// BGRA na memória comum, que os dois sistemas sabem desenhar por cima do resto.
pub fn formato_do_canto(tamanho: Option<(u32, u32)>) -> gst::Caps {
    let c = gst::Caps::builder("video/x-raw").field("format", "BGRA").field("pixel-aspect-ratio", gst::Fraction::new(1, 1));
    match tamanho {
        Some((l, a)) => c.field("width", l as i32).field("height", a as i32).build(),
        None => c.build(),
    }
}

/// Abre a câmera para o canto da imagem. O elemento `tamanho` regula o que sai.
pub fn camera_do_canto(j: &Janela, chegou: impl Fn(Quadro) + Send + 'static, falhou: impl Fn(String) + Send + Sync + 'static) -> Result<gst::Pipeline> {
    let (camera, f) = if j.id == CAMERA_DE_TESTE {
        (gst::parse::bin_from_description("videotestsrc is-live=true pattern=green ! video/x-raw,format=I420,width=640,height=480,framerate=30/1 ! jpegenc", true)?.upcast(), SIMULADA)
    } else {
        let d = dispositivos().into_iter().find(|d| id(d) == j.id).ok_or_else(|| anyhow!("a câmera não está mais ligada"))?;
        let f = melhor(&formatos(&d.caps().unwrap_or_else(gst::Caps::new_empty)), Qualidade { altura_max: 720, fps: 30, kbps: 0 }).ok_or_else(|| anyhow!("a câmera não oferece um formato conhecido"))?;
        (d.create_element(Some("camera"))?, f)
    };
    let p = gst::parse::launch(&format!(
        "capsfilter name=formato caps=\"{},width={},height={},framerate={}/{}\" ! queue max-size-buffers=1 max-size-time=0 max-size-bytes=0 leaky=downstream ! \
         {} videoconvert ! videoscale ! capsfilter name=tamanho ! appsink name=saida sync=false max-buffers=1 drop=true",
        if f.jpeg { "image/jpeg" } else { "video/x-raw" },
        f.largura,
        f.altura,
        f.fps.numer(),
        f.fps.denom(),
        if f.jpeg { "jpegdec !" } else { "" },
    ))?
    .downcast::<gst::Pipeline>()
    .map_err(|_| anyhow!("pipeline"))?;
    p.by_name("tamanho").unwrap().set_property("caps", formato_do_canto(None));
    p.by_name("saida").unwrap().downcast::<gst_app::AppSink>().unwrap().set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |s| {
                let s = s.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                let (Some(b), Some(i)) = (s.buffer(), s.caps().and_then(|c| gst_video::VideoInfo::from_caps(c).ok())) else { return Ok(gst::FlowSuccess::Ok) };
                let Ok(m) = b.map_readable() else { return Ok(gst::FlowSuccess::Ok) };
                let (l, passo) = (i.width() as usize * 4, i.stride()[0] as usize);
                let pixels = m.chunks(passo).take(i.height() as usize).flat_map(|x| &x[..l]).copied().collect();
                if let Ok(q) = Quadro::novo(pixels, i.width(), i.height()) {
                    chegou(q);
                }
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    p.add(&camera)?;
    camera.link(&p.by_name("formato").unwrap())?;
    p.bus().unwrap().set_sync_handler(move |_, m| {
        if let gst::MessageView::Error(e) = m.view() {
            falhou(format!("{} ({:?})", e.error(), e.debug()));
        }
        gst::BusSyncReply::Drop
    });
    if p.set_state(gst::State::Playing).is_err() {
        let _ = p.set_state(gst::State::Null);
        bail!("não abriu");
    }
    Ok(p)
}

const SIMULADA: Formato = Formato { jpeg: true, largura: 640, altura: 480, fps: gst::Fraction::new_raw(30, 1) };

fn simulada(jpeg: bool) -> Result<gst::Element> {
    let (cor, fim) = if jpeg { ("I420", "jpegenc") } else { ("YUY2", "identity") };
    let d = format!("videotestsrc is-live=true ! video/x-raw,format={cor},width=640,height=480,framerate=30/1 ! {fim}");
    Ok(gst::parse::bin_from_description(&d, true)?.upcast())
}

#[cfg(test)]
mod testes {
    use super::*;

    fn caps(t: &str) -> gst::Caps {
        gst::init().unwrap();
        t.parse().unwrap()
    }
    const Q: Qualidade = Qualidade { altura_max: 1080, fps: 60, kbps: 4000 };

    #[test]
    fn prefere_fluidez_e_depois_tamanho() {
        // Uma webcam comum: cru lento em alta, JPEG rápido.
        let c = caps(
            "video/x-raw,format=YUY2,width=1920,height=1080,framerate=5/1; video/x-raw,format=YUY2,width=640,height=480,framerate={30/1,15/1}; \
             image/jpeg,width=1920,height=1080,framerate={15/1,30/1}; image/jpeg,width=1280,height=720,framerate=60/1; \
             video/x-raw(memory:DMABuf),width=3840,height=2160,framerate=60/1",
        );
        let f = melhor(&formatos(&c), Q).unwrap();
        assert_eq!((f.jpeg, f.altura, f.fps), (true, 1080, gst::Fraction::new(30, 1)));
        let f = melhor(&formatos(&c), Qualidade { altura_max: 720, ..Q }).unwrap();
        assert_eq!((f.jpeg, f.altura, f.fps), (true, 720, gst::Fraction::new(60, 1)));
        let f = melhor(&formatos(&c), Qualidade { altura_max: 480, ..Q }).unwrap();
        assert_eq!((f.jpeg, f.altura), (false, 480));
    }

    #[test]
    fn aceita_intervalos_e_ignora_o_que_nao_serve() {
        let f = formatos(&caps("video/x-raw,width=[16,4096],height=[16,2160],framerate=[0/1,60/1]; video/x-h264,width=1920,height=1080,framerate=30/1"));
        assert_eq!(f, [Formato { jpeg: false, largura: 1280, altura: 720, fps: gst::Fraction::new(60, 1) }]);
        assert!(melhor(&[], Q).is_none());
    }

    /// O caminho inteiro até o H.264, com uma câmera de mentira em cada formato.
    #[test]
    fn camera_vira_h264() {
        gst::init().unwrap();
        for jpeg in [false, true] {
            let f = Formato { jpeg, ..SIMULADA };
            let bin = montar(simulada(jpeg).unwrap(), &f, Qualidade { altura_max: 360, fps: 30, kbps: 1000 }).unwrap();
            let p = gst::Pipeline::new();
            let saida = gst_app::AppSink::builder().sync(false).caps(&caps("video/x-h264")).build();
            p.add_many([bin.upcast_ref::<gst::Element>(), saida.upcast_ref()]).unwrap();
            bin.link(&saida).unwrap();
            p.set_state(gst::State::Playing).unwrap();
            let s = (0..10).map(|_| saida.try_pull_sample(gst::ClockTime::from_seconds(10)).expect("sem quadros")).last().unwrap();
            let c = s.caps().unwrap().structure(0).unwrap().to_owned();
            p.set_state(gst::State::Null).unwrap();
            assert_eq!((c.get::<i32>("width").unwrap(), c.get::<i32>("height").unwrap()), (480, 360), "jpeg {jpeg}");
        }
    }
}
