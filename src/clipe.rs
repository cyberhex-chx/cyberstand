//! Os últimos segundos da nossa transmissão ou da que assistimos, para salvar o lance que acabou de
//! acontecer. Guarda na memória o que já foi codificado para a sala, então não
//! pesa no jogo; só ao salvar alguma coisa vai para o disco.

use anyhow::{anyhow, bail, ensure, Context, Result};
use gst::prelude::*;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};

/// Se guardamos os últimos segundos. Vale na hora.
pub static LIGADO: AtomicBool = AtomicBool::new(false);

pub const DURACAO: gst::ClockTime = gst::ClockTime::from_seconds(30);
/// Um vídeo só pode começar num quadro inteiro. Mais seguidos, pesariam na rede.
const ENTRE_CHAVES: gst::ClockTime = gst::ClockTime::from_seconds(10);

#[derive(Default)]
struct Fita {
    video: VecDeque<gst::Sample>,
    audio: VecDeque<gst::Sample>,
    ultima_chave: Option<gst::ClockTime>,
}

fn hora(s: &gst::Sample) -> gst::ClockTime {
    s.buffer().and_then(|b| b.pts()).unwrap_or_default()
}

/// Guardar o original prenderia por meio minuto a memória do codificador.
fn copiar(s: &gst::Sample) -> Option<gst::Sample> {
    let b = s.buffer()?.copy_deep().ok()?;
    Some(gst::Sample::builder().buffer(&b).caps_if_some(s.caps_owned().as_ref()).build())
}

fn e_chave(s: &gst::Sample) -> bool {
    s.buffer().is_some_and(|b| !b.flags().contains(gst::BufferFlags::DELTA_UNIT))
}

/// Uma por captura: trocar o que se transmite começa outra.
#[derive(Default)]
pub struct Gravador(Mutex<Fita>);

impl Gravador {
    /// Devolve verdadeiro quando está na hora de pedir um quadro inteiro.
    pub fn video(&self, s: &gst::Sample) -> bool {
        let mut f = self.0.lock().unwrap();
        if !LIGADO.load(Ordering::Relaxed) {
            *f = Fita::default();
            return false;
        }
        // Outro formato não cabe no mesmo arquivo.
        if f.video.back().is_some_and(|u| u.caps() != s.caps()) {
            f.video.clear();
        }
        let agora = hora(s);
        if e_chave(s) {
            f.ultima_chave = Some(agora);
            let limite = agora.saturating_sub(DURACAO);
            // O começo é o quadro inteiro mais novo que ainda cobre o tempo todo.
            if let Some(n) = f.video.iter().rposition(|v| e_chave(v) && hora(v) <= limite) {
                f.video.drain(..n);
            }
        } else if f.video.is_empty() {
            return true;
        }
        let Some(copia) = copiar(s) else { return false };
        f.video.push_back(copia);
        // Codificador que ignora o pedido de quadro inteiro: não deixa crescer.
        if f.video.front().is_some_and(|v| agora.saturating_sub(hora(v)) > DURACAO * 3) {
            *f = Fita::default();
            return true;
        }
        let inicio = f.video.front().map(hora).unwrap_or(agora);
        while f.audio.front().is_some_and(|a| hora(a) < inicio) {
            f.audio.pop_front();
        }
        f.ultima_chave.is_none_or(|u| agora.saturating_sub(u) >= ENTRE_CHAVES)
    }

    pub fn audio(&self, s: &gst::Sample) {
        if LIGADO.load(Ordering::Relaxed) {
            let Some(copia) = copiar(s) else { return };
            let mut f = self.0.lock().unwrap();
            f.audio.push_back(copia);
            while f.audio.front().is_some_and(|a| hora(s).saturating_sub(hora(a)) > DURACAO * 3) {
                f.audio.pop_front();
            }
        }
    }

    /// Grava o que há em `arquivo`. Pode demorar; não chame da interface.
    pub fn salvar(&self, arquivo: &Path) -> Result<gst::ClockTime> {
        let (video, audio) = {
            let f = self.0.lock().unwrap();
            let fim = f.video.back().map(hora).unwrap_or_default();
            // Entre os quadros inteiros guardados, o último que ainda dá 30 s.
            let de = f.video.iter().rposition(|v| e_chave(v) && hora(v) <= fim.saturating_sub(DURACAO)).unwrap_or(0);
            let video: Vec<_> = f.video.iter().skip(de).cloned().collect();
            let inicio = video.first().map(hora).unwrap_or_default();
            (video, f.audio.iter().filter(|a| hora(a) >= inicio && hora(a) <= fim).cloned().collect::<Vec<_>>())
        };
        static UM_POR_VEZ: Mutex<()> = Mutex::new(());
        let _vez = UM_POR_VEZ.lock().unwrap_or_else(|e| e.into_inner());
        ensure!(video.len() > 1, "ainda não há nada guardado; espere alguns segundos");
        // Ninguém vê o arquivo pela metade.
        let parcial = arquivo.with_extension("parcial");
        let r = escrever(&video, &audio, &parcial).and_then(|d| {
            std::fs::rename(&parcial, arquivo)?;
            Ok(d)
        });
        if r.is_err() {
            let _ = std::fs::remove_file(&parcial);
        }
        r
    }
}

