use eframe::egui::{
    self, Color32, CornerRadius, FontId, RichText, TextFormat, Ui, text::LayoutJob,
};
pub fn set(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "DejaVu".into(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../../assets/DejaVuSans.ttf"
        ))),
    );
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .push("DejaVu".into());
    ctx.set_fonts(fonts);
    let mut v = egui::Visuals::dark();
    v.panel_fill = Color32::from_rgb(21, 24, 31);
    v.override_text_color = Some(Color32::from_rgb(216, 224, 235));
    v.window_fill = Color32::from_rgb(29, 33, 42);
    v.widgets.inactive.bg_fill = Color32::from_rgb(34, 39, 50);
    v.widgets.inactive.corner_radius = CornerRadius::same(3);
    v.selection.bg_fill = Color32::from_rgb(48, 80, 120);
    ctx.set_visuals(v);
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        s.spacing.item_spacing = egui::vec2(6., 6.);
    });
}
pub fn color(raw: &str, fallback: Color32) -> Color32 {
    let raw = raw.trim_start_matches('#');
    if raw.len() == 6
        && let Ok(n) = u32::from_str_radix(raw, 16)
    {
        return Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8);
    }
    fallback
}
pub fn paint(ui: &mut Ui, text: &str, query: &str) {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        ui.add(egui::Label::new(text).wrap());
        return;
    }
    let mut folded = String::new();
    let mut parts = Vec::new();
    for (i, c) in text.char_indices() {
        let a = folded.len();
        folded.extend(c.to_lowercase());
        parts.push((a, folded.len(), i, i + c.len_utf8()));
    }
    let mut spans = Vec::new();
    for (a, _) in folded.match_indices(&q) {
        let b = a + q.len();
        if let (Some(x), Some(y)) = (
            parts.iter().find(|x| x.0 == a),
            parts.iter().find(|x| x.1 == b),
        ) {
            spans.push((x.2, y.3));
        }
    }
    if spans.is_empty() {
        ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
        return;
    }
    let regular = TextFormat {
        font_id: FontId::proportional(14.),
        color: ui.visuals().text_color(),
        ..Default::default()
    };
    let mark = TextFormat {
        background: Color32::from_rgb(245, 213, 72),
        color: Color32::BLACK,
        ..regular.clone()
    };
    let mut job = LayoutJob::default();
    let mut p = 0;
    for (a, b) in spans {
        job.append(&text[p..a], 0., regular.clone());
        job.append(&text[a..b], 0., mark.clone());
        p = b;
    }
    job.append(&text[p..], 0., regular);
    ui.add(egui::Label::new(job).wrap());
}
