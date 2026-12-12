use super::*;
use std::{io::Write, path::PathBuf};

#[derive(Clone, PartialEq, Eq)]
pub(super) enum Target {
    Caption(String),
    Entry(Uuid, &'static str, &'static str),
    Column(usize, Option<Uuid>),
}
#[derive(Clone)]
pub(super) struct LabelEdit {
    pub(super) target: Target,
    pub(super) value: Zeroizing<String>,
    original: Zeroizing<String>,
    focus: bool,
    pub(super) ask: bool,
}
impl LabelEdit {
    pub(super) fn changed(&self) -> bool {
        self.value != self.original
    }
}
type Labels = BTreeMap<String, String>;
fn path() -> Option<PathBuf> {
    Some(crate::sgc::staging()?.join("text-labels.json"))
}
fn key() -> egui::Id {
    egui::Id::unique("local-ui-labels")
}

pub(super) fn load(ctx: &egui::Context) {
    let labels = path()
        .and_then(|p| std::fs::read(p).ok())
        .filter(|b| b.len() < 128_000)
        .and_then(|b| serde_json::from_slice::<Labels>(&b).ok())
        .unwrap_or_default();
    ctx.data_mut(|d| d.insert_temp(key(), labels));
}
fn edit_id() -> egui::Id {
    egui::Id::unique("inline-edit")
}
fn mode_id() -> egui::Id {
    egui::Id::unique("inline-mode")
}
pub(super) fn active(ctx: &egui::Context) -> Option<LabelEdit> {
    ctx.data(|d| d.get_temp(edit_id()))
}
pub(super) fn put(ctx: &egui::Context, edit: LabelEdit) {
    ctx.data_mut(|d| d.insert_temp(edit_id(), edit));
}
pub(super) fn clear(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<LabelEdit>(edit_id()));
}
pub(super) fn mode(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(mode_id())).unwrap_or(false)
}
pub(super) fn set_mode(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(mode_id(), on));
}
pub(super) fn start(ctx: &egui::Context, target: Target, text: &str) {
    if active(ctx).is_some() {
        return;
    }
    put(
        ctx,
        LabelEdit {
            target,
            value: Zeroizing::new(text.into()),
            original: Zeroizing::new(text.into()),
            focus: true,
            ask: false,
        },
    );
    ctx.request_repaint();
}
pub(super) fn input(ui: &mut Ui, target: &Target, secret: bool, multiline: bool) -> bool {
    let Some(mut edit) = active(ui.ctx()).filter(|e| &e.target == target) else {
        return false;
    };
    let width = ui.available_width().clamp(
        65.,
        if matches!(target, Target::Caption(_) | Target::Column(..)) {
            240.
        } else {
            560.
        },
    );
    let widget = if multiline {
        TextEdit::multiline(&mut *edit.value)
            .desired_rows(1)
            .return_key(egui::KeyboardShortcut::new(
                egui::Modifiers::SHIFT,
                egui::Key::Enter,
            ))
    } else {
        TextEdit::singleline(&mut *edit.value).password(secret)
    };
    let r = ui.add_enabled(!edit.ask, widget.desired_width(width));
    if edit.focus && !edit.ask {
        r.request_focus();
        edit.focus = false;
    }
    if secret && let Some(mut state) = TextEdit::load_state(ui.ctx(), r.id) {
        state.clear_undoer();
        TextEdit::store_state(ui.ctx(), r.id, state);
    }
    put(ui.ctx(), edit);
    true
}
pub(super) fn resume(ctx: &egui::Context, mut edit: LabelEdit) {
    edit.focus = true;
    edit.ask = false;
    put(ctx, edit);
}
pub(super) fn activate(r: &egui::Response, target: Target, text: &str) -> bool {
    let direct = mode(&r.ctx) && r.clicked();
    let mut clicked = direct;
    r.context_menu(|ui| {
        if ui.button("Editar…").clicked() {
            ui.close();
            clicked = true;
        }
    });
    if clicked {
        start(&r.ctx, target, text);
    }
    direct
}
pub(super) fn caption(ctx: &egui::Context, original: &str) -> String {
    ctx.data(|d| {
        d.get_temp::<Labels>(key())
            .and_then(|labels| labels.get(original).cloned())
    })
    .unwrap_or_else(|| original.into())
}
pub(super) fn editable(r: egui::Response, original: &str, visible: String) -> egui::Response {
    activate(&r, Target::Caption(original.into()), &visible);
    r
}
pub(super) fn button(ui: &mut Ui, text: &str, small: bool) -> egui::Response {
    let target = Target::Caption(text.into());
    if input(ui, &target, false, false) {
        return ui.allocate_response(egui::Vec2::ZERO, egui::Sense::hover());
    }
    let visible = caption(ui.ctx(), text);
    let mut widget = egui::Button::new(&visible);
    if small {
        widget = widget.small();
    }
    let r = ui.add(widget);
    activate(&r, target, &visible);
    if mode(ui.ctx()) {
        ui.allocate_response(egui::Vec2::ZERO, egui::Sense::hover())
    } else {
        r
    }
}
pub(super) fn color_label(
    ui: &mut Ui,
    text: &str,
    style: &str,
    color: Option<Color32>,
) -> egui::Response {
    let target = Target::Caption(text.into());
    if input(ui, &target, false, false) {
        return ui.allocate_response(egui::Vec2::ZERO, egui::Sense::hover());
    }
    let visible = caption(ui.ctx(), text);
    let rich = RichText::new(&visible);
    let rich = match style {
        "weak" => rich.weak(),
        "heading" => rich.heading(),
        "strong" => rich.strong(),
        _ => rich,
    };
    let rich = if let Some(color) = color {
        rich.color(color)
    } else {
        rich
    };
    editable(
        ui.add(egui::Label::new(rich).wrap().sense(egui::Sense::click())),
        text,
        visible,
    )
}
pub(super) fn label(ui: &mut Ui, text: &str, style: &str) -> egui::Response {
    color_label(ui, text, style, None)
}
pub(super) fn menu<R>(
    ui: &mut Ui,
    text: &str,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    let target = Target::Caption(text.into());
    if input(ui, &target, false, false) {
        return egui::InnerResponse::new(
            None,
            ui.allocate_response(egui::Vec2::ZERO, egui::Sense::hover()),
        );
    }
    let visible = caption(ui.ctx(), text);
    if mode(ui.ctx()) {
        let r = ui.button(&visible);
        activate(&r, target, &visible);
        return egui::InnerResponse::new(None, r);
    }
    let out = ui.menu_button(&visible, add);
    out.response.context_menu(|ui| {
        if ui.button("Editar…").clicked() {
            start(ui.ctx(), target, &visible);
            ui.close();
        }
    });
    out
}
pub(super) fn save(ctx: &egui::Context, edit: &LabelEdit) -> anyhow::Result<()> {
    let file = path().ok_or_else(|| anyhow::anyhow!("Pasta de preferências indisponível."))?;
    let mut labels = ctx
        .data(|d| d.get_temp::<Labels>(key()))
        .unwrap_or_default();
    let Target::Caption(original) = &edit.target else {
        anyhow::bail!("Texto inválido.");
    };
    let value = edit.value.trim();
    if value.is_empty() || value == original {
        labels.remove(original);
    } else {
        labels.insert(original.clone(), value.to_owned());
    }
    let dir = file.parent().unwrap();
    std::fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut tmp, &labels)?;
    tmp.flush()?;
    tmp.as_file().sync_all()?;
    tmp.persist(file)?;
    ctx.data_mut(|d| d.insert_temp(key(), labels));
    Ok(())
}
