use super::*;
use crate::model::Field;

impl eframe::App for Cofre {
    fn ui(&mut self, root: &mut Ui, _: &mut eframe::Frame) {
        self.window_size.observe(root.ctx());
        egui::Frame::new()
            .fill(Color32::from_rgb(21, 24, 31))
            .inner_margin(12)
            .show(root, |ui| {
                ui.set_min_size(ui.available_size());
                self.render(ui);
            });
    }
}
impl Cofre {
    fn render(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| !i.events.is_empty()) {
            self.idle = Instant::now();
        }
        if self
            .dismiss_at
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(15))
        {
            self.shown = None;
            self.dismiss_at = None;
        }
        if self
            .copied
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed() >= Duration::from_secs(30))
        {
            self.clear_clip();
        }
        if self.vault.is_some() && self.idle.elapsed() >= Duration::from_secs(300) {
            self.lock();
            self.notice = "Bloqueado por inatividade. Edições não salvas foram descartadas.".into();
        }
        if self.vault.is_some() || self.copied.is_some() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        let close_requested = ctx.input(|i| i.viewport().close_requested());
        if close_requested && (self.has_unsaved_edit() || self.leave.is_some()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.leave = Some(Leave::App);
        }
        let modal = self.heading_edit.is_some()
            || self.recovery_code.is_some()
            || self.file.is_some()
            || self.review.is_some()
            || self.delete.is_some()
            || self.create.is_some()
            || self.leave.is_some();
        let (enter, esc) = if modal || self.draft.is_some() || self.admin.is_some() {
            ctx.input_mut(|i| {
                (
                    i.modifiers.is_none() && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                )
            })
        } else {
            (false, false)
        };
        if !modal {
            if esc && self.draft.is_some() {
                if self.has_unsaved_edit() {
                    self.leave = Some(Leave::Edit);
                } else {
                    self.discard_edit();
                }
            } else if enter && self.draft.is_some() {
                self.save_draft();
            } else if esc && self.admin.is_some() {
                self.admin = None;
            }
        }
        let dialog_keys = modal;
        let modal = modal || self.leave.is_some();
        ui.add_enabled_ui(!modal, |ui| {
            if self.vault.is_none() {
                self.welcome(ui);
            } else {
                self.top(ui);
                ui.separator();
                if self.admin.is_some() {
                    self.administration(ui);
                } else {
                    self.workspace(ui);
                }
            }
        });
        if !self.notice.is_empty() {
            ui.separator();
            ui.label(RichText::new(&self.notice).color(Color32::from_rgb(180, 207, 242)));
        }
        self.dialogs(&ctx, enter && dialog_keys, esc && dialog_keys);
        self.serve_integration(&ctx);
    }
    fn welcome(&mut self, ui: &mut Ui) {
        let local = crate::storage::local_path().and_then(|p| crate::storage::local_exists(&p));
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.22).clamp(32., 130.));
            ui.label(RichText::new("cofre-docs").strong().size(25.));
            ui.add_space(5.);
            ui.label("Cofre pessoal • criptografado • offline");
            ui.add_space(22.);
            match local {
                Ok(true) => {
                    if ui
                        .add_sized([244., 30.], egui::Button::new("Desbloquear cofre"))
                        .clicked()
                    {
                        self.local_action(Mode::Open);
                    }
                    ui.add_space(5.);
                    if crate::storage::local_path().is_ok_and(|p| crate::storage::has_recovery(&p))
                        && ui.link("Esqueci a senha").clicked()
                    {
                        self.local_action(Mode::Recover);
                    }
                    ui.weak("Para importar outra cópia, desbloqueie e abra Arquivo.");
                }
                Ok(false) => {
                    if ui
                        .add_sized([244., 30.], egui::Button::new("Criar meu cofre"))
                        .clicked()
                    {
                        self.local_action(Mode::New);
                    }
                    ui.add_space(5.);
                    if ui
                        .add_sized([244., 26.], egui::Button::new("Importar cofre…"))
                        .clicked()
                    {
                        self.choose_file(Mode::Import);
                    }
                }
                Err(e) => {
                    ui.colored_label(Color32::LIGHT_RED, e.to_string());
                }
            }
            ui.add_space(14.);
            if ui.link("Ver demonstração fictícia").clicked() {
                self.demo();
            }
        });
    }
    fn top(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("cofre-docs").strong().size(17.));
            if self.demo {
                ui.label(RichText::new("DEMONSTRAÇÃO").color(Color32::LIGHT_BLUE));
            } else if let Some(v) = &self.vault {
                ui.weak(format!("Revisão {}", &v.revision.simple().to_string()[..8]))
                    .on_hover_text(format!(
                        "Última alteração: {}",
                        v.modified.with_timezone(&Local).format("%d/%m/%Y %H:%M:%S")
                    ));
            }
            if self.admin.is_some() {
                if ui.button("← Voltar").clicked() {
                    self.admin = None;
                }
                return;
            }
            let changed = ui
                .add(
                    TextEdit::singleline(&mut self.query)
                        .hint_text("Buscar cliente, IP ou procedimento")
                        .desired_width(225.),
                )
                .changed();
            let hits = self.results();
            let n = hits.len();
            if changed {
                self.cursor = 0;
                if let Some(id) = hits.first() {
                    self.jump_to(*id);
                    self.jump = true;
                }
            }
            if !self.query.is_empty() {
                ui.label(if n == 0 {
                    "Sem resultados".into()
                } else {
                    format!("{} / {}", self.cursor.min(n - 1) + 1, n)
                });
                let prev = ui.add_enabled(n > 0, egui::Button::new("‹")).clicked();
                let next = ui.add_enabled(n > 0, egui::Button::new("›")).clicked();
                if prev || next {
                    self.cursor = (self.cursor + n + if prev { n - 1 } else { 1 }) % n;
                    self.jump_to(hits[self.cursor]);
                    self.jump = true;
                }
            }
            let editing = self.draft.is_some();
            let can_edit = !editing && self.item.or(self.category).or(self.client).is_some();
            let edit_key = can_edit && ui.input(|i| i.key_pressed(egui::Key::F2));
            if ui
                .add_enabled(can_edit, egui::Button::new("✎"))
                .on_hover_text("Editar selecionado (F2)")
                .clicked() || edit_key
            {
                self.edit_selected();
            }
            if ui
                .add_enabled(!editing, egui::Button::new("⚙"))
                .on_hover_text("Administração")
                .clicked()
            {
                self.admin = Some(Admin::Clients);
            }
            if self.demo && ui.button("Sair da demonstração").clicked() {
                self.lock();
                return;
            }
            if self.demo {
                return;
            }
            ui.menu_button("Arquivo", |ui| {
                if ui
                    .add_enabled(!editing, egui::Button::new("Exportar backup…"))
                    .clicked()
                {
                    ui.close();
                    self.choose_file(Mode::Export);
                }
                if ui
                    .add_enabled(!editing, egui::Button::new("Importar e sincronizar…"))
                    .clicked()
                {
                    ui.close();
                    self.choose_file(Mode::Merge);
                }
                if crate::storage::local_path().is_ok_and(|p| !crate::storage::has_recovery(&p))
                    && ui.button("Gerar código de recuperação…").clicked()
                {
                    ui.close();
                    self.local_action(Mode::RecoverySetup);
                }
                if ui.button("Esquecer senha neste PC").clicked() {
                    ui.close();
                    self.notice = match crate::keyring::clear() {
                        Ok(()) => "Senha removida do chaveiro. O cofre continua aberto.".into(),
                        Err(_) => "Não consegui remover a senha do chaveiro. Confira no gerenciador de senhas do sistema.".into(),
                    };
                }
                if ui.button("Bloquear").clicked() {
                    ui.close();
                    if self.draft.as_ref().is_some_and(Draft::dirty) {
                        self.leave = Some(Leave::Lock);
                    } else {
                        self.lock();
                    }
                }
            });
        });
    }
    fn workspace(&mut self, ui: &mut Ui) {
        if self.vault.is_none() {
            return;
        }
        let h = (ui.available_height() - 34.).max(310.);
        let (area, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), h), egui::Sense::hover());
        let (cols, failed) = self.columns.layout(ui, area);
        if failed {
            self.notice = "Não foi possível salvar as larguras das colunas.".into();
        }
        let item_heading = self
            .category
            .and_then(|id| self.vault.as_ref()?.entries.get(&id))
            .map(|e| e.get("items_label").trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(self.columns.heading(2))
            .to_owned();
        let clients_heading = self.columns.heading(0).to_owned();
        let categories_heading = self.columns.heading(1).to_owned();
        let mut left = area.left();
        for (i, (kind, title, parent)) in [
            ("client", clients_heading.as_str(), None),
            ("category", categories_heading.as_str(), self.client),
            ("device", item_heading.as_str(), self.category),
        ]
        .into_iter()
        .enumerate()
        {
            let rect =
                egui::Rect::from_min_size(egui::pos2(left, area.top()), egui::vec2(cols[i], h));
            left += cols[i] + super::columns::GAP;
            let mut pane = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(kind)
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(Align::Min)),
            );
            pane.set_clip_rect(pane.clip_rect().intersect(rect));
            if self.draft.is_none() && (kind == "client" || parent.is_some()) {
                let response = pane.interact(
                    rect,
                    pane.scope_id().with("criar-no-fundo"),
                    egui::Sense::click(),
                );
                response.context_menu(|ui| {
                    let label = match kind {
                        "client" => "Adicionar cliente…",
                        "category" => "Adicionar categoria…",
                        _ => "Adicionar item…",
                    };
                    if ui.button(label).clicked() {
                        ui.close();
                        self.new_item(kind, parent);
                    }
                    if kind == "device" && ui.button("Adicionar equipamento…").clicked() {
                        ui.close();
                        self.new_record(parent, true);
                    }
                });
            }
            let ui = &mut pane;
            ui.set_width(cols[i]);
            ui.horizontal(|ui| {
                let heading = ui
                    .add(
                        egui::Label::new(RichText::new(title).strong())
                            .truncate()
                            .sense(egui::Sense::click()),
                    )
                    .on_hover_text(format!(
                        "{title} · duplo clique ou botão direito para renomear"
                    ));
                let mut rename = heading.double_clicked();
                heading.context_menu(|ui| {
                    if ui.button("Renomear coluna…").clicked() {
                        ui.close();
                        rename = true;
                    }
                });
                if rename {
                    self.heading_edit = Some(HeadingEdit {
                        index: i,
                        category: if i == 2 { parent } else { None },
                        value: title.to_owned(),
                    });
                }
                if self.draft.is_none()
                    && (kind == "client" || parent.is_some())
                    && ui.small_button("+").on_hover_text("Adicionar").clicked()
                {
                    self.new_item(kind, parent);
                }
            });
            if i == 0 {
                egui::ComboBox::from_id_salt("ordem")
                    .width(cols[i] - 12.)
                    .selected_text(match self.order {
                        Order::Name => "Nome",
                        Order::Recent => "Última edição",
                        Order::Custom => "Personalizada",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.order, Order::Name, "Nome");
                        ui.selectable_value(&mut self.order, Order::Recent, "Última edição");
                        ui.selectable_value(&mut self.order, Order::Custom, "Personalizada");
                    });
            }
            ui.separator();
            if kind != "client" && parent.is_none() {
                ui.weak("Selecione na coluna anterior.");
                continue;
            }
            ScrollArea::vertical()
                .id_salt(kind)
                .max_height(h - 60.)
                .show(ui, |ui| self.list(ui, kind, parent, cols[i]));
        }
        let rect = egui::Rect::from_min_max(egui::pos2(left, area.top()), area.max);
        let mut pane = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("painel-ficha")
                .max_rect(rect)
                .layout(egui::Layout::top_down(Align::Min)),
        );
        pane.set_clip_rect(pane.clip_rect().intersect(rect));
        let can_add_detail = self.item.is_some_and(|id| {
            self.draft
                .as_ref()
                .and_then(|d| d.items.get(&id))
                .or_else(|| self.vault.as_ref().and_then(|v| v.entries.get(&id)))
                .is_some_and(|e| !e.deleted())
        });
        if !can_add_detail
            && self.draft.is_none()
            && let Some((kind, id)) = self
                .category
                .map(|id| ("category", id))
                .or_else(|| self.client.map(|id| ("client", id)))
        {
            pane.interact(
                rect,
                pane.scope_id().with("editar-cadastro-fundo"),
                egui::Sense::click(),
            )
            .context_menu(|ui| {
                if ui.button("Renomear / editar…").clicked() {
                    ui.close();
                    self.edit_entry(kind, id);
                }
            });
        }
        if can_add_detail {
            let response = pane.interact(
                rect,
                pane.scope_id().with("adicionar-na-ficha"),
                egui::Sense::click(),
            );
            response.context_menu(|ui| {
                if self.draft.is_none() && ui.button("Editar item…").clicked() {
                    ui.close();
                    self.start_edit();
                }
                if ui.button("Adicionar login…").clicked() {
                    ui.close();
                    self.add_detail("login");
                }
                ui.menu_button("Adicionar campo", |ui| {
                    if let Some((format, title)) = Self::field_choices(ui) {
                        ui.close();
                        self.add_typed_detail("field", format, title);
                    }
                });
            });
        }
        if let Some(id) = self.item.filter(|_| self.draft.is_some()) {
            self.edit(&mut pane, id);
        } else {
            ScrollArea::vertical()
                .id_salt("ficha")
                .max_height(h)
                .show(&mut pane, |ui| self.details(ui));
        }
    }
    fn list(&mut self, ui: &mut Ui, kind: &str, parent: Option<Uuid>, width: f32) {
        let rows = self.rows(kind, parent);
        let mut groups: Vec<(String, Vec<_>)> = vec![];
        for row in rows {
            let group = if kind == "client" {
                Uuid::parse_str(&row.3)
                    .ok()
                    .and_then(|id| self.vault.as_ref()?.entries.get(&id))
                    .filter(|e| !e.deleted())
                    .map(|e| e.get("name").to_owned())
                    .unwrap_or_else(|| "Sem tipo".into())
            } else {
                String::new()
            };
            if let Some(g) = groups.iter_mut().find(|g| g.0 == group) {
                g.1.push(row);
            } else {
                groups.push((group, vec![row]));
            }
        }
        let mut move_it = None;
        for (group, rows) in groups {
            if !group.is_empty() {
                ui.weak(group);
            }
            for (id, name, color, _) in rows {
                let selected = match kind {
                    "client" => self.client,
                    "category" => self.category,
                    _ => self.item,
                } == Some(id);
                let fallback = if kind == "device" {
                    self.category
                        .and_then(|id| self.vault.as_ref()?.entries.get(&id))
                        .map(|e| theme::color(e.get("color"), Color32::LIGHT_BLUE))
                        .unwrap_or(Color32::LIGHT_BLUE)
                } else {
                    Color32::LIGHT_BLUE
                };
                let accent = theme::color(&color, fallback);
                let r = ui
                    .horizontal(|ui| {
                        if matches!(self.order, Order::Custom) && self.draft.is_none() {
                            let drag = ui.add(egui::Label::new("⋮⋮").sense(egui::Sense::drag()));
                            drag.dnd_set_drag_payload((kind.to_owned(), parent, id));
                        }
                        let fill = if selected {
                            accent.gamma_multiply(0.17)
                        } else {
                            Color32::TRANSPARENT
                        };
                        let room = (ui.clip_rect().right() - ui.cursor().left() - 5.)
                            .min(width - 8.)
                            .max(36.);
                        ui.add_sized(
                            [room, 24.],
                            egui::Button::new(RichText::new(&name).color(if selected {
                                Color32::WHITE
                            } else {
                                accent
                            }))
                            .wrap()
                            .fill(fill)
                            .stroke(egui::Stroke::new(
                                1.,
                                accent.gamma_multiply(if selected { 0.55 } else { 0.0 }),
                            )),
                        )
                        .on_hover_text(&name)
                    })
                    .inner;
                let mut edit = r.double_clicked();
                if !edit && r.clicked() {
                    self.navigate(kind, id);
                }
                r.context_menu(|ui| {
                    if ui.button("Renomear / editar…").clicked() {
                        ui.close();
                        edit = true;
                    }
                });
                if edit {
                    self.edit_entry(kind, id);
                }
                if selected && self.jump {
                    r.scroll_to_me(Some(Align::Center));
                }
                if let Some(p) = r.dnd_release_payload::<(String, Option<Uuid>, Uuid)>()
                    && p.0 == kind
                    && p.1 == parent
                {
                    move_it = Some((p.2, id));
                }
            }
        }
        if let Some((a, b)) = move_it {
            self.reorder(kind, parent, a, b);
        }
    }
    fn new_item(&mut self, kind: &str, parent: Option<Uuid>) {
        if self.draft.is_some() {
            return;
        }
        if kind == "device" {
            self.new_record(parent, false);
        } else {
            self.create = Some(Entry::new(kind, "Novo item", parent, &self.author));
        }
    }
    fn new_record(&mut self, parent: Option<Uuid>, equipment: bool) {
        if self.draft.is_some() || parent.is_none() {
            return;
        }
        let mut e = Entry::new(
            "device",
            if equipment {
                "Novo equipamento"
            } else {
                "Novo item"
            },
            parent,
            &self.author,
        );
        if !equipment {
            e.set("presentation", "document", &self.author);
        }
        let id = e.id;
        self.item = Some(id);
        self.draft = Some(Draft::new(BTreeMap::from([(id, e)])));
    }
    pub(super) fn icon_button(ui: &mut Ui, icon: &str, tip: &str, enabled: bool) -> egui::Response {
        let response = ui
            .add_enabled(
                enabled,
                egui::Button::new("").min_size(egui::vec2(24., 21.)),
            )
            .on_hover_text(tip);
        let c = response.rect.center();
        let color = ui.style().interact(&response).fg_stroke.color;
        let stroke = egui::Stroke::new(1.25, color);
        let box_at = |x, y, w, h| egui::Rect::from_min_size(c + egui::vec2(x, y), egui::vec2(w, h));
        let paint = ui.painter();
        match icon {
            "paste" => {
                paint.rect_stroke(
                    box_at(-5., -6., 10., 12.),
                    1.,
                    stroke,
                    egui::StrokeKind::Inside,
                );
                paint.rect_filled(box_at(-2.5, -7., 5., 3.), 1., color);
            }
            "eye" | "hide" => {
                paint.line(
                    vec![
                        c + egui::vec2(-7., 0.),
                        c + egui::vec2(-4., -3.5),
                        c + egui::vec2(4., -3.5),
                        c + egui::vec2(7., 0.),
                        c + egui::vec2(4., 3.5),
                        c + egui::vec2(-4., 3.5),
                        c + egui::vec2(-7., 0.),
                    ],
                    stroke,
                );
                paint.circle_filled(c, 1.6, color);
                if icon == "hide" {
                    paint.line_segment([c + egui::vec2(-6., 6.), c + egui::vec2(6., -6.)], stroke);
                }
            }
            _ => {
                paint.rect_stroke(
                    box_at(-6., -6., 9., 10.),
                    1.,
                    stroke,
                    egui::StrokeKind::Inside,
                );
                paint.rect_filled(
                    box_at(-3., -3., 9., 10.),
                    1.,
                    ui.style().interact(&response).bg_fill,
                );
                paint.rect_stroke(
                    box_at(-3., -3., 9., 10.),
                    1.,
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
        }
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip));
        response
    }
    fn detail_line(ui: &mut Ui, label: &str, value: &str, query: &str) {
        Self::detail_line_color(ui, label, value, query, ui.visuals().text_color());
    }
    fn detail_line_color(ui: &mut Ui, label: &str, value: &str, query: &str, color: Color32) {
        if value.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if Self::icon_button(ui, "copy", &format!("Copiar {label}"), true).clicked() {
                ui.ctx().copy_text(value.to_owned());
            }
            ui.add(egui::Label::new(RichText::new(label).strong().color(color)).wrap());
        });
        theme::paint(ui, value, query);
    }
    fn field_choices(ui: &mut Ui) -> Option<(&'static str, &'static str)> {
        for (kind, label) in [
            ("text", "Campo vazio"),
            ("ip", "IP"),
            ("password", "Senha"),
            ("name", "Nome"),
            ("model", "Modelo"),
            ("version", "Versão"),
            ("url", "Link"),
            ("note", "Texto longo"),
        ] {
            if ui.button(label).clicked() {
                return Some((
                    kind,
                    if label == "Campo vazio" {
                        "Novo campo"
                    } else {
                        label
                    },
                ));
            }
        }
        None
    }
    fn field_frame(i: usize, format: &str) -> egui::Frame {
        let fill = match format {
            "password" => Color32::from_rgb(34, 29, 42),
            "ip" => Color32::from_rgb(25, 37, 40),
            _ if i.is_multiple_of(2) => Color32::from_rgb(28, 33, 43),
            _ => Color32::from_rgb(31, 36, 46),
        };
        egui::Frame::new()
            .fill(fill)
            .corner_radius(4)
            .inner_margin(egui::Margin::symmetric(7, 3))
    }
    fn compact_field(
        ui: &mut Ui,
        e: &mut Entry,
        key: &str,
        hint: &str,
        author: &str,
        secret: bool,
        multiline: bool,
    ) -> egui::Response {
        let mut value = Zeroizing::new(e.get(key).to_owned());
        let mut paste = false;
        let r = ui
            .horizontal(|ui| {
                paste = Self::icon_button(ui, "paste", &format!("Colar {hint}"), true).clicked();
                let ed = if multiline {
                    TextEdit::multiline(&mut *value).desired_rows(1).return_key(
                        egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, egui::Key::Enter),
                    )
                } else {
                    TextEdit::singleline(&mut *value).password(secret)
                };
                ui.add(
                    ed.hint_text(hint)
                        .desired_width(ui.available_width().max(60.)),
                )
            })
            .inner;
        let pasted = if paste
            && let Ok(mut clip) = arboard::Clipboard::new()
            && let Ok(text) = clip.get_text()
        {
            value = Zeroizing::new(text);
            if !multiline {
                value = Zeroizing::new(value.replace(['\r', '\n'], " "));
            }
            true
        } else {
            false
        };
        if pasted || r.changed() {
            e.set(key, &value, author);
        }
        if secret && let Some(mut s) = TextEdit::load_state(ui.ctx(), r.id) {
            s.clear_undoer();
            TextEdit::store_state(ui.ctx(), r.id, s);
        }
        r
    }
    fn readonly_password(&mut self, ui: &mut Ui, e: &Entry, title: &str) {
        ui.horizontal_wrapped(|ui| {
            let shown = self.shown == Some(e.id);
            let enabled = !e.get("password").is_empty();
            if Self::icon_button(
                ui,
                if shown { "hide" } else { "eye" },
                if shown {
                    "Ocultar senha"
                } else {
                    "Mostrar senha"
                },
                enabled,
            )
            .clicked()
            {
                self.shown = if shown { None } else { Some(e.id) };
                self.dismiss_at = self.shown.map(|_| Instant::now());
            }
            if Self::icon_button(ui, "copy", "Copiar senha", enabled).clicked() {
                self.copy_secret(e.get("password"));
            }
            ui.label(title);
        });
        ui.add(
            egui::Label::new(if self.shown == Some(e.id) {
                e.get("password")
            } else {
                "••••••••"
            })
            .wrap(),
        );
    }
    fn details(&mut self, ui: &mut Ui) {
        let v = self.vault.as_ref().unwrap();
        if let Some(id) = self.item {
            let Some(e) = v.entries.get(&id).filter(|e| !e.deleted()).cloned() else {
                ui.weak("Selecione um item.");
                return;
            };
            let mut children: Vec<_> = v
                .entries
                .values()
                .filter(|e| e.parent() == Some(id) && !e.deleted())
                .cloned()
                .collect();
            children.sort_by_key(|e| (e.get("field_order").parse::<u32>().unwrap_or(0), e.id));
            ui.add(egui::Label::new(RichText::new(e.get("name")).heading()).wrap());
            if self.jump {
                ui.scroll_to_cursor(Some(Align::Min));
                self.jump = false;
            }
            if let Some(f) = e.modified() {
                ui.weak(format!(
                    "Última alteração: {} • {}",
                    f.changed.with_timezone(&Local).format("%d/%m/%Y %H:%M"),
                    f.author
                ));
            }
            if !self.query.is_empty() {
                theme::paint(ui, e.get("name"), &self.query);
            }
            ui.separator();
            for (key, label, tone) in [
                ("ip", "IP", Color32::from_rgb(77, 197, 174)),
                ("url", "Painel", Color32::from_rgb(110, 167, 247)),
                ("model", "Modelo", Color32::from_rgb(183, 149, 235)),
                (
                    "notes",
                    if e.get("presentation") == "document" {
                        "Texto"
                    } else {
                        "Procedimentos"
                    },
                    Color32::from_rgb(220, 159, 126),
                ),
            ] {
                Self::detail_line_color(ui, label, e.get(key), &self.query, tone);
            }
            // No URL handler is launched by this offline build; addresses can be copied explicitly.
            ui.separator();
            ui.strong("Acessos");
            for (i, child) in children.into_iter().enumerate() {
                if child.get("kind") == "field" {
                    Self::field_frame(i, child.get("field_format")).show(ui, |ui| {
                        ui.set_min_width((ui.available_width() - 2.).max(0.));
                        if child.get("field_format") == "password" {
                            self.readonly_password(ui, &child, child.get("name"));
                        } else {
                            Self::detail_line(
                                ui,
                                child.get("name"),
                                child.get("value"),
                                &self.query,
                            );
                        }
                    });
                    continue;
                }
                if child.get("kind") != "login" {
                    continue;
                }
                egui::Frame::new()
                    .fill(Color32::from_rgb(27, 32, 42))
                    .stroke(egui::Stroke::new(1., Color32::from_rgb(54, 64, 81)))
                    .corner_radius(3)
                    .inner_margin(7)
                    .show(ui, |ui| {
                        ui.strong(child.get("name"));
                        Self::detail_line(ui, "Usuário", child.get("username"), &self.query);
                        ui.horizontal_wrapped(|ui| {
                            let shown = self.shown == Some(child.id);
                            if Self::icon_button(
                                ui,
                                if shown { "hide" } else { "eye" },
                                if shown {
                                    "Ocultar senha"
                                } else {
                                    "Mostrar senha"
                                },
                                !child.get("password").is_empty(),
                            )
                            .clicked()
                            {
                                self.shown = if shown { None } else { Some(child.id) };
                                self.dismiss_at = self.shown.map(|_| Instant::now());
                            }
                            if Self::icon_button(
                                ui,
                                "copy",
                                "Copiar senha",
                                !child.get("password").is_empty(),
                            )
                            .clicked()
                            {
                                self.copy_secret(child.get("password"));
                            }
                            ui.label("Senha");
                        });
                        ui.add(
                            egui::Label::new(if self.shown == Some(child.id) {
                                child.get("password")
                            } else {
                                "••••••••"
                            })
                            .wrap(),
                        );
                    });
            }
            return;
        }
        if let Some(id) = self
            .category
            .and_then(|id| v.entries.get(&id))
            .map(|e| e.id)
        {
            ui.heading(v.entries[&id].get("name"));
            Self::detail_line(ui, "Notas", v.entries[&id].get("notes"), &self.query);

            ui.weak("Selecione uma ficha ou use + para adicionar.");
        } else if let Some(id) = self.client {
            ui.heading(v.entries[&id].get("name"));
            ui.weak("Inventário cadastrado • não é monitoramento em tempo real");
            Self::detail_line(ui, "Notas", v.entries[&id].get("notes"), &self.query);
            let cats = self.rows("category", Some(id));
            for (c, n, color, _) in cats {
                let count = self.rows("device", Some(c)).len();
                let tone = theme::color(&color, Color32::LIGHT_BLUE);
                if ui
                    .add(
                        egui::Button::new(RichText::new(format!("{n} · {count}")).color(tone))
                            .frame(false),
                    )
                    .clicked()
                {
                    self.navigate("category", c);
                }
            }
        } else {
            ui.heading("Inventário");
            ui.weak("Selecione um cliente ou crie o primeiro no botão +.");
        }
    }
    fn efield(
        ui: &mut Ui,
        e: &mut Entry,
        key: &str,
        label: &str,
        author: &str,
        secret: bool,
    ) -> egui::Response {
        let mut val = Zeroizing::new(e.get(key).to_owned());
        let mut paste = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(label);
            paste = Self::icon_button(ui, "paste", &format!("Colar em {label}"), true).clicked();
        });
        if paste
            && let Ok(mut clipboard) = arboard::Clipboard::new()
            && let Ok(text) = clipboard.get_text()
        {
            let text = Zeroizing::new(text);
            let value = if key == "notes" {
                text
            } else {
                Zeroizing::new(text.replace(['\r', '\n'], " "))
            };
            e.set(key, &value, author);
            val = value;
        }
        let ed =
            if key == "notes" {
                TextEdit::multiline(&mut *val).desired_rows(3).return_key(
                    egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, egui::Key::Enter),
                )
            } else {
                TextEdit::singleline(&mut *val).password(secret)
            };
        let response = ui.add(ed.desired_width(f32::INFINITY));
        if response.changed() {
            e.set(key, &val, author);
        }
        // egui's built-in undo stores text copies. Secret edits use the app draft history instead.
        if secret && let Some(mut state) = TextEdit::load_state(ui.ctx(), response.id) {
            state.clear_undoer();
            TextEdit::store_state(ui.ctx(), response.id, state);
        }
        response
    }
    fn palette(ui: &mut Ui, e: &mut Entry, author: &str) {
        ui.label("Cor");
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("Herdar").clicked() {
                e.set("color", "", author);
            }
            for hex in [
                "#F07869", "#EDA66D", "#4EC6AD", "#49BFE5", "#689DFC", "#B795F1", "#C891B5",
            ] {
                if ui
                    .add_sized(
                        [21., 21.],
                        egui::Button::new("").fill(theme::color(hex, Color32::GRAY)),
                    )
                    .on_hover_text(hex)
                    .clicked()
                {
                    e.set("color", hex, author);
                }
            }
        });
        let mut color = [0.40, 0.62, 0.95];
        let c = theme::color(e.get("color"), Color32::LIGHT_BLUE);
        if !e.get("color").is_empty() {
            color = [
                f32::from(c.r()) / 255.,
                f32::from(c.g()) / 255.,
                f32::from(c.b()) / 255.,
            ];
        }
        ui.horizontal(|ui| {
            if ui.color_edit_button_rgb(&mut color).changed() {
                e.set(
                    "color",
                    &format!(
                        "#{:02X}{:02X}{:02X}",
                        (color[0] * 255.) as u8,
                        (color[1] * 255.) as u8,
                        (color[2] * 255.) as u8
                    ),
                    author,
                );
            }
            let mut hex = e.get("color").to_owned();
            if ui
                .add(
                    TextEdit::singleline(&mut hex)
                        .hint_text("#RRGGBB")
                        .desired_width(96.),
                )
                .changed()
            {
                e.set("color", &hex, author);
            }
        });
    }
    fn edit(&mut self, ui: &mut Ui, id: Uuid) {
        let mut act = 0;
        let d = self.draft.as_mut().unwrap();
        ui.strong("Editar ficha");
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!d.undo.is_empty(), egui::Button::new("↶ Desfazer"))
                .clicked()
            {
                d.undo();
            }
            if ui
                .add_enabled(!d.redo.is_empty(), egui::Button::new("↷ Refazer"))
                .clicked()
            {
                d.redo();
            }
            if ui.button("Cancelar").clicked() {
                act = 1;
            }
            if ui.button("Salvar").clicked() {
                act = 2;
            }
        });
        let (undo, redo) = ui.input(|i| {
            (
                i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::Z),
                i.modifiers.command
                    && (i.key_pressed(egui::Key::Y)
                        || i.modifiers.shift && i.key_pressed(egui::Key::Z)),
            )
        });
        if !ui.ctx().egui_wants_keyboard_input() {
            if undo {
                d.undo();
            }
            if redo {
                d.redo();
            }
        }
        let before = d.items.clone();
        ui.separator();
        ScrollArea::vertical()
            .id_salt("editor-campos")
            .max_height((ui.clip_rect().bottom() - ui.cursor().top()).max(40.))
            .show(ui, |ui| {
                let e = d.items.get_mut(&id).unwrap();
                Self::field_frame(0, "name").show(ui, |ui| {
                    ui.label("Nome do item");
                    Self::compact_field(ui, e, "name", "Nome", &self.author, false, false);
                });
                for (i, (key, label)) in [
                    ("ip", "IP"),
                    ("url", "Link"),
                    ("model", "Modelo"),
                    ("notes", "Texto / Procedimentos"),
                ]
                .into_iter()
                .enumerate()
                {
                    if !e.get(key).is_empty()
                        || ui.data(|data| {
                            data.get_temp::<bool>(ui.scope_id().with((id, key)))
                                .unwrap_or(false)
                        })
                    {
                        ui.data_mut(|data| data.insert_temp(ui.scope_id().with((id, key)), true));
                        Self::field_frame(i + 1, key).show(ui, |ui| {
                            ui.small(label);
                            Self::compact_field(
                                ui,
                                e,
                                key,
                                label,
                                &self.author,
                                false,
                                key == "notes",
                            );
                        });
                    }
                }
                let item = e.clone();
                let mut fields: Vec<_> = d
                    .items
                    .iter_mut()
                    .filter(|(k, f)| **k != id && !f.deleted())
                    .collect();
                fields
                    .sort_by_key(|(k, e)| (e.get("field_order").parse::<u32>().unwrap_or(0), **k));
                for (i, (key, e)) in fields.into_iter().enumerate() {
                    let format = e.get("field_format").to_owned();
                    let is_login = e.get("kind") == "login";
                    let is_password = format == "password";
                    ui.push_id(*key, |ui| {
                        let row = Self::field_frame(i, &format).show(ui, |ui| {
                            let mut name = e.get("name").to_owned();
                            let mut label = |ui: &mut Ui, e: &mut Entry, width: f32| {
                                if ui
                                    .add(
                                        TextEdit::singleline(&mut name)
                                            .hint_text("Rótulo")
                                            .desired_width(width),
                                    )
                                    .changed()
                                {
                                    e.set("name", &name, &self.author);
                                }
                            };
                            let value = if is_login {
                                label(ui, e, 140.);
                                Self::compact_field(
                                    ui,
                                    e,
                                    "username",
                                    "Usuário",
                                    &self.author,
                                    false,
                                    false,
                                );
                                Self::compact_field(
                                    ui,
                                    e,
                                    "password",
                                    "Senha",
                                    &self.author,
                                    true,
                                    false,
                                )
                            } else {
                                let key = if is_password { "password" } else { "value" };
                                let hint = if is_password { "Senha" } else { "Valor" };
                                if ui.available_width() >= 290. {
                                    ui.horizontal(|ui| {
                                        label(ui, e, 112.);
                                        Self::compact_field(
                                            ui,
                                            e,
                                            key,
                                            hint,
                                            &self.author,
                                            is_password,
                                            format == "note",
                                        )
                                    })
                                    .inner
                                } else {
                                    label(ui, e, 100.);
                                    Self::compact_field(
                                        ui,
                                        e,
                                        key,
                                        hint,
                                        &self.author,
                                        is_password,
                                        format == "note",
                                    )
                                }
                            };
                            if self.focus_new_field == Some(*key) {
                                self.focus_new_field = None;
                                value.request_focus();
                                value.scroll_to_me(Some(Align::Center));
                            }
                            if format == "ip"
                                && !e.get("value").is_empty()
                                && e.get("value").trim().parse::<std::net::IpAddr>().is_err()
                            {
                                ui.weak(
                                    "Confira o IP. O valor vai ser guardado como foi digitado.",
                                );
                            }
                        });
                        row.response.context_menu(|ui| {
                            if ui.button("Remover campo…").clicked() {
                                ui.close();
                                self.delete = Some(*key);
                            }
                        });
                    });
                }
                ui.add_space(4.);
                ui.weak("Clique com o botão direito no espaço vazio para adicionar um campo.");
                ui.menu_button("Mais opções", |ui| {
                    let e = d.items.get_mut(&item.id).unwrap();
                    Self::palette(ui, e, &self.author);
                    if ui.small_button("Remover item…").clicked() {
                        self.delete = Some(id);
                        ui.close();
                    }
                });
            });
        d.commit(before);
        if act == 1 {
            if self.has_unsaved_edit() {
                self.leave = Some(Leave::Edit);
            } else {
                self.discard_edit();
            }
        }
        if act == 2 {
            self.save_draft();
        }
    }
    fn administration(&mut self, ui: &mut Ui) {
        ui.heading("Administração");
        ui.horizontal(|ui| {
            for (tab, label) in [
                (Admin::Clients, "Clientes"),
                (Admin::Types, "Tipos de cliente"),
                (Admin::Integration, "Integração"),
                (Admin::Security, "Segurança"),
            ] {
                if ui
                    .selectable_label(
                        self.admin.as_ref().is_some_and(|a| {
                            std::mem::discriminant(a) == std::mem::discriminant(&tab)
                        }),
                        label,
                    )
                    .clicked()
                {
                    self.admin = Some(tab);
                }
            }
        });
        ui.separator();
        ScrollArea::vertical().show(ui, |ui| match self.admin {
            Some(Admin::Types) => self.client_groups(ui),
            Some(Admin::Clients) => {
                let kind = "client";
                if ui.button("+ Cliente").clicked() {
                    self.new_item(kind, None);
                }
                if self.store.is_some()
                    && crate::sgc::staging().is_some_and(|p| p.join("sgc-inventario.cms").is_file())
                    && ui.button("Importar inventário do SGC").clicked()
                {
                    let mut next = self.vault.as_ref().unwrap().clone();
                    match crate::sgc::load(&mut next) {
                        Ok([0, 0, 0]) => {
                            self.notice =
                                "Inventário já importado. Nenhuma ficha foi sobrescrita.".into()
                        }
                        Ok([c, f, s]) => match self.save_vault(next) {
                            Ok(()) => {
                                self.notice = format!(
                                    "Importados: {c} clientes, {f} firewalls e {s} servidores."
                                )
                            }
                            Err(e) => self.error(e),
                        },
                        Err(e) => self.error(e),
                    }
                }
                for (id, n, c, _) in self.rows(kind, None) {
                    if ui
                        .button(RichText::new(n).color(theme::color(&c, Color32::LIGHT_BLUE)))
                        .clicked()
                    {
                        self.create = self
                            .vault
                            .as_ref()
                            .and_then(|v| v.entries.get(&id))
                            .cloned();
                    }
                }
            }
            Some(Admin::Integration) => self.integration_ui(ui),
            Some(Admin::Security) => {
                ui.strong("Senha mestra");
                ui.label(
                    "Este é um cofre pessoal. Os logins das fichas não são contas do aplicativo.",
                );
                ui.label("As cópias exportadas continuam com a senha escolhida na exportação.");
                if self.store.is_some() && ui.button("Trocar senha mestra…").clicked() {
                    self.local_action(Mode::ChangePassword);
                }
                if self.store.is_some() && ui.button("Gerar novo código de recuperação…").clicked()
                {
                    self.local_action(Mode::RecoverySetup);
                }
            }
            _ => {}
        });
    }
    fn client_groups(&mut self, ui: &mut Ui) {
        if ui.button("+ Grupo").clicked() {
            self.new_item("type", None);
        }
        ui.weak("Mover ou tirar do grupo não apaga a ficha.");
        let groups = self.rows("type", None);
        let clients = self.rows("client", None);
        let destinations: Vec<_> = groups
            .iter()
            .map(|(id, name, _, _)| (id.to_string(), name.as_str()))
            .collect();
        let mut change = None;
        let mut cards: Vec<_> = groups
            .iter()
            .map(|(id, name, color, _)| (Some(*id), id.to_string(), name.as_str(), color.as_str()))
            .collect();
        cards.push((None, String::new(), "Sem grupo", ""));
        for (id, key, name, color) in cards {
            let members = clients
                .iter()
                .filter(|(_, _, _, group)| {
                    group == &key
                        || id.is_none() && !destinations.iter().any(|(gid, _)| gid == group)
                })
                .collect::<Vec<_>>();
            ui.group(|ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(name)
                            .strong()
                            .color(theme::color(color, Color32::LIGHT_BLUE)),
                    );
                    ui.weak(format!("{} cliente(s)", members.len()));
                    if let Some(gid) = id
                        && ui.small_button("Editar grupo").clicked()
                    {
                        self.create = self
                            .vault
                            .as_ref()
                            .and_then(|v| v.entries.get(&gid))
                            .cloned();
                    }
                });
                if members.is_empty() {
                    ui.weak("Nenhum cliente neste grupo.");
                }
                for (cid, cname, _, current) in members {
                    ui.push_id(*cid, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(cname);
                            ui.menu_button("Mover para…", |ui| {
                                let mut any = false;
                                for (next, name) in &destinations {
                                    if next != current {
                                        any = true;
                                        if ui.button(*name).clicked() {
                                            change = Some((*cid, next.clone()));
                                            ui.close();
                                        }
                                    }
                                }
                                if !any {
                                    ui.weak("Não há outro grupo. Crie um em + Grupo.");
                                }
                            });
                            if id.is_some() && ui.small_button("Tirar do grupo").clicked() {
                                change = Some((*cid, String::new()));
                            }
                        });
                    });
                }
            });
            ui.add_space(4.);
        }
        if let Some((id, destination)) = change {
            let mut v = self.vault.as_ref().unwrap().clone();
            if let Some(e) = v.entries.get_mut(&id) {
                e.set("type", &destination, &self.author);
                match self.save_vault(v) {
                    Ok(()) => {
                        self.notice = if destination.is_empty() {
                            "Cliente retirado do grupo. A ficha continua no cofre.".into()
                        } else {
                            "Cliente movido.".into()
                        }
                    }
                    Err(e) => self.error(e),
                }
            }
        }
    }
    fn dialogs(&mut self, ctx: &egui::Context, enter: bool, esc: bool) {
        if let Some(mut edit) = self.heading_edit.take() {
            let mut save = enter && !esc;
            let mut cancel = esc;
            egui::Window::new("Renomear coluna")
                .anchor(egui::Align2::CENTER_CENTER, [0., 0.])
                .collapsible(false)
                .show(ctx, |ui| {
                    if edit.category.is_some() {
                        ui.weak("Vale apenas para esta categoria.");
                    } else {
                        ui.weak("Vale como título padrão neste dispositivo.");
                    }
                    let r = ui.add(
                        TextEdit::singleline(&mut edit.value)
                            .char_limit(60)
                            .desired_width(240.),
                    );
                    if !ui.data_mut(|d| d.get_temp::<bool>(r.id.with("focused")).unwrap_or(false)) {
                        r.request_focus();
                        if let Some(mut state) = TextEdit::load_state(ui.ctx(), r.id) {
                            state
                                .cursor
                                .set_char_range(Some(egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(0),
                                    egui::text::CCursor::new(edit.value.chars().count()),
                                )));
                            TextEdit::store_state(ui.ctx(), r.id, state);
                        }
                        ui.data_mut(|d| d.insert_temp(r.id.with("focused"), true));
                    }
                    ui.horizontal(|ui| {
                        save |= ui.button("Salvar").clicked();
                        cancel |= ui.button("Cancelar").clicked();
                        if ui.button("Usar padrão").clicked() {
                            edit.value.clear();
                            save = true;
                        }
                    });
                    if save || cancel {
                        ui.data_mut(|d| d.remove::<bool>(r.id.with("focused")));
                    }
                });
            if !cancel && save {
                let title: String = edit
                    .value
                    .trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .collect();
                let result = if let Some(id) = edit.category {
                    let mut next = self.vault.as_ref().unwrap().clone();
                    if let Some(e) = next.entries.get_mut(&id).filter(|e| !e.deleted()) {
                        e.set("items_label", &title, &self.author);
                        self.save_vault(next)
                    } else {
                        Err(anyhow::anyhow!("A categoria não está mais disponível."))
                    }
                } else {
                    self.columns.rename(edit.index, &title)
                };
                if let Err(e) = result {
                    self.error(e);
                    self.heading_edit = Some(edit);
                }
            } else if !cancel {
                self.heading_edit = Some(edit);
            }
            return;
        }
        if let Some(leave) = self.leave {
            let mut save = enter && !esc;
            let mut discard = false;
            let mut cancel = esc;
            egui::Window::new("Alterações não salvas")
                .anchor(egui::Align2::CENTER_CENTER, [0., 0.])
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.label("O que tu quer fazer com as alterações?");
                    ui.horizontal_wrapped(|ui| {
                        save |= ui.button("Salvar").clicked();
                        discard |= ui.button("Fechar sem salvar").clicked();
                        cancel |= ui.button("Continuar editando").clicked();
                    });
                });
            if cancel {
                self.leave = None;
            } else if discard {
                self.finish_leave(ctx, leave);
            } else if save {
                let saved = if self.create.is_some() {
                    self.save_cadastro()
                } else {
                    self.save_draft();
                    self.draft.is_none()
                };
                if saved {
                    self.finish_leave(ctx, leave);
                } else {
                    self.leave = None;
                }
            }
            return;
        }

        if let Some(code) = self.recovery_code.take() {
            let mut close = false;
            egui::Window::new("Código de recuperação")
                .anchor(egui::Align2::CENTER_CENTER, [0., 0.])
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label("Guarde este código fora do PC. Ele dá acesso ao cofre.");
                    ui.label("Use em Esqueci a senha. O código não abre um backup exportado.");
                    ui.monospace(code.as_str());
                    ui.horizontal(|ui| {
                        if Self::icon_button(ui, "copy", "Copiar código", true).clicked() {
                            self.copy_secret(&code);
                        }
                        close = ui.button("Já guardei").clicked();
                    });
                });
            if !(close || enter) {
                self.recovery_code = Some(code);
            }
            return;
        }
        if let Some(mut f) = self.file.take() {
            let mut submit = false;
            let mut cancel = false;
            egui::Window::new(match f.mode {
                Mode::Open => "Desbloquear cofre",
                Mode::New => "Criar meu cofre",
                Mode::Import => "Importar cofre",
                Mode::Recover => "Recuperar acesso",
                Mode::RecoverySetup => "Gerar código de recuperação",
                Mode::ChangePassword => "Trocar senha mestra",
                Mode::Export => "Exportar cópia criptografada",
                Mode::Merge => "Sincronizar com arquivo",
            })
            .anchor(egui::Align2::CENTER_CENTER, [0., 0.])
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                match f.mode {
                    Mode::New => {
                        ui.label("O cofre será guardado no espaço privado do aplicativo.");
                    }
                    Mode::Open | Mode::Recover | Mode::RecoverySetup | Mode::ChangePassword => {}
                    Mode::Import | Mode::Merge | Mode::Export => {
                        ui.label(f.path.file_name().unwrap_or_default().to_string_lossy());
                    }
                }
                ui.label(match f.mode {
                    Mode::New | Mode::Open | Mode::RecoverySetup => "Senha mestra",
                    Mode::Recover => "Código de recuperação",
                    Mode::ChangePassword => "Senha atual",
                    Mode::Import | Mode::Merge => "Senha de exportação do arquivo",
                    Mode::Export => "Senha para proteger a exportação",
                });
                secret_edit(ui, &mut f.password);
                if matches!(f.mode, Mode::Import | Mode::ChangePassword) {
                    ui.add_space(7.);
                    ui.label("Nova senha mestra");
                    secret_edit(ui, &mut f.new_password);
                    if f.mode == Mode::Import {
                        ui.weak("Só esta senha vai desbloquear o teu cofre local.");
                    } else {
                        ui.label("A troca invalida o código antigo. Guarde o novo código.");
                    }
                }
                if matches!(
                    f.mode,
                    Mode::New | Mode::Export | Mode::Import | Mode::ChangePassword
                ) {
                    ui.label(
                        "Mínimo de 4 caracteres, sem sequências. Prefira uma senha mais longa.",
                    );
                    ui.label(if matches!(f.mode, Mode::Import | Mode::ChangePassword) {
                        "Repita a nova senha mestra"
                    } else {
                        "Repita a senha"
                    });
                    secret_edit(ui, &mut f.confirm);
                }
                if matches!(f.mode, Mode::New | Mode::Import) {
                    ui.checkbox(&mut f.recovery_opt_in, "Gerar código de recuperação");
                }
                if matches!(
                    f.mode,
                    Mode::Open | Mode::New | Mode::Import | Mode::Recover | Mode::ChangePassword
                ) {
                    ui.checkbox(&mut f.remember, "Lembrar senha neste PC");
                    if f.remember {
                        ui.weak("Quem tiver acesso à tua sessão desbloqueada pode abrir o cofre.");
                    }
                }
                ui.horizontal(|ui| {
                    submit = ui
                        .button(match f.mode {
                            Mode::Open => "Desbloquear",
                            Mode::New => "Criar cofre",
                            Mode::Import => "Importar cópia",
                            Mode::Recover => "Recuperar acesso",
                            Mode::RecoverySetup => "Gerar código",
                            Mode::ChangePassword => "Trocar senha",
                            Mode::Export => "Exportar",
                            Mode::Merge => "Comparar cópias",
                        })
                        .clicked();
                    cancel = ui.button("Cancelar").clicked();
                });
            });
            if !esc && (submit || enter) {
                let mut recovered = None;
                let res = (|| -> anyhow::Result<()> {
                    match f.mode {
                        Mode::New | Mode::Export => {
                            anyhow::ensure!(
                                f.password.as_str() == f.confirm.as_str(),
                                "As senhas não coincidem."
                            );
                            let v = if f.mode == Mode::New {
                                Vault::default()
                            } else {
                                self.vault.as_ref().unwrap().clone()
                            };
                            if f.mode == Mode::New {
                                crate::storage::prepare_local(&f.path)?;
                            }
                            let s = Store::create(&f.path, &f.password, &v)?;
                            if f.mode == Mode::New {
                                self.set_vault(v, Some(s), false);
                            } else {
                                self.notice = "Backup criptografado exportado.".into();
                            }
                        }
                        Mode::Import => {
                            anyhow::ensure!(
                                f.new_password.as_str() == f.confirm.as_str(),
                                "As senhas mestras não coincidem."
                            );
                            let path = crate::storage::local_path()?;
                            let (store, v) =
                                Store::import_local(&f.path, &path, &f.password, &f.new_password)?;
                            self.set_vault(v, Some(store), false);
                            self.notice =
                                "Cópia importada. O arquivo original não foi alterado.".into();
                        }
                        Mode::Open => {
                            crate::storage::prepare_local(&f.path)?;
                            let (s, v) = Store::open(&f.path, &f.password)?;
                            self.set_vault(v, Some(s), false);
                        }
                        Mode::ChangePassword => {
                            anyhow::ensure!(
                                f.new_password.as_str() == f.confirm.as_str(),
                                "As senhas não coincidem."
                            );
                            let store = self
                                .store
                                .as_mut()
                                .ok_or_else(|| anyhow::anyhow!("Cofre bloqueado."))?;
                            store.change_password(&f.password, &f.new_password)?;
                            self.stop_integration();
                            self.clear_clip();
                            let keyring_ok = if f.remember {
                                crate::keyring::save(&f.new_password).is_ok()
                            } else {
                                crate::keyring::lookup().is_none()
                                    || crate::keyring::clear().is_ok()
                            };
                            self.notice = match crate::storage::enable_recovery(&f.path, &f.new_password) {
                                Ok(code) => {
                                    self.recovery_code = Some(code);
                                    if keyring_ok {"Senha mestra trocada.".into()}
                                    else {"Senha trocada, mas não consegui atualizar o chaveiro.".into()}
                                }
                                Err(_) => "Senha trocada. Não foi possível gerar o novo código; tente em Administração → Segurança.".into(),
                            };
                        }
                        Mode::RecoverySetup => {
                            self.recovery_code =
                                Some(crate::storage::enable_recovery(&f.path, &f.password)?);
                        }
                        Mode::Recover => {
                            let password = crate::storage::recover(&f.path, &f.password)?;
                            let (s, v) = Store::open(&f.path, &password)?;
                            self.set_vault(v, Some(s), false);
                            recovered = Some(password);
                            self.notice =
                                "Acesso recuperado. Guarde o código para a próxima abertura."
                                    .into();
                        }
                        Mode::Merge => {
                            let incoming = Store::preview(&f.path, &f.password)?;
                            let p = merge::compare(self.vault.as_ref().unwrap(), &incoming)?;
                            let choices = vec![None; p.conflicts.len()];
                            self.notice = format!(
                                "Arquivo selecionado: última alteração em {}. Revise antes de aplicar.",
                                incoming
                                    .modified
                                    .with_timezone(&Local)
                                    .format("%d/%m/%Y %H:%M")
                            );
                            self.review = Some(Review {
                                plan: Some(p),
                                choices,
                                show: true,
                            });
                        }
                    };
                    Ok(())
                })();
                if let Err(e) = res {
                    self.error(e);
                    self.file = Some(f);
                } else {
                    let local_password = if f.mode == Mode::Import {
                        f.new_password.as_str()
                    } else {
                        recovered
                            .as_deref()
                            .map_or(f.password.as_str(), String::as_str)
                    };
                    if f.remember
                        && matches!(
                            f.mode,
                            Mode::Open | Mode::New | Mode::Import | Mode::Recover
                        )
                    {
                        self.notice = match crate::keyring::save(local_password) {
                            Ok(()) => "Senha guardada no chaveiro deste PC.".into(),
                            Err(_) => "Cofre aberto, mas o chaveiro não guardou a senha.".into(),
                        };
                    }
                    if f.recovery_opt_in
                        && matches!(f.mode, Mode::New | Mode::Import)
                        && let Ok(path) = crate::storage::local_path()
                    {
                        match crate::storage::enable_recovery(&path, local_password) {
                            Ok(code) => self.recovery_code = Some(code),
                            Err(_) => {
                                self.notice =
                                    "Cofre aberto, mas o código não foi criado. Tente em Arquivo."
                                        .into()
                            }
                        }
                    }
                }
            } else if !cancel && !esc {
                self.file = Some(f);
            }
            return;
        }
        if let Some(mut review) = self.review.take() {
            let mut apply = false;
            let Some(p) = review.plan.as_ref() else {
                return;
            };
            egui::Window::new("Revisão da sincronização").open(&mut review.show).default_width(510.).show(ctx,|ui|{
                ui.label(format!("{} alteração(ões) combinável(is) • {} conflito(s)",p.accepted,p.conflicts.len()));
                if ui.button("Usar as mais recentes").clicked(){
                    for (i,c) in p.conflicts.iter().enumerate(){if !c.manual{review.choices[i]=Some(c.newer_incoming());}}
                }
                ScrollArea::vertical().max_height(390.).show(ui,|ui|{
                    for (i,c) in p.conflicts.iter().enumerate(){
                        ui.group(|ui|{
                            let title=p.result.entries.get(&c.id).map(|e|e.get("name")).unwrap_or("Item");
                            ui.strong(format!("{title} · {}",c.key));
                            ui.horizontal_wrapped(|ui|{
                                for (take,label,f) in [(false,"Atual",&c.local),(true,"Outro arquivo",&c.incoming)]{
                                    ui.vertical(|ui|{
                                        let text=if !c.manual && take==c.newer_incoming(){format!("{label} · Mais recente")}else{label.to_owned()};
                                        ui.selectable_value(&mut review.choices[i],Some(take),text);
                                        ui.label(field_text(&c.key,f));
                                        ui.weak(format!("{} · {}",f.changed.with_timezone(&Local).format("%d/%m %H:%M:%S"),f.author));
                                    });
                                }
                            });
                        });
                    }
                });
                ui.weak("O outro arquivo não é alterado. Exporte o resultado para atualizar a outra instalação.");
                apply=ui.add_enabled(review.choices.iter().all(Option::is_some),egui::Button::new("Aplicar ao cofre atual")).clicked();
            });
            if !esc && (apply || enter && review.choices.iter().all(Option::is_some)) {
                let res = review
                    .plan
                    .take()
                    .unwrap()
                    .resolve(&review.choices, &self.author)
                    .and_then(|v| {
                        if let Some(store) = &mut self.store {
                            store.rollback_copy(self.vault.as_ref().unwrap().revision)?;
                        }
                        self.save_vault(v)
                    });
                match res {
                    Ok(()) => {
                        self.notice = "Sincronização aplicada.".into();
                        self.client = None;
                        self.category = None;
                        self.item = None;
                    }
                    Err(e) => self.error(e),
                }
            } else if review.show && !esc {
                self.review = Some(review);
            }
            return;
        }
        if let Some(id) = self.delete {
            let mut cancel = esc;
            let mut confirm = enter && !esc;
            egui::Window::new("Confirmar remoção")
                .anchor(egui::Align2::CENTER_CENTER, [0., 0.])
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.label("A remoção só vale depois de salvar a ficha.");
                    ui.horizontal(|ui| {
                        cancel |= ui.button("Voltar").clicked();
                        confirm |= ui.button("Remover no rascunho").clicked();
                    });
                });
            if confirm
                && !cancel
                && let Some(d) = &mut self.draft
            {
                let before = d.items.clone();
                if let Some(e) = d.items.get_mut(&id) {
                    e.set("deleted", "1", &self.author);
                }
                d.commit(before);
            }
            if cancel || confirm {
                self.delete = None;
            }
            return;
        }
        if let Some(mut e) = self.create.take() {
            let mut name = e.get("name").to_owned();
            let mut save = false;
            let mut cancel = false;
            egui::Window::new(match e.get("kind") {
                "client" => "Editar cliente",
                "category" => "Editar categoria",
                "type" => "Editar tipo de cliente",
                _ => "Editar cadastro",
            })
            .anchor(egui::Align2::CENTER_CENTER, [0., 0.])
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label("Nome");
                let response = ui.add(TextEdit::singleline(&mut name).desired_width(315.));
                if ui.data_mut(|d| !d.get_temp::<bool>(response.id.with(e.id)).unwrap_or(false)) {
                    response.request_focus();
                    ui.data_mut(|d| d.insert_temp(response.id.with(e.id), true));
                }
                if matches!(e.get("kind"), "client" | "category" | "type") {
                    Self::efield(ui, &mut e, "notes", "Notas", &self.author, false);
                }
                if e.get("kind") == "category" {
                    Self::efield(
                        ui,
                        &mut e,
                        "items_label",
                        "Título da coluna (vazio = Itens)",
                        &self.author,
                        false,
                    );
                }
                Self::palette(ui, &mut e, &self.author);
                if e.get("kind") == "client" {
                    let options = self.rows("type", None);
                    let selected = options
                        .iter()
                        .find(|t| t.0.to_string() == e.get("type"))
                        .map(|t| t.1.as_str())
                        .unwrap_or("Sem tipo");
                    egui::ComboBox::from_id_salt("tipo")
                        .selected_text(selected)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(e.get("type").is_empty(), "Sem tipo")
                                .clicked()
                            {
                                e.set("type", "", &self.author);
                            }
                            for (i, n, _, _) in options {
                                let i = i.to_string();
                                if ui.selectable_label(e.get("type") == i, n).clicked() {
                                    e.set("type", &i, &self.author);
                                }
                            }
                        });
                }
                ui.horizontal(|ui| {
                    cancel = ui.button("Cancelar").clicked();
                    save = ui
                        .add_enabled(!name.trim().is_empty(), egui::Button::new("Salvar"))
                        .clicked();
                });
            });
            e.set("name", name.trim(), &self.author);
            self.create = Some(e);
            if cancel || esc {
                if self.has_unsaved_edit() {
                    self.leave = Some(Leave::Edit);
                } else {
                    self.discard_edit();
                }
            } else if save || enter {
                self.save_cadastro();
            }
        }
    }
}
fn field_text(key: &str, f: &Field) -> String {
    match key {
        "password" => "••••••••".into(),
        "deleted" => {
            if f.value == "1" {
                "Removido".into()
            } else {
                "Mantido".into()
            }
        }
        _ => f.value.clone(),
    }
}

fn secret_edit(ui: &mut Ui, value: &mut String) {
    let r = ui.add(TextEdit::singleline(value).password(true));
    if let Some(mut state) = TextEdit::load_state(ui.ctx(), r.id) {
        state.clear_undoer();
        TextEdit::store_state(ui.ctx(), r.id, state);
    }
}