/// AAC, que todo programa e celular tocam; sem codificador, vai o Opus mesmo.
fn som() -> String {
    let tem = |n: &&str| gst::ElementFactory::find(n).is_some();
    match ["mfaacenc", "fdkaacenc", "voaacenc", "avenc_aac"].iter().find(|n| tem(n)) {
        Some(aac) => format!("opusdec ! audioconvert ! audioresample ! audio/x-raw,rate=48000,channels=2 ! {aac} bitrate=192000 ! aacparse"),
        None => "opusparse".into(),
    }
}

fn escrever(video: &[gst::Sample], audio: &[gst::Sample], arquivo: &Path) -> Result<gst::ClockTime> {
    let com_som = if audio.is_empty() { String::new() } else { format!("appsrc name=a format=time max-bytes=0 ! {} ! queue max-size-time=0 max-size-bytes=0 max-size-buffers=0 ! m.", som()) };
    let p = gst::parse::launch(&format!(
        "mp4mux name=m faststart=true ! filesink name=f \
         appsrc name=v format=time max-bytes=0 ! h264parse ! video/x-h264,stream-format=avc,alignment=au ! queue max-size-time=0 max-size-bytes=0 max-size-buffers=0 ! m. {com_som}"
    ))?
    .downcast::<gst::Pipeline>()
    .map_err(|_| anyhow!("pipeline"))?;
    p.by_name("f").unwrap().set_property("location", arquivo.to_str().context("caminho estranho")?);
    let inicio = hora(&video[0]);
    let fim = hora(&video[video.len() - 1]).saturating_sub(inicio);
    for (nome, partes) in [("v", video), ("a", audio)] {
        let Some(fonte) = p.by_name(nome).and_then(|e| e.downcast::<gst_app::AppSrc>().ok()) else { continue };
        fonte.set_caps(partes[0].caps_owned().as_ref());
        for (i, s) in partes.iter().enumerate() {
            let Some(mut b) = s.buffer_owned() else { continue };
            let t = hora(s).saturating_sub(inicio);
            let r = b.make_mut();
            r.set_pts(t);
            // Não há quadros fora de ordem: as duas horas são a mesma.
            r.set_dts(t);
            r.set_duration(partes.get(i + 1).map(|s| hora(s).saturating_sub(inicio).saturating_sub(t)));
            fonte.push_buffer(b)?;
        }
        fonte.end_of_stream()?;
    }
    let terminar = || {
        p.set_state(gst::State::Playing)?;
        match p.bus().unwrap().timed_pop_filtered(gst::ClockTime::from_seconds(60), &[gst::MessageType::Eos, gst::MessageType::Error]).as_ref().map(|m| m.view()) {
            Some(gst::MessageView::Eos(_)) => Ok(fim),
            Some(gst::MessageView::Error(e)) => bail!("{}", e.error()),
            _ => bail!("demorou demais para gravar"),
        }
    };
    let r = terminar();
    let _ = p.set_state(gst::State::Null);
    r
}

pub fn pasta() -> Result<PathBuf> {
    let p = dirs::video_dir().or_else(dirs::home_dir).context("não achei a pasta Vídeos")?.join("cyberstand");
    std::fs::create_dir_all(&p)?;
    Ok(p)
}

/// `Vídeos/cyberstand/Elden Ring 2026-12-28 21-30-05.mp4`
pub fn novo_arquivo(app: &str) -> Result<PathBuf> {
    Ok(pasta()?.join(format!("{} {}.mp4", nome_de_arquivo(app), crate::registro::hora("%Y-%m-%d %H-%M-%S"))))
}

