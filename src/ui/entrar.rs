//! Entrar na sala de outra pessoa, por link ou pelas últimas visitadas.

use super::{icones::Icone, pecas::*, App, Pagina};
use crate::{
    config::Recente,
    sala::{Evento, Painel},
};
use eframe::egui::{self, Ui};
use std::time::{SystemTime, UNIX_EPOCH};

const GUARDADAS: usize = 6;

fn hoje() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn ha_quanto(quando: u64, agora: u64) -> String {
    match agora.saturating_sub(quando) {
        s if s < 3600 => "há pouco".into(),
        s if s < 86_400 => format!("há {} h", s / 3600),
        s if s < 172_800 => "há 1 dia".into(),
        s => format!("há {} dias", s / 86_400),
    }
}

impl App {
    /// Vai para a sala do link e a guarda entre as recentes. Falso se não é código nem link.
    pub(super) fn entrar_em(&mut self, link: &str) -> bool {
        let Ok((segredo, _)) = self.cfg.ler_link(link) else { return false };
        let propria = segredo == self.cfg.segredo;
        if !propria {
            let antiga = self.cfg.recentes.iter().position(|r| r.segredo == segredo).map(|i| self.cfg.recentes.remove(i));
            let nomes = antiga.map(|a| a.nomes).unwrap_or_default();
            self.cfg.recentes.insert(0, Recente { segredo, link: link.trim().into(), nomes, quando: hoje() });
            self.cfg.recentes.truncate(GUARDADAS);
            self.salvar();
        }
        if !propria || self.painel.lock().unwrap().visita.is_some() {
            let _ = self.tx.send(Evento::Entrar((!propria).then(|| link.trim().into())));
        }
        self.pagina = Pagina::Sala;
        true
    }

    /// Guarda quem estava lá, que é como se reconhece uma sala depois.
    pub(super) fn lembrar_nomes(&mut self, p: &Painel) {
        let Some(s) = &p.visita else { return };
        let mut nomes: Vec<String> = p.transmissoes.iter().map(|t| &t.quem).chain(p.pessoas.iter().map(|x| &x.nome)).filter(|n| !n.trim().is_empty()).cloned().collect();
        nomes.sort();
        nomes.dedup();
        nomes.truncate(4);
        let Some(r) = self.cfg.recentes.iter_mut().find(|r| r.segredo == *s) else { return };
        // Gente saindo não apaga o que já sabemos.
        if nomes.len() > r.nomes.len() || (nomes.len() == r.nomes.len() && nomes != r.nomes) {
            r.nomes = nomes;
            self.salvar();
        }
    }

    pub(super) fn pagina_entrar(&mut self, ui: &mut Ui, p: &Painel) {
        self.titulo(ui, "Entrar em outra sala", "Digite o código da sala ou cole o link que seu amigo mandou. Dá para assistir e também transmitir lá.");
        let mut ir = None;
        ui.horizontal(|ui| {
            let campo = egui::TextEdit::singleline(&mut self.convidado).hint_text("Código ou link da sala").margin(egui::Margin::symmetric(12, 9)).desired_width(ui.available_width() - 90.0);
            let r = ui.add(campo);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Código ou link da sala do amigo"));
            if r.changed() {
                self.link_ruim = false;
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (principal(ui, None, "Entrar").clicked() || enter) && !self.convidado.trim().is_empty() {
                ir = Some(self.convidado.clone());
            }
        });
        if self.link_ruim {
            aviso(ui, "Não reconheci esse código ou link. O código tem 10 letras e números, como k7m2p-9xq4t.");
        }
        if p.no_ar.is_some() {
            paragrafo(ui, "Você está transmitindo: a transmissão sai desta sala e passa a aparecer na outra.");
        }
        if p.visita.is_some() {
            ui.add_space(8.0);
            faixa(ui, GRAFITE, |ui| {
                ui.label(forte("Você está na sala de um amigo", 15.5));
                if secundario(ui, Some(Icone::Voltar), "Voltar para a minha sala").clicked() {
                    let _ = self.tx.send(Evento::Entrar(None));
                    self.pagina = Pagina::Sala;
                }
            });
        }
        if !self.cfg.recentes.is_empty() {
            ui.add_space(18.0);
            ui.label(forte("Salas recentes", 18.0));
            let (mut esquecer, agora) = (None, hoje());
            for (i, r) in self.cfg.recentes.iter().enumerate() {
                let aqui = p.visita.as_ref() == Some(&r.segredo);
                faixa(ui, if aqui { LILAS } else { CARVAO }, |ui| {
                    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 42.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if so_icone(ui, Icone::Fechar, "Esquecer esta sala", false).clicked() {
                            esquecer = Some(i);
                        }
                        if aqui {
                            ui.label(fraco("Você está aqui"));
                        } else if secundario(ui, None, "Entrar de novo").clicked() {
                            ir = Some(r.link.clone());
                        }
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            let nome = if r.nomes.is_empty() { "Sala de um amigo".into() } else { r.nomes.join(", ") };
                            ui.add(egui::Label::new(forte(nome, 15.5)).truncate());
                            ui.label(fraco(ha_quanto(r.quando, agora)));
                        });
                    });
                });
            }
            if let Some(i) = esquecer {
                self.cfg.recentes.remove(i);
                self.salvar();
            }
        }
        if let Some(l) = ir {
            if self.entrar_em(&l) {
                self.convidado.clear();
            } else {
                self.link_ruim = true;
            }
        }
    }
}
