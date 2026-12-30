//! Uma janela transparente, sempre por cima e do tamanho dos riscos. Fora das
//! capturas de tela, para quem assiste não os ver em dobro.

use super::{olhar, Mudou, Tamanho, PASSO};
use crate::{
    plataforma::{lugar_na_tela, Janela},
    riscos::{encaixe, Lousa, Tela},
};
use anyhow::Result;
use std::{
    ffi::c_void,
    sync::atomic::{AtomicBool, Ordering},
};
use windows::{
    core::w,
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM},
        Graphics::Gdi::{
            CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW, RegisterClassW, SetWindowDisplayAffinity, SetWindowPos, ShowWindow, UpdateLayeredWindow,
            HWND_TOPMOST, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE, WNDCLASSW, WS_EX_LAYERED,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
};

unsafe extern "system" fn responder(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// A janela é da thread que a criou.
struct Janelinha(HWND);

impl Janelinha {
    fn nova(fora_da_captura: bool) -> Result<Self> {
        unsafe {
            // Já registrada por outra transmissão, a chamada só falha.
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(responder), lpszClassName: w!("cyberstand-rabiscos"), ..Default::default() });
            let estilo = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            let h = CreateWindowExW(estilo, w!("cyberstand-rabiscos"), w!("Rabiscos do cyberstand."), WS_POPUP, 0, 0, 1, 1, None, None, None, None)?;
            if fora_da_captura {
                // Antes do Windows 10 2004 não há como; os riscos caem no mesmo lugar.
                let _ = SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE);
            }
            Ok(Self(h))
        }
    }

    /// Mostra `dados`, em BGRA, com o canto em `x` e `y`.
    fn mostrar(&self, dados: &[u8], [x, y]: [i32; 2], l: i32, a: i32) -> Result<()> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: l, biHeight: -a, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let r = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).and_then(|b| {
                std::ptr::copy_nonoverlapping(dados.as_ptr(), bits as *mut u8, dados.len());
                let antes = SelectObject(dc, b.into());
                let mistura = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                let r = UpdateLayeredWindow(self.0, None, Some(&POINT { x, y }), Some(&SIZE { cx: l, cy: a }), Some(dc), Some(&POINT::default()), COLORREF(0), Some(&mistura), ULW_ALPHA);
                SelectObject(dc, antes);
                let _ = DeleteObject(b.into());
                r
            });
            let _ = DeleteDC(dc);
            r?;
            let _ = ShowWindow(self.0, SW_SHOWNOACTIVATE);
            // O jogo pode ter se posto por cima depois.
            let _ = SetWindowPos(self.0, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        Ok(())
    }

    fn esconder(&self) {
        let _ = unsafe { ShowWindow(self.0, SW_HIDE) };
    }

    /// Sem ler as mensagens, o Windows a daria por travada.
    fn mensagens(&self) {
        unsafe {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, Some(self.0), 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
    }
}

impl Drop for Janelinha {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

pub fn rodar(j: &Janela, lousa: &Lousa, video: &Tamanho, parar: &AtomicBool) -> Result<()> {
    desenhar(j, lousa, video, parar, true)
}

fn desenhar(j: &Janela, lousa: &Lousa, video: &Tamanho, parar: &AtomicBool, fora_da_captura: bool) -> Result<()> {
    let (mut janela, mut versao, mut onde) = (None::<Janelinha>, 0, None);
    while !parar.load(Ordering::Relaxed) {
        std::thread::sleep(PASSO);
        if let Some(w) = &janela {
            w.mensagens();
        }
        let mudou = match olhar(lousa, &mut versao) {
            Mudou::Vazia => {
                (janela, onde) = (None, None);
                continue;
            }
            m => matches!(m, Mudou::Sim),
        };
        let agora = lugar_na_tela(j);
        if !mudou && agora == onde {
            continue;
        }
        onde = agora;
        let q = lousa.lock().unwrap();
        let desenho = agora.and_then(|r| {
            let [x, y, l, a] = r.map(|v| v as i32);
            let lugar = encaixe(video.ler(), r);
            let c = q.caixa(lugar, [x, y, x + l, y + a])?;
            let (l, a) = ((c[2] - c[0]) as usize, (c[3] - c[1]) as usize);
            let mut dados = vec![0; l * a * 4];
            q.pintar(&mut Tela { dados: &mut dados, origem: [c[0], c[1]], largura: l, altura: a }, lugar);
            Some((dados, [c[0], c[1]], l as i32, a as i32))
        });
        drop(q);
        match desenho {
            Some((dados, canto, l, a)) => {
                if janela.is_none() {
                    janela = Some(Janelinha::nova(fora_da_captura)?);
                }
                janela.as_ref().unwrap().mostrar(&dados, canto, l, a)?;
            }
            None => {
                if let Some(w) = &janela {
                    w.esconder();
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::{plataforma, riscos};
    use std::{sync::Arc, time::Duration};
    use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};

    fn cor_da_tela(x: i32, y: i32) -> u32 {
        unsafe {
            let dc = GetDC(None);
            let c = GetPixel(dc, x, y).0;
            ReleaseDC(None, dc);
            c
        }
    }

    #[test]
    fn rabisco_aparece_na_tela_mas_nao_na_captura() {
        let tela = plataforma::listar().unwrap().into_iter().find(|j| j.tela().is_some()).expect("sem monitor");
        let [x, y, l, a] = lugar_na_tela(&tela).unwrap().map(|v| v as i32);
        let meio = || cor_da_tela(x + l / 2, y + a / 2);
        let antes = meio();
        let cor = [250, 10, 120];
        let vista = 250 | 10 << 8 | 120 << 16;
        assert_ne!(antes, vista);
        for fora in [false, true] {
            let (lousa, parar) = (riscos::de_teste(cor), Arc::new(AtomicBool::new(false)));
            let (t, q, p) = (tela.clone(), lousa.clone(), parar.clone());
            let fio = std::thread::spawn(move || desenhar(&t, &q, &Tamanho::default(), &p, fora));
            std::thread::sleep(Duration::from_millis(700));
            let com = meio();
            println!("fora da captura {fora}: antes {antes:06x}, com {com:06x}");
            assert_eq!(com == vista, !fora);
            // Quem desenha apaga: a janelinha vai embora.
            lousa.lock().unwrap().limpar();
            std::thread::sleep(Duration::from_millis(400));
            assert_ne!(meio(), vista);
            parar.store(true, Ordering::Relaxed);
            fio.join().unwrap().unwrap();
        }
    }
}