fn nome_de_arquivo(app: &str) -> String {
    let n: String = app.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).take(60).collect();
    let n = n.split_whitespace().filter(|p| p.chars().any(|c| c != '.')).collect::<Vec<_>>().join(" ");
    let n = n.trim_matches('.').trim();
    if n.is_empty() { "Clipe".into() } else { n.into() }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Transmissão acelerada: vídeo H.264 e Opus de verdade, carimbados à mão.
    fn gravar(g: &Gravador, segundos: u64) -> u32 {
        let q = crate::plataforma::Qualidade { altura_max: 90, fps: 10, kbps: 200 };
        let enc = if gst::ElementFactory::find("openh264enc").is_some() { crate::plataforma::openh264(q).unwrap() } else { "x264enc name=enc tune=zerolatency key-int-max=1024".into() };
        let p = gst::parse::launch(&format!(
            "videotestsrc num-buffers={} pattern=ball ! video/x-raw,width=160,height=90,framerate=10/1 ! {enc} ! h264parse config-interval=-1 ! \
             video/x-h264,stream-format=byte-stream,alignment=au ! appsink name=v sync=false max-buffers=1 \
             audiotestsrc num-buffers={} samplesperbuffer=480 ! audio/x-raw,rate=48000,channels=2 ! {} ! appsink name=a sync=false max-buffers=1",
            segundos * 10,
            segundos * 100,
            crate::plataforma::OPUS
        ))
        .unwrap()
        .downcast::<gst::Pipeline>()
        .unwrap();
        let s = |n: &str| p.by_name(n).unwrap().downcast::<gst_app::AppSink>().unwrap();
        let (v, a) = (s("v"), s("a"));
        p.set_state(gst::State::Playing).unwrap();
        let mut pedidos = 0;
        while let Ok(x) = v.pull_sample() {
            let ate = hora(&x);
            if g.video(&x) {
                pedidos += 1;
                v.send_event(gst_video::UpstreamForceKeyUnitEvent::builder().all_headers(true).build());
            }
            while let Some(y) = a.try_pull_sample(gst::ClockTime::from_seconds(2)) {
                g.audio(&y);
                if hora(&y) >= ate {
                    break;
                }
            }
        }
        p.set_state(gst::State::Null).unwrap();
        pedidos
    }

    #[test]
    fn guarda_so_os_ultimos_segundos_e_salva_um_video_que_abre() {
        gst::init().unwrap();
        LIGADO.store(true, Ordering::Relaxed);
        let g = Gravador::default();
        let d = std::env::temp_dir().join(format!("cyberstand-clipe-{:x}.mp4", rand::random::<u64>()));
        assert!(g.salvar(&d).is_err() && !d.exists(), "sem nada guardado, nada de arquivo vazio");
        assert!(gravar(&g, 75) >= 3, "sem pedir quadros inteiros a fita cresceria para sempre");
        {
            let f = g.0.lock().unwrap();
            let guardado = hora(f.video.back().unwrap()) - hora(f.video.front().unwrap());
            assert!(e_chave(&f.video[0]) && guardado >= DURACAO && guardado <= DURACAO + ENTRE_CHAVES * 3, "{guardado}");
            assert!(hora(&f.audio[0]) >= hora(&f.video[0]));
        }
        let dura = g.salvar(&d).unwrap();
        assert!(dura >= DURACAO && dura <= DURACAO + ENTRE_CHAVES * 2, "{dura}");
        // Abre e decodifica do começo ao fim, com as duas trilhas.
        let p = gst::parse::launch(&format!(
            "filesrc name=f ! qtdemux name=d d.video_0 ! queue ! h264parse ! {} ! appsink name=v sync=false d.audio_0 ! queue ! fakesink sync=false",
            ["openh264dec", "avdec_h264"].iter().find(|n| gst::ElementFactory::find(n).is_some()).unwrap()
        ))
        .unwrap()
        .downcast::<gst::Pipeline>()
        .unwrap();
        p.by_name("f").unwrap().set_property("location", d.to_str().unwrap());
        p.set_state(gst::State::Playing).unwrap();
        let v = p.by_name("v").unwrap().downcast::<gst_app::AppSink>().unwrap();
        let mut quadros = 0;
        while v.pull_sample().is_ok() {
            quadros += 1;
        }
        assert!(p.bus().unwrap().pop_filtered(&[gst::MessageType::Error]).is_none());
        p.set_state(gst::State::Null).unwrap();
        assert!((quadros as i64 - (dura.mseconds() / 100) as i64).abs() <= 3, "{quadros} quadros em {dura}");
        std::fs::remove_file(&d).unwrap();
        LIGADO.store(false, Ordering::Relaxed);
    }

    #[test]
    fn nome_do_jogo_vira_nome_de_arquivo() {
        assert_eq!(nome_de_arquivo("NieR:Automata™"), "NieR Automata™");
        assert_eq!(nome_de_arquivo("../../x"), "x");
        assert_eq!(nome_de_arquivo("..."), "Clipe");
    }
}
