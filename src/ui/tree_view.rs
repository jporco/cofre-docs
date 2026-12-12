use super::blocks::{self, Block};
use super::*;

#[derive(Clone, Copy)]
struct Source(Block);
type Move = (Block, Option<Block>, Option<(Block, bool)>);

impl Cofre {
    fn tree_entry(&self, block: Block) -> Option<&Entry> {
        let id = match block {
            Block::Entry(id) | Block::Builtin(id, _) => id,
        };
        self.vault
            .as_ref()?
            .entries
            .get(&id)
            .filter(|e| !e.deleted())
    }
    pub(super) fn tree_panel(&mut self, ui: &mut Ui) {
        let mut roots = self
            .vault
            .as_ref()
            .map(|v| blocks::tree_children(v, None))
            .unwrap_or_default();
        let mut moved = None;
        ui.columns(2, |cols| {
            let max = cols[0].available_height().max(125.);
            cols[0].horizontal(|ui| {
                ui.strong("Pastas e blocos");
                if ui
                    .small_button("+")
                    .on_hover_text("Criar pasta na raiz")
                    .clicked()
                {
                    self.new_folder(None);
                }
            });
            let root = cols[0].add_sized(
                [cols[0].available_width(), 24.],
                egui::Label::new("Raiz do cofre").sense(egui::Sense::click()),
            );
            if root.clicked() {
                self.tree_selected = None;
            }
            if self.dragging
                && let Some(src) = root.dnd_hover_payload::<Source>()
            {
                root.ctx.layer_painter(root.layer_id).rect_stroke(
                    root.rect,
                    3.,
                    egui::Stroke::new(1.5, Color32::LIGHT_BLUE),
                    egui::StrokeKind::Inside,
                );
                if root.dnd_release_payload::<Source>().is_some() {
                    moved = Some((src.0, None, None));
                }
            }
            ScrollArea::vertical()
                .id_salt("pastas-blocos")
                .max_height(max - 52.)
                .show(&mut cols[0], |ui| {
                    for b in roots.drain(..) {
                        self.tree_row(ui, b, None, 0, &mut moved);
                    }
                });
            ScrollArea::vertical()
                .id_salt("pastas-conteudo")
                .max_height(max - 15.)
                .show(&mut cols[1], |ui| self.tree_details(ui));
        });
        if let Some((b, parent, beside)) = moved {
            self.apply_tree_drop(b, parent, beside);
        }
    }
    fn tree_row(
        &mut self,
        ui: &mut Ui,
        b: Block,
        parent: Option<Uuid>,
        depth: usize,
        moved: &mut Option<Move>,
    ) {
        let Some(e) = self.tree_entry(b) else {
            return;
        };
        let (name, color, children) = match b {
            Block::Builtin(_, key) => {
                let (_, title, _) = blocks::LEGACY.iter().find(|x| x.0 == key).unwrap();
                (
                    if key == "notes" && e.get("presentation") == "document" {
                        "Texto".to_owned()
                    } else {
                        (*title).to_owned()
                    },
                    Color32::LIGHT_BLUE,
                    vec![],
                )
            }
            Block::Entry(id) => (
                e.get("name").to_owned(),
                theme::color(e.get("color"), Color32::LIGHT_BLUE),
                blocks::tree_children(self.vault.as_ref().unwrap(), Some(id)),
            ),
        };
        let (id, part) = match b {
            Block::Entry(id) => (id, ""),
            Block::Builtin(id, key) => (id, key),
        };
        let opened = part.is_empty() && self.tree_open.contains(&id);
        let r = ui
            .push_id((id, part), |ui| {
                ui.horizontal(|ui| {
                    ui.add_space((depth as f32 * 15.).min((ui.available_width() - 105.).max(0.)));
                    if !children.is_empty() {
                        if ui.small_button(if opened { "▾" } else { "▸" }).clicked() {
                            if opened {
                                self.tree_open.remove(&id);
                            } else {
                                self.tree_open.insert(id);
                            }
                        }
                    } else {
                        ui.add_space(20.);
                    }
                    let r = ui.add_sized(
                        [ui.available_width().max(70.) - 4., 24.],
                        egui::Button::new(RichText::new(&name).color(color))
                            .selected(self.tree_selected == Some(b))
                            .truncate()
                            .sense(if self.dragging {
                                egui::Sense::click_and_drag()
                            } else {
                                egui::Sense::click()
                            }),
                    );
                    if r.clicked() {
                        self.tree_selected = Some(b);
                        self.shown = None;
                    }
                    r.context_menu(|ui| {
                        if part.is_empty() && ui.button("Nova pasta dentro…").clicked() {
                            self.new_folder(Some(id));
                            ui.close();
                        }
                    });
                    r
                })
            })
            .inner
            .inner;
        if self.dragging && text_labels::active(ui.ctx()).is_none() {
            r.dnd_set_drag_payload(Source(b));
            if let Some(src) = r.dnd_hover_payload::<Source>().filter(|p| p.0 != b)
                && let Some(pos) = ui.ctx().pointer_interact_pos()
            {
                let frac = (pos.y - r.rect.top()) / r.rect.height();
                let inside = (0.27..=0.73).contains(&frac);
                let after = frac >= 0.5;
                let dest = if inside { Some(id) } else { parent };
                let target = if inside {
                    Some(b)
                } else {
                    parent.map(Block::Entry)
                };
                let valid = match src.0 {
                    Block::Entry(source) => {
                        blocks::tree_parent_ok(self.vault.as_ref().unwrap(), source, dest)
                    }
                    Block::Builtin(_, _) => {
                        blocks::tree_parent_path_ok(self.vault.as_ref().unwrap(), None, dest)
                    }
                };
                if valid {
                    let p = r.ctx.layer_painter(r.layer_id);
                    let stroke = egui::Stroke::new(2., Color32::LIGHT_BLUE);
                    if inside {
                        p.rect_stroke(r.rect, 3., stroke, egui::StrokeKind::Inside);
                    } else {
                        let y = if after { r.rect.bottom() } else { r.rect.top() };
                        p.line_segment(
                            [egui::pos2(r.rect.left(), y), egui::pos2(r.rect.right(), y)],
                            stroke,
                        );
                    }
                    if r.dnd_release_payload::<Source>().is_some() {
                        *moved = Some((src.0, target, (!inside).then_some((b, after))));
                    }
                }
            }
        }
        if opened && depth < 200 {
            for ch in children {
                self.tree_row(ui, ch, Some(id), depth + 1, moved);
            }
        }
    }
    fn new_folder(&mut self, parent: Option<Uuid>) {
        let mut e = Entry::new("device", "Novo item", parent, &self.author);
        e.set("presentation", "document", &self.author);
        self.create = Some(e);
    }
    fn tree_details(&mut self, ui: &mut Ui) {
        let Some(b) = self.tree_selected else {
            ui.weak("Selecione um bloco para ver o conteúdo.");
            return;
        };
        let Some(e) = self.tree_entry(b).cloned() else {
            return;
        };
        match b {
            Block::Builtin(_, key) => {
                let (_, label, _) = blocks::LEGACY.iter().find(|x| x.0 == key).unwrap();
                ui.strong(*label);
                self.inline_entry(ui, &e, key, false, false);
            }
            Block::Entry(id) => {
                self.inline_entry(ui, &e, "name", true, false);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("+ Pasta").clicked() {
                        self.new_folder(Some(id));
                    }
                    if ui.button("+ Login").clicked() {
                        self.create_tree_detail(id, "login", "", "Novo login");
                    }
                    ui.menu_button("+ Campo", |ui| {
                        if let Some((format, title)) = Self::field_choices(ui) {
                            self.create_tree_detail(id, "field", format, title);
                            ui.close();
                        }
                    });
                });
                ui.separator();
                match e.get("kind") {
                    "login" => {
                        ui.strong("Usuário");
                        if ui.small_button("Copiar usuário").clicked() {
                            ui.ctx().copy_text(e.get("username").into());
                        }
                        self.inline_entry(ui, &e, "username", false, false);
                        ui.strong("Senha");
                        self.readonly_password(ui, &e);
                    }
                    "field" => {
                        if e.get("field_format") == "password" {
                            self.readonly_password(ui, &e);
                        } else {
                            if ui.small_button("Copiar valor").clicked() {
                                ui.ctx().copy_text(e.get("value").into());
                            }
                            self.inline_entry(ui, &e, "value", false, false);
                        }
                    }
                    _ => {
                        for &(key, label, _) in blocks::LEGACY {
                            if !e.get(key).is_empty() {
                                ui.horizontal(|ui| {
                                    ui.strong(label);
                                    if ui.small_button("Copiar").clicked() {
                                        ui.ctx().copy_text(e.get(key).into());
                                    }
                                });
                                self.inline_entry(ui, &e, key, false, false);
                            }
                        }
                    }
                }
            }
        }
    }
    fn create_tree_detail(&mut self, id: Uuid, kind: &str, format: &str, title: &str) {
        let mut e = Entry::new(kind, title, Some(id), &self.author);
        e.set("field_format", format, &self.author);
        self.create = Some(e);
    }
    pub(super) fn set_tree_view(&mut self, on: bool) {
        self.tree_view = on;
        if let Some(d) = crate::sgc::staging() {
            let _ = std::fs::create_dir_all(&d);
            let p = d.join("preferir-pastas");
            if on {
                let _ = std::fs::write(p, []);
            } else {
                let _ = std::fs::remove_file(p);
            }
        }
        if on && self.tree_selected.is_none() {
            for id in [self.client, self.category, self.item]
                .into_iter()
                .flatten()
            {
                self.tree_open.insert(id);
            }
            self.tree_selected = self
                .item
                .or(self.category)
                .or(self.client)
                .map(Block::Entry);
        }
    }
}
