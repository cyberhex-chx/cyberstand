use super::{pecas::*, rosto::{botao_outra_cor, paleta}, App};
use crate::{
    aba,
    atualizar::{self, Estado},
    discord,
    plataforma::Janela,
    sala::{Evento, Painel},
};
use eframe::egui::{self, Frame, Margin, Ui};
use std::sync::atomic::Ordering;

const LEVE: &str = "Oferecer uma segunda qualidade, mais leve";

fn secao(ui: &mut Ui, titulo: &str, conteudo: impl FnOnce(&mut Ui)) {
    ui.add_space(14.0);
    ui.label(forte(titulo, 18.0));
    Frame::new().fill(CARVAO).corner_radius(CANTO).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 14.0;
        conteudo(ui);
    });
}

/// Nome e explicação à esquerda, controle à direita, alinhados pelo meio.
fn linha(ui: &mut Ui, nome: &str, explica: &str, controle: impl FnOnce(&mut Ui)) {
    // O texto vem antes, então usa a largura que o controle teve no quadro anterior.
    let id = ui.scope_id().with(("controle", nome));
    let largura = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(150.0);
    ui.horizontal(|ui| {
        let texto = (ui.available_width() - largura - 16.0).max(80.0);
        ui.allocate_ui_with_layout(egui::vec2(texto, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(texto);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add(egui::Label::new(nome).wrap());
            if !explica.is_empty() {
                paragrafo(ui, explica);
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let direita = ui.max_rect().right();
            controle(ui);
            let agora = direita - ui.min_rect().left();
            if (agora - largura).abs() > 0.5 {
                ui.data_mut(|d| d.insert_temp(id, agora));
                ui.ctx().request_repaint();
            }
        });
    });
}

impl App {
    /// Resolução, quadros e qualidade. Aparece no seletor e nos ajustes.
    pub(super) fn qualidade_de_envio(&mut self, ui: &mut Ui, p: &Painel) {
        let antes = self.qualidade();
        let caixa = |ui: &mut Ui, nome: &str, atual: String, opcoes: &mut dyn FnMut(&mut Ui)| {
            let r = egui::ComboBox::from_id_salt(nome).width(84.0).selected_text(atual).show_ui(ui, |ui| opcoes(ui)).response;
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, nome));
            r.on_hover_text(nome);
        };
        ui.horizontal(|ui| {
            let c = &mut self.cfg;
            caixa(ui, "Resolução", format!("{}p", c.altura_max), &mut |ui| {
                for a in [720, 1080, 1440, 2160] {
                    ui.selectable_value(&mut c.altura_max, a, format!("{a}p"));
                }
            });
            caixa(ui, "Quadros por segundo", format!("{} fps", c.fps), &mut |ui| {
                for f in [30, 60, 120] {
                    ui.selectable_value(&mut c.fps, f, format!("{f} fps"));
                }
            });
            caixa(ui, "Qualidade", format!("{} Mbps", c.kbps / 1000), &mut |ui| {
                for m in [3, 5, 8, 10, 15, 20, 30] {
                    ui.selectable_value(&mut c.kbps, m * 1000, format!("{m} Mbps"));
                }
            });
        });
        if self.qualidade() != antes {
            self.salvar();
            if let Some(j) = &p.no_ar {
                let _ = self.tx.send(Evento::Transmitir(j.clone(), self.qualidade()));
            }
        }
    }

    pub(super) fn chave_do_cursor(&mut self, ui: &mut Ui) {
        if chave(ui, &mut self.cfg.cursor, "Mostrar o cursor").changed() {
            crate::plataforma::CURSOR.store(self.cfg.cursor, Ordering::Relaxed);
            self.salvar();
        }
    }

    /// Aparece no seletor. Vale na hora, também para o que já está no ar.
    pub(super) fn escolha_dos_rabiscos(&mut self, ui: &mut Ui, estreito: bool) {
        let nome = "Deixar rabiscarem na minha tela";
        let explica = if estreito { "" } else { "Quem assiste desenha por cima dela. Num jogo, prefira o modo janela sem borda." };
        linha(ui, nome, explica, |ui| {
            let antes = (self.cfg.rabiscos, self.cfg.rabiscos_somem);
            chave(ui, &mut self.cfg.rabiscos, nome);
            if self.cfg.rabiscos {
                let somem = "Os rabiscos somem em";
                let r = egui::ComboBox::from_id_salt("somem").width(64.0).selected_text(format!("{} s", self.cfg.rabiscos_somem)).show_ui(ui, |ui| {
                    for s in crate::riscos::PRAZOS {
                        ui.selectable_value(&mut self.cfg.rabiscos_somem, s, format!("{s} s"));
                    }
                }).response;
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, somem));
                r.on_hover_text(somem);
                if !estreito {
                    ui.label(fraco("Somem em"));
                }
            }
            if antes != (self.cfg.rabiscos, self.cfg.rabiscos_somem) {
                self.mudar_rabiscos();
            }
        });
    }

    /// Vale já para a transmissão atual, se ela for de um navegador.
    pub(super) fn chave_da_aba(&mut self, ui: &mut Ui, p: &Painel) {
        if chave(ui, &mut self.cfg.som_da_aba, "Só o som de uma aba").changed() {
            aba::LIGADO.store(self.cfg.som_da_aba, Ordering::Relaxed);
            self.salvar();
            if p.no_ar.as_ref().is_some_and(|j| aba::navegador(j) == Some(true)) {
                self.mesa.refazer_escolhida();
            }
        }
    }

    fn secao_dos_atalhos(&mut self, ui: &mut Ui) {
        use crate::atalhos::{self, Tecla, TODAS};
        // Esperando a tecla: a combinação entra, Esc desiste.
        if let Some(a) = self.gravando_tecla {
            let nova = ui.input_mut(|i| {
                let achada = i.events.iter().find_map(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers: m, .. } => Some((*key, *m)),
                    _ => None,
                });
                if achada.is_some() {
                    i.events.retain(|e| !matches!(e, egui::Event::Key { .. }));
                }
                achada
            });
            if let Some((k, m)) = nova {
                let t = Tecla { ctrl: m.ctrl, alt: m.alt, shift: m.shift, tecla: k.name().into() };
                let livre = !self.cfg.teclas.iter().any(|(b, x)| *b != a && *x == t);
                if k == egui::Key::Escape || (t.serve() && livre) {
                    self.gravando_tecla = None;
                    if k != egui::Key::Escape {
                        self.cfg.teclas.insert(a, t);
                        self.salvar();
                    }
                    self.reservar_atalhos();
                }
            }
        }
        secao(ui, "Atalhos com o jogo na frente", |ui| {
            if cfg!(windows) {
                linha(ui, "Usar atalhos", "Funcionam com qualquer programa na frente. Enquanto o app está aberto, só ele recebe essas teclas.", |ui| {
                    if chave(ui, &mut self.cfg.atalhos, "Usar atalhos").changed() {
                        self.gravando_tecla = None;
                        self.salvar();
                        self.reservar_atalhos();
                    }
                });
                if !self.cfg.atalhos {
                    return;
                }
            }
            #[cfg(windows)]
            let ocupadas = atalhos::ocupadas();
            #[cfg(not(windows))]
            let ocupadas: Vec<atalhos::Acao> = vec![];
            for a in TODAS {
                let Some(t) = self.cfg.teclas.get(&a).cloned() else { continue };
                let gravando = self.gravando_tecla == Some(a);
                let explica = match () {
                    _ if gravando => "Aperte as teclas: uma de função, ou outra junto com Ctrl ou Alt. Esc desiste.",
                    _ if ocupadas.contains(&a) => "Outro programa já usa estas teclas. Escolha outras.",
                    _ => "",
                };
                linha(ui, a.nome(), explica, |ui| {
                    let r = secundario(ui, None, &if gravando { "Esperando…".into() } else { t.texto() });
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {}", a.nome(), t.texto())));
                    if r.on_hover_text("Trocar as teclas").clicked() {
                        self.gravando_tecla = (!gravando).then_some(a);
                        // Soltas enquanto se escolhe, para poderem ser apertadas aqui.
                        self.reservar_atalhos();
                    }
                });
            }
            #[cfg(not(windows))]
            {
                let pasta = dirs::config_dir().unwrap_or_default().join("hypr");
                let lua = pasta.join("hyprland.lua").exists();
                let app = atualizar::appimage().or_else(|| std::env::current_exe().ok()).unwrap_or_default();
                let linhas: Vec<String> = self.cfg.teclas.iter().map(|(a, t)| atalhos::para_o_hyprland(*a, t, &app.to_string_lossy(), lua)).collect();
                linha(ui, "Pôr no Hyprland", "No Linux é o sistema que cuida das teclas: cole estas linhas no fim da configuração do Hyprland. Ao trocar uma tecla aqui, cole de novo.", |ui| {
                    if secundario(ui, None, "Copiar as linhas").clicked() {
                        ui.ctx().copy_text(linhas.join("\n") + "\n");
                    }
                });
            }
        });
    }

    fn reservar_atalhos(&self) {
        #[cfg(windows)]
        crate::atalhos::reservar(if self.cfg.atalhos && self.gravando_tecla.is_none() { self.cfg.teclas.clone() } else { Default::default() });
    }

    pub(super) fn pagina_ajustes(&mut self, ui: &mut Ui, p: &Painel) {
        self.titulo(ui, "Ajustes", "");
        secao(ui, "Transmissão", |ui| {
            let n = p.pessoas.iter().filter(|x| x.assistindo).count().max(1) as u32;
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.label("Resolução, quadros e qualidade");
                self.qualidade_de_envio(ui, p);
                paragrafo(ui, format!("Com {n} assistindo, usa até {} Mbps do seu upload.", n * self.cfg.kbps / 1000));
            });
            let l = crate::leve::qualidade(self.qualidade());
            let mega = format!("{:.1}", l.kbps as f32 / 1000.0).replace('.', ",");
            let explica = format!("Codifica também em {}p, a {} fps e até {mega} Mbps. Quem está perdendo pacotes passa para ela sozinho, sem piorar a imagem dos outros, e qualquer um pode pedi-la. Pesa mais no seu computador enquanto alguém a usa.", l.altura_max, l.fps);
            linha(ui, LEVE, &explica, |ui| {
                if chave(ui, &mut self.cfg.leve, LEVE).changed() {
                    self.salvar();
                    let _ = self.tx.send(Evento::OferecerLeve(self.cfg.leve));
                }
            });
            linha(ui, "Mostrar o cursor", "Quem assiste vê o ponteiro do seu mouse. Vale na hora.", |ui| self.chave_do_cursor(ui));
            linha(ui, "Navegador: só o som de uma aba", "Uma janelinha do próprio navegador pergunta qual. Desligado, vai o som de todas as abas e janelas dele.", |ui| self.chave_da_aba(ui, p));
            linha(ui, "Sugerir transmitir o jogo aberto", "Quando você abre um jogo, ele aparece no canto para transmitir com um clique. A lista de jogos e os ícones vêm do Discord, que só vê qual ícone foi pedido.", |ui| {
                if chave(ui, &mut self.cfg.sugerir_jogo, "Sugerir transmitir o jogo aberto").changed() {
                    self.mudou_sugerir_jogo();
                }
            });
            linha(ui, "Transmissão de teste", "Envia uma imagem animada e um tom baixo, sem capturar nada.", |ui| {
                if secundario(ui, None, "Testar").clicked() {
                    let _ = self.tx.send(Evento::Transmitir(Janela::de_teste(), self.qualidade()));
                }
            });
        });
        secao(ui, "Pessoas", |ui| self.ajustes_das_pessoas(ui));
        secao(ui, "Aparência", |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.label("Cor do app");
                let largura = ui.available_width().min(400.0);
                paleta(ui, &mut self.cfg.tema, &mut self.outra_cor_do_tema, largura, (Some(crate::retrato::TEMA_PADRAO), "Padrão"));
                ui.horizontal_wrapped(|ui| {
                    if self.cfg.tema.is_some() && secundario(ui, None, "Restaurar a cor padrão").clicked() {
                        (self.cfg.tema, self.outra_cor_do_tema) = (None, None);
                    }
                    botao_outra_cor(ui, self.cfg.tema, &mut self.outra_cor_do_tema);
                });
                if self.cor_da_sala(p).is_some() {
                    paragrafo(ui, "Agora está valendo a cor da sala em que você está. A sua volta quando você sair dela, ou desligando a opção abaixo.");
                }
            });
            linha(ui, "Usar a cor da sala", "Quando quem criou a sala escolheu uma cor para ela, o app a usa enquanto você estiver lá.", |ui| {
                if chave(ui, &mut self.cfg.tema_da_sala, "Usar a cor da sala").changed() {
                    self.salvar();
                }
            });
        });
        secao(ui, "Clipes", |ui| {
            linha(ui, "Guardar os últimos 30 segundos", "Do que você transmite e do que assiste, para salvar em vídeo o que acabou de acontecer. Fica só na memória, e vai para o disco quando você pede.", |ui| {
                if chave(ui, &mut self.cfg.clipes, "Guardar os últimos 30 segundos").changed() {
                    crate::clipe::LIGADO.store(self.cfg.clipes, Ordering::Relaxed);
                    self.salvar();
                }
            });
            linha(ui, "Pasta dos clipes", "Em Vídeos, cyberspace.", |ui| {
                if secundario(ui, None, "Abrir a pasta").clicked() {
                    match crate::clipe::pasta() {
                        Ok(p) => crate::registro::mostrar(&p),
                        Err(e) => self.painel.lock().unwrap().aviso = Some(format!("{e:#}")),
                    }
                }
            });
        });
        self.secao_dos_atalhos(ui);
        secao(ui, "Assistir", |ui| {
            linha(ui, "Nivelar o volume", "Aumenta sozinho o som de quem transmite baixo e segura o de quem transmite alto. O volume de cada um continua valendo por cima.", |ui| {
                if chave(ui, &mut self.cfg.nivelar, "Nivelar o volume").changed() {
                    crate::nivelador::LIGADO.store(self.cfg.nivelar, Ordering::Relaxed);
                    self.salvar();
                }
            });
            linha(ui, "Mostrar a latência", "Quanto a imagem demora da tela do amigo até a sua, no canto de cada vídeo.", |ui| {
                if chave(ui, &mut self.cfg.latencia, "Mostrar a latência").changed() {
                    self.salvar();
                }
            });
        });
        if discord::aplicativo().is_some() {
            secao(ui, "Discord", |ui| {
                let antes = (self.cfg.discord, self.cfg.discord_entrar);
                linha(ui, "Mostrar minha atividade", "O que você está transmitindo ou vendo aparece no seu perfil, com um botão para baixar o cyberspace.", |ui| {
                    chave(ui, &mut self.cfg.discord, "Mostrar minha atividade no Discord");
                });
                if self.cfg.discord {
                    linha(ui, "Botão para entrar na minha sala", "Só aparece enquanto você está em uma sala sua, sem senha. Quem puder ver sua atividade pode entrar, e quem entra pode ver seu endereço IP. Para barrar depois, troque o código da sala.", |ui| {
                        chave(ui, &mut self.cfg.discord_entrar, "Botão para entrar na minha sala");
                    });
                }
                if antes != (self.cfg.discord, self.cfg.discord_entrar) {
                    self.salvar();
                }
            });
        }
        secao(ui, "Avisos sonoros", |ui| {
            linha(ui, "Tocar os avisos", "Quando você começa ou encerra a transmissão, quando alguém entra ou sai dela e quando outra pessoa fica ao vivo. Só você os ouve.", |ui| {
                if chave(ui, &mut self.cfg.sons, "Tocar os avisos").changed() {
                    crate::avisos::LIGADOS.store(self.cfg.sons, Ordering::Relaxed);
                    self.salvar();
                }
            });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.horizontal(|ui| {
                    ui.label("Volume");
                    ui.spacing_mut().slider_width = 160.0;
                    let r = deslizante(ui, egui::Slider::new(&mut self.cfg.sons_volume, 10..=200).step_by(10.0).suffix("%"));
                    r.widget_info(|| egui::WidgetInfo::slider(true, self.cfg.sons_volume as f64, "Volume dos avisos"));
                    if r.changed() {
                        crate::avisos::VOLUME.store(self.cfg.sons_volume, Ordering::Relaxed);
                    }
                    if r.drag_stopped() || r.lost_focus() {
                        self.salvar();
                    }
                });
                ui.label("Ouvir cada um");
                ui.horizontal_wrapped(|ui| {
                    for (a, nome) in crate::avisos::TODOS {
                        if secundario(ui, Some(super::icones::Icone::Som), nome).clicked() {
                            crate::avisos::ouvir(a);
                        }
                    }
                });
            });
        });
        secao(ui, "Atualizações", |ui| {
            if atualizar::pela_loja() {
                linha(ui, &format!("Versão {}", atualizar::VERSAO), "Instalada pela Microsoft Store, que cuida das atualizações.", |_| {});
                return;
            }
            linha(ui, "Atualizar sozinho", "Baixa a versão nova e instala quando você fechar o app.", |ui| {
                if chave(ui, &mut self.cfg.atualizar, "Atualizar sozinho").changed() {
                    self.atualiza_sozinho.store(self.cfg.atualizar, Ordering::Relaxed);
                    self.salvar();
                }
            });
            let e = self.atualizacao.lock().unwrap().clone();
            let parado = matches!(e, Estado::EmDia | Estado::Falhou(_));
            let t = match e {
                Estado::Procurando => "Procurando…".into(),
                Estado::Baixando(v) => format!("Baixando a {v}…"),
                Estado::Falhou(e) => format!("Não consegui procurar: {e}"),
                Estado::Pronta(v) => format!("A {v} já foi baixada e entra quando você fechar o app."),
                Estado::Manual(v) => format!("A {v} está disponível, mas esta cópia não se atualiza sozinha."),
                Estado::EmDia => String::new(),
            };
            linha(ui, &format!("Versão {}", atualizar::VERSAO), &t, |ui| {
                ui.add_enabled_ui(parado, |ui| {
                    if secundario(ui, None, "Procurar agora").clicked() {
                        if let Some(a) = &self.atualizador {
                            a.procurar_agora();
                        }
                    }
                });
            });
        });
        secao(ui, "Algo deu errado?", |ui| {
            linha(ui, "Registro do app", "Um arquivo de texto com o que o app fez e os erros que deu, para mandar a quem cuida dele. Vai sem links de sala, nomes, endereços IP ou títulos de janelas.", |ui| {
                if secundario(ui, None, "Salvar arquivo").clicked() {
                    self.salvar_registro();
                }
                if secundario(ui, None, "Copiar").clicked() {
                    ui.ctx().copy_text(crate::registro::relatorio());
                    self.registro_salvo = Some("Copiado. É só colar na conversa.".into());
                }
            });
            if let Some(r) = &self.registro_salvo {
                paragrafo(ui, r);
            }
        });
        secao(ui, "Avançado", |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                let nome = ui.label("Endereço da página da sala").id;
                paragrafo(ui, "Só mude se você publicou uma cópia da página. Vazio usa a oficial.");
                let r = ui.add(egui::TextEdit::singleline(&mut self.cfg.pagina).hint_text(crate::config::PAGINA).desired_width(f32::INFINITY));
                if r.labelled_by(nome).lost_focus() {
                    self.salvar();
                }
            });
        });
        ui.add_space(20.0);
    }
}
