use super::*;
use crate::model::Field;

#[derive(Clone)]
struct DragEntry {
    kind: String,
    parent: Option<Uuid>,
    id: Uuid,
}

impl DragEntry {
    fn fits(&self, kind: &str, parent: Option<Uuid>, target: Uuid) -> bool {
        self.id != target
            && ((self.kind == kind && self.parent == parent)
                || matches!(
                    (self.kind.as_str(), kind),
                    ("category", "client") | ("device", "category") | ("detail", "device")
                ))
    }
}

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
        if close_requested
            && text_labels::active(&ctx).is_some_and(|mut edit| {
                if !edit.changed() {
                    return false;
                }
                edit.ask = true;
                text_labels::put(&ctx, edit);
                true
            })
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        } else if close_requested && (self.has_unsaved_edit() || self.leave.is_some()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.leave = Some(Leave::App);
        }
        let inline = text_labels::active(&ctx);
        let modal = self.recovery_code.is_some()
            || self.file.is_some()
            || self.review.is_some()
            || self.delete.is_some()
            || self.create.is_some()
            || self.leave.is_some();
        let (enter, esc) =
            if modal || inline.is_some() || self.draft.is_some() || self.admin.is_some() {
                ctx.input_mut(|i| {
                    (
                        i.modifiers.is_none()
                            && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                        i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                    )
                })
            } else {
                (false, false)
            };
        if !modal && inline.is_none() {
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
        let modal = modal || self.leave.is_some() || inline.as_ref().is_some_and(|e| e.ask);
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
        if inline.is_some() {
            self.finish_inline(&ctx, enter, esc);
        }
        if self.vault.is_none() {
            text_labels::clear(&ctx);
            text_labels::set_mode(&ctx, false);
        }
        self.serve_integration(&ctx);
    }
    fn welcome(&mut self, ui: &mut Ui) {
        let local = crate::storage::local_path().and_then(|p| crate::storage::local_exists(&p));
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.22).clamp(32., 130.));
            ui.label(RichText::new("cofre-docs").strong().size(25.));
            ui.add_space(5.);
            text_labels::label(ui, "Cofre pessoal • criptografado • offline", "label");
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
                    text_labels::label(
                        ui,
                        "Para importar outra cópia, desbloqueie e abra Arquivo.",
                        "weak",
                    );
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
            let inline_mode = text_labels::mode(ui.ctx());
            if ui.add_enabled(self.draft.is_none() && text_labels::active(ui.ctx()).is_none(),
                egui::Button::new("✎").selected(inline_mode))
                .on_hover_text("Liga/desliga edição e organização").clicked()
            {
                text_labels::set_mode(ui.ctx(),!inline_mode);
            }
            if self.draft.is_none() && ui.input(|i| i.key_pressed(egui::Key::F2)) && text_labels::active(ui.ctx()).is_none() {
                self.edit_selected();
            }
            if self.admin.is_some() {
                if text_labels::button(ui, "← Voltar", false).clicked() {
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
            if ui
                .add_enabled(!editing, egui::Button::new("⚙"))
                .on_hover_text("Administração")
                .clicked()
            {
                self.admin = Some(Admin::Clients);
            }
            if self.demo && text_labels::button(ui, "Sair da demonstração", false).clicked() {
                self.lock();
                return;
            }
            if self.demo {
                return;
            }
            text_labels::menu(ui, "Arquivo", |ui| {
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
                    && text_labels::button(ui, "Gerar código de recuperação…", false).clicked()
                {
                    ui.close();
                    self.local_action(Mode::RecoverySetup);
                }
                if text_labels::button(ui, "Esquecer senha neste PC", false).clicked() {
                    ui.close();
                    self.notice = match crate::keyring::clear() {
                        Ok(()) => "Senha removida do chaveiro. O cofre continua aberto.".into(),
                        Err(_) => "Não consegui remover a senha do chaveiro. Confira no gerenciador de senhas do sistema.".into(),
                    };
                }
                if text_labels::button(ui, "Bloquear", false).clicked() {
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
        let organizing = self.can_organize(ui.ctx());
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
            if organizing && (kind == "client" || parent.is_some()) {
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
                    if kind == "device"
                        && text_labels::button(ui, "Adicionar equipamento…", false).clicked()
                    {
                        ui.close();
                        self.new_record(parent, true);
                    }
                });
            }
            let ui = &mut pane;
            ui.set_width(cols[i]);
            ui.horizontal(|ui| {
                let target = text_labels::Target::Column(i, if i == 2 { parent } else { None });
                if !text_labels::input(ui, &target, false, false) {
                    let r = ui.add(
                        egui::Label::new(RichText::new(title).strong())
                            .truncate()
                            .sense(egui::Sense::click()),
                    );
                    text_labels::activate(&r, target, title);
                }
                if organizing
                    && (kind == "client" || parent.is_some())
                    && ui.small_button("+").on_hover_text("Adicionar").clicked()
                {
                    self.new_item(kind, parent);
                }
            });
            if i == 0 {
                let mut order = self.order;
                egui::ComboBox::from_id_salt("ordem")
                    .width(cols[i] - 12.)
                    .selected_text(match self.order {
                        Order::Name => "Nome",
                        Order::Recent => "Última edição",
                        Order::Custom => "Personalizada",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut order, Order::Name, "Nome");
                        ui.selectable_value(&mut order, Order::Recent, "Última edição");
                        ui.selectable_value(&mut order, Order::Custom, "Personalizada");
                    });
                self.set_order(order);
            }
            ui.separator();
            if kind != "client" && parent.is_none() {
                text_labels::label(ui, "Selecione na coluna anterior.", "weak");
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
        if can_add_detail && (organizing || self.draft.is_some()) {
            let response = pane.interact(
                rect,
                pane.scope_id().with("adicionar-na-ficha"),
                egui::Sense::click(),
            );
            response.context_menu(|ui| {
                if text_labels::button(ui, "Adicionar login…", false).clicked() {
                    ui.close();
                    self.create_detail("login", "", "Novo login");
                }
                ui.menu_button("Adicionar campo", |ui| {
                    if let Some((format, title)) = Self::field_choices(ui) {
                        ui.close();
                        self.create_detail("field", format, title);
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
        let organizing = self.can_organize(ui.ctx());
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
                let target = text_labels::Target::Entry(id, "name", "coluna");
                if text_labels::input(ui, &target, false, false) {
                    continue;
                }
                let r = ui
                    .horizontal(|ui| {
                        if organizing {
                            Self::drag_handle(ui, kind, parent, id);
                            if ui
                                .small_button("›")
                                .on_hover_text("Abrir sem editar o nome")
                                .clicked()
                            {
                                self.navigate(kind, id);
                            }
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
                if r.clicked()
                    && !text_labels::mode(ui.ctx())
                    && text_labels::active(ui.ctx()).is_none()
                {
                    self.navigate(kind, id);
                }
                text_labels::activate(&r, target, &name);
                if selected && self.jump {
                    r.scroll_to_me(Some(Align::Center));
                }
                if organizing && let Some(p) = Self::entry_drop(&r, kind, parent, id) {
                    move_it = Some((p, id));
                }
            }
        }
        if let Some((p, target)) = move_it {
            if p.kind == kind {
                self.reorder(kind, parent, p.id, target);
            } else {
                self.move_into(p.id, target);
            }
        }
    }
    fn can_organize(&self, ctx: &egui::Context) -> bool {
        text_labels::mode(ctx)
            && text_labels::active(ctx).is_none()
            && self.draft.is_none()
            && self.create.is_none()
    }
    fn drag_handle(ui: &mut Ui, kind: &str, parent: Option<Uuid>, id: Uuid) {
        ui.add(
            egui::Label::new("⋮⋮")
                .selectable(false)
                .sense(egui::Sense::drag()),
        )
        .on_hover_text("Arrastar para reorganizar")
        .dnd_set_drag_payload(DragEntry {
            kind: kind.into(),
            parent,
            id,
        });
    }
    fn entry_drop(
        r: &egui::Response,
        kind: &str,
        parent: Option<Uuid>,
        id: Uuid,
    ) -> Option<DragEntry> {
        r.dnd_hover_payload::<DragEntry>()
            .filter(|p| p.fits(kind, parent, id))?;
        r.ctx.layer_painter(r.layer_id).rect_stroke(
            r.rect,
            3.,
            egui::Stroke::new(1.5, Color32::LIGHT_BLUE),
            egui::StrokeKind::Inside,
        );
        r.dnd_release_payload::<DragEntry>().map(|p| (*p).clone())
    }
    fn create_detail(&mut self, kind: &str, format: &str, title: &str) {
        if self.draft.is_some() {
            self.add_typed_detail(kind, format, title);
            return;
        }
        let Some(parent) = self.item else {
            return;
        };
        let mut e = Entry::new(kind, title, Some(parent), &self.author);
        e.set("field_format", format, &self.author);
        if let Some(v) = &self.vault {
            let order = v
                .entries
                .values()
                .filter(|e| !e.deleted() && e.parent() == Some(parent))
                .filter_map(|e| e.get("field_order").parse::<u32>().ok())
                .max()
                .unwrap_or(0)
                .saturating_add(1);
            e.set("field_order", &order.to_string(), &self.author);
        }
        self.create = Some(e);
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
        let mut e = Entry::new("device", "Novo item", parent, &self.author);
        if !equipment {
            e.set("presentation", "document", &self.author);
        }
        self.create = Some(e);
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
    fn field_choices(ui: &mut Ui) -> Option<(&'static str, &'static str)> {
        for &(kind, label, title) in FIELD_TYPES {
            if ui.button(label).clicked() {
                return Some((kind, title));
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
        self.inline_entry(ui, e, "password", false, true);
    }
    fn details(&mut self, ui: &mut Ui) {
        let v = self.vault.as_ref().unwrap();
        if let Some(id) = self.item {
            let Some(e) = v.entries.get(&id).filter(|e| !e.deleted()).cloned() else {
                text_labels::label(ui, "Selecione um item.", "weak");
                return;
            };
            let mut children: Vec<_> = v
                .entries
                .values()
                .filter(|e| e.parent() == Some(id) && !e.deleted())
                .cloned()
                .collect();
            children.sort_by_key(|e| (e.get("field_order").parse::<u32>().unwrap_or(0), e.id));
            self.inline_entry(ui, &e, "name", true, false);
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
                if !e.get(key).is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        if Self::icon_button(ui, "copy", &format!("Copiar {label}"), true).clicked()
                        {
                            ui.ctx().copy_text(e.get(key).into());
                        }
                        text_labels::color_label(ui, label, "strong", Some(tone));
                    });
                    self.inline_entry(ui, &e, key, false, false);
                }
            }
            let organizing = self.can_organize(ui.ctx());
            let ids: Vec<_> = children.iter().map(|e| e.id).collect();
            let mut field_drop = None;
            for (i, child) in children.into_iter().enumerate() {
                // Fields and logins are ordinary rows. Only show what exists in the fiche.
                let block = ui.push_id(child.id, |ui| {
                    if organizing {
                        Self::drag_handle(ui, "detail", Some(id), child.id);
                    }
                    if child.get("kind") == "field" {
                        Self::field_frame(i, child.get("field_format")).show(ui, |ui| {
                            ui.set_min_width((ui.available_width() - 2.).max(0.));
                            if child.get("field_format") == "password" {
                                self.readonly_password(ui, &child, child.get("name"));
                            } else {
                                ui.horizontal_wrapped(|ui| {
                                    self.inline_entry(ui, &child, "name", false, false);
                                    if Self::icon_button(ui, "copy", "Copiar valor", true).clicked()
                                    {
                                        ui.ctx().copy_text(child.get("value").into());
                                    }
                                });
                                self.inline_entry(ui, &child, "value", false, false);
                            }
                        });
                        return;
                    }
                    if child.get("kind") != "login" {
                        return;
                    }
                    egui::Frame::new()
                        .fill(Color32::from_rgb(27, 32, 42))
                        .stroke(egui::Stroke::new(1., Color32::from_rgb(54, 64, 81)))
                        .corner_radius(3)
                        .inner_margin(7)
                        .show(ui, |ui| {
                            self.inline_entry(ui, &child, "name", true, false);
                            ui.horizontal(|ui| {
                                text_labels::label(ui, "Usuário", "strong");
                                if Self::icon_button(ui, "copy", "Copiar usuário", true).clicked()
                                {
                                    ui.ctx().copy_text(child.get("username").into());
                                }
                            });
                            self.inline_entry(ui, &child, "username", false, false);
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
                                text_labels::label(ui, "Senha", "label");
                            });
                            self.inline_entry(ui, &child, "password", false, true);
                        });
                });
                if organizing
                    && let Some(p) = Self::entry_drop(&block.response, "detail", Some(id), child.id)
                {
                    field_drop = Some((p.id, child.id));
                }
            }
            if let Some((from, to)) = field_drop {
                self.reorder_details(ids, from, to);
            }
            return;
        }
        if let Some(id) = self
            .category
            .and_then(|id| v.entries.get(&id))
            .map(|e| e.id)
        {
            self.inline_entry(ui, &v.entries[&id], "name", true, false);
            if !v.entries[&id].get("notes").is_empty() {
                text_labels::label(ui, "Notas", "strong");
                self.inline_entry(ui, &v.entries[&id], "notes", false, false);
            }

            text_labels::label(ui, "Selecione uma ficha ou use + para adicionar.", "weak");
        } else if let Some(id) = self.client {
            self.inline_entry(ui, &v.entries[&id], "name", true, false);
            text_labels::label(
                ui,
                "Inventário cadastrado • não é monitoramento em tempo real",
                "weak",
            );
            if !v.entries[&id].get("notes").is_empty() {
                text_labels::label(ui, "Notas", "strong");
                self.inline_entry(ui, &v.entries[&id], "notes", false, false);
            }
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
            text_labels::label(ui, "Inventário", "heading");
            text_labels::label(
                ui,
                "Selecione um cliente ou crie o primeiro no botão +.",
                "weak",
            );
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
        text_labels::label(ui, "Cor", "label");
        ui.horizontal_wrapped(|ui| {
            if text_labels::button(ui, "Herdar", true).clicked() {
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
        text_labels::label(ui, "Editar ficha", "strong");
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
                    text_labels::label(ui, "Nome do item", "label");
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
                            if text_labels::button(ui, "Remover campo…", false).clicked() {
                                ui.close();
                                self.delete = Some(*key);
                            }
                        });
                    });
                }
                ui.add_space(4.);
                text_labels::label(
                    ui,
                    "Clique com o botão direito no espaço vazio para adicionar um campo.",
                    "weak",
                );
                text_labels::menu(ui, "Mais opções", |ui| {
                    let e = d.items.get_mut(&item.id).unwrap();
                    Self::palette(ui, e, &self.author);
                    if text_labels::button(ui, "Remover item…", true).clicked() {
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
        text_labels::label(ui, "Administração", "heading");
        ui.horizontal(|ui| {
            for (tab, label) in [
                (Admin::Clients, "Clientes"),
                (Admin::Types, "Tipos de cliente"),
                (Admin::Integration, "Integração"),
                (Admin::Security, "Segurança"),
            ] {
                let caption = text_labels::caption(ui.ctx(), label);
                let r = ui.selectable_label(
                    self.admin
                        .as_ref()
                        .is_some_and(|a| std::mem::discriminant(a) == std::mem::discriminant(&tab)),
                    &caption,
                );
                if text_labels::editable(r, label, caption).clicked() {
                    self.admin = Some(tab);
                }
            }
        });
        ui.separator();
        ScrollArea::vertical().show(ui, |ui| match self.admin {
            Some(Admin::Types) => self.client_groups(ui),
            Some(Admin::Clients) => {
                let kind = "client";
                if text_labels::button(ui, "+ Cliente", false).clicked() {
                    self.new_item(kind, None);
                }
                if self.store.is_some()
                    && crate::sgc::staging().is_some_and(|p| p.join("sgc-inventario.cms").is_file())
                    && text_labels::button(ui, "Importar inventário do SGC", false).clicked()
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
                text_labels::label(ui, "Senha mestra", "strong");
                ui.label(
                    "Este é um cofre pessoal. Os logins das fichas não são contas do aplicativo.",
                );
                text_labels::label(
                    ui,
                    "As cópias exportadas continuam com a senha escolhida na exportação.",
                    "label",
                );
                if self.store.is_some()
                    && text_labels::button(ui, "Trocar senha mestra…", false).clicked()
                {
                    self.local_action(Mode::ChangePassword);
                }
                if self.store.is_some()
                    && text_labels::button(ui, "Gerar novo código de recuperação…", false).clicked()
                {
                    self.local_action(Mode::RecoverySetup);
                }
            }
            _ => {}
        });
    }
    fn client_groups(&mut self, ui: &mut Ui) {
        if text_labels::button(ui, "+ Grupo", false).clicked() {
            self.new_item("type", None);
        }
        text_labels::label(ui, "Mover ou tirar do grupo não apaga a ficha.", "weak");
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
                        && text_labels::button(ui, "Editar grupo", true).clicked()
                    {
                        self.create = self
                            .vault
                            .as_ref()
                            .and_then(|v| v.entries.get(&gid))
                            .cloned();
                    }
                });
                if members.is_empty() {
                    text_labels::label(ui, "Nenhum cliente neste grupo.", "weak");
                }
                for (cid, cname, _, current) in members {
                    ui.push_id(*cid, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(cname);
                            text_labels::menu(ui, "Mover para…", |ui| {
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
                                    text_labels::label(
                                        ui,
                                        "Não há outro grupo. Crie um em + Grupo.",
                                        "weak",
                                    );
                                }
                            });
                            if id.is_some()
                                && text_labels::button(ui, "Tirar do grupo", true).clicked()
                            {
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
    fn inline_entry(&self, ui: &mut Ui, e: &Entry, key: &'static str, heading: bool, secret: bool) {
        let target = text_labels::Target::Entry(e.id, key, "ficha");
        if text_labels::input(
            ui,
            &target,
            secret,
            key == "notes" || e.get("field_format") == "note",
        ) {
            return;
        }
        let value = e.get(key);
        let shown = if secret && self.shown != Some(e.id) {
            "••••••••"
        } else if value.is_empty() {
            "Vazio"
        } else {
            value
        };
        let rich = if heading {
            RichText::new(shown).heading()
        } else {
            RichText::new(shown)
        };
        let r = if !heading && !secret && !self.query.trim().is_empty() && !value.is_empty() {
            let area = ui
                .vertical(|ui| theme::paint(ui, value, &self.query))
                .response
                .rect;
            ui.interact(
                area,
                ui.scope_id().with(("inline-busca", e.id, key)),
                egui::Sense::click(),
            )
        } else {
            ui.add(egui::Label::new(rich).wrap().sense(egui::Sense::click()))
        };
        text_labels::activate(&r, target, value);
    }
    fn finish_inline(&mut self, ctx: &egui::Context, enter: bool, esc: bool) {
        let Some(mut edit) = text_labels::active(ctx) else {
            return;
        };
        let mut save = enter && !esc;
        if edit.ask {
            let mut discard = false;
            let mut resume = esc;
            egui::Window::new("Alterações não salvas")
                .anchor(egui::Align2::CENTER_CENTER, [0., 0.])
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.label("Salvar a alteração deste campo?");
                    ui.horizontal(|ui| {
                        save |= ui.button("Salvar").clicked();
                        discard |= ui.button("Fechar sem salvar").clicked();
                        resume |= ui.button("Continuar editando").clicked();
                    });
                });
            if resume {
                text_labels::resume(ctx, edit);
                return;
            }
            if discard {
                text_labels::clear(ctx);
                return;
            }
        } else if esc {
            if edit.changed() {
                edit.ask = true;
                text_labels::put(ctx, edit);
            } else {
                text_labels::clear(ctx);
            }
            return;
        }
        if !save {
            return;
        }
        if !edit.changed() {
            text_labels::clear(ctx);
            return;
        }
        let result = match &edit.target {
            text_labels::Target::Caption(_) => text_labels::save(ctx, &edit),
            text_labels::Target::Column(i, None) => self.columns.rename(*i, edit.value.trim()),
            text_labels::Target::Column(_, Some(id)) => {
                self.commit_inline_entry(*id, "items_label", edit.value.trim())
            }
            text_labels::Target::Entry(id, key, _) => {
                self.commit_inline_entry(*id, key, &edit.value)
            }
        };
        match result {
            Ok(()) => {
                text_labels::clear(ctx);
                self.notice = "Alteração salva.".into();
            }
            Err(e) => {
                self.error(e);
                text_labels::resume(ctx, edit);
            }
        }
    }
    fn commit_inline_entry(&mut self, id: Uuid, key: &str, value: &str) -> anyhow::Result<()> {
        anyhow::ensure!(
            key != "name" || !value.trim().is_empty(),
            "Preencha o nome."
        );
        anyhow::ensure!(
            !self.has_unsaved_edit(),
            "Salve ou cancele a edição aberta primeiro."
        );
        let mut next = self
            .vault
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Cofre bloqueado."))?
            .clone();
        let e = next
            .entries
            .get_mut(&id)
            .filter(|e| !e.deleted())
            .ok_or_else(|| anyhow::anyhow!("O registro não está mais disponível."))?;
        e.set(key, value, &self.author);
        self.save_vault(next)
    }
    fn dialogs(&mut self, ctx: &egui::Context, enter: bool, esc: bool) {
        if let Some(leave) = self.leave {
            let mut save = enter && !esc;
            let mut discard = false;
            let mut cancel = esc;
            egui::Window::new("Alterações não salvas")
                .anchor(egui::Align2::CENTER_CENTER, [0., 0.])
                .collapsible(false)
                .show(ctx, |ui| {
                    text_labels::label(ui, "O que tu quer fazer com as alterações?", "label");
                    ui.horizontal_wrapped(|ui| {
                        save |= ui.button("Salvar").clicked();
                        discard |= text_labels::button(ui, "Fechar sem salvar", false).clicked();
                        cancel |= text_labels::button(ui, "Continuar editando", false).clicked();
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
                    text_labels::label(
                        ui,
                        "Guarde este código fora do PC. Ele dá acesso ao cofre.",
                        "label",
                    );
                    text_labels::label(
                        ui,
                        "Use em Esqueci a senha. O código não abre um backup exportado.",
                        "label",
                    );
                    ui.monospace(code.as_str());
                    ui.horizontal(|ui| {
                        if Self::icon_button(ui, "copy", "Copiar código", true).clicked() {
                            self.copy_secret(&code);
                        }
                        close = text_labels::button(ui, "Já guardei", false).clicked();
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
                        text_labels::label(
                            ui,
                            "O cofre será guardado no espaço privado do aplicativo.",
                            "label",
                        );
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
                    text_labels::label(ui, "Nova senha mestra", "label");
                    secret_edit(ui, &mut f.new_password);
                    if f.mode == Mode::Import {
                        text_labels::label(
                            ui,
                            "Só esta senha vai desbloquear o teu cofre local.",
                            "weak",
                        );
                    } else {
                        text_labels::label(
                            ui,
                            "A troca invalida o código antigo. Guarde o novo código.",
                            "label",
                        );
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
                        text_labels::label(
                            ui,
                            "Quem tiver acesso à tua sessão desbloqueada pode abrir o cofre.",
                            "weak",
                        );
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
                if text_labels::button(ui, "Usar as mais recentes", false).clicked(){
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
                text_labels::label(ui, "O outro arquivo não é alterado. Exporte o resultado para atualizar a outra instalação.", "weak");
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
                    text_labels::label(ui, "A remoção só vale depois de salvar a ficha.", "label");
                    ui.horizontal(|ui| {
                        cancel |= text_labels::button(ui, "Voltar", false).clicked();
                        confirm |= text_labels::button(ui, "Remover no rascunho", false).clicked();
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
                "field" => "Adicionar campo",
                "login" => "Adicionar login",
                "device" => "Adicionar item",
                _ => "Editar cadastro",
            })
            .anchor(egui::Align2::CENTER_CENTER, [0., 0.])
            .collapsible(false)
            .resizable(false)
            .default_width(330.)
            .show(ctx, |ui| {
                text_labels::label(ui, "Nome", "label");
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
                if e.get("kind") == "login" {
                    Self::compact_field(
                        ui,
                        &mut e,
                        "username",
                        "Usuário",
                        &self.author,
                        false,
                        false,
                    );
                    Self::compact_field(ui, &mut e, "password", "Senha", &self.author, true, false);
                } else if e.get("kind") == "field" {
                    let secret = e.get("field_format") == "password";
                    let multiline = e.get("field_format") == "note";
                    let value = Self::compact_field(
                        ui,
                        &mut e,
                        if secret { "password" } else { "value" },
                        if secret { "Senha" } else { "Valor" },
                        &self.author,
                        secret,
                        multiline,
                    );
                    if ui.data_mut(|d| !d.get_temp::<bool>(value.id.with(e.id)).unwrap_or(false)) {
                        value.request_focus();
                        ui.data_mut(|d| d.insert_temp(value.id.with(e.id), true));
                    }
                } else {
                    Self::palette(ui, &mut e, &self.author);
                }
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
