use eframe::egui;
use std::{fs, io::Write, path::PathBuf};

const DEFAULT: [f32; 3] = [226., 173., 196.];
const MIN: [f32; 3] = [130., 118., 135.];
pub const GAP: f32 = 10.;
const DETAIL: f32 = 210.;

pub struct Columns {
    preferred: [f32; 3],
    touched: bool,
}
impl Columns {
    fn file() -> Option<PathBuf> {
        Some(crate::sgc::staging()?.join("layout.json"))
    }
    pub fn load() -> Self {
        let preferred = Self::file()
            .and_then(|path| fs::read(path).ok().filter(|b| b.len() < 1024))
            .and_then(|b| serde_json::from_slice::<[f32; 3]>(&b).ok())
            .filter(|w| {
                w.iter()
                    .zip(MIN)
                    .all(|(x, m)| x.is_finite() && *x >= m && *x <= 8192.)
            })
            .unwrap_or(DEFAULT);
        Self {
            preferred,
            touched: false,
        }
    }
    fn save(&self) -> anyhow::Result<()> {
        let file =
            Self::file().ok_or_else(|| anyhow::anyhow!("Pasta de preferências indisponível."))?;
        let dir = file.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut tmp, &self.preferred)?;
        tmp.flush()?;
        tmp.as_file().sync_all()?;
        tmp.persist(&file)?;
        Ok(())
    }
    fn fit(preferred: [f32; 3], width: f32) -> [f32; 3] {
        let min: f32 = MIN.iter().sum();
        let room = (width - 3. * GAP - DETAIL - min).max(0.);
        let extra = preferred.iter().sum::<f32>() - min;
        let scale = if extra > 0. {
            (room / extra).min(1.)
        } else {
            0.
        };
        std::array::from_fn(|i| MIN[i] + (preferred[i] - MIN[i]) * scale)
    }
    pub fn layout(&mut self, ui: &mut egui::Ui, r: egui::Rect) -> ([f32; 3], bool) {
        let mut widths = Self::fit(self.preferred, r.width());
        let mut left = r.left();
        let mut save_failed = false;
        for i in 0..3 {
            let x = left + widths[i] + GAP / 2.;
            let hit = egui::Rect::from_min_size(
                egui::pos2(x - GAP / 2., r.top()),
                egui::vec2(GAP, r.height()),
            );
            let a = ui
                .interact(
                    hit,
                    ui.scope_id().with(("largura-coluna", i)),
                    egui::Sense::click_and_drag(),
                )
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            if a.double_clicked() {
                self.preferred[i] = DEFAULT[i];
                widths = Self::fit(self.preferred, r.width());
                save_failed |= self.save().is_err();
            } else if a.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                let others = widths.iter().sum::<f32>() - widths[i];
                let max = (r.width() - 3. * GAP - DETAIL - others).max(MIN[i]);
                let new = (widths[i] + a.drag_delta().x).clamp(MIN[i], max);
                if new != widths[i] {
                    self.preferred = widths;
                    self.preferred[i] = new;
                    widths[i] = new;
                    self.touched = true;
                }
            }
            if a.drag_stopped() && self.touched {
                self.touched = false;
                save_failed |= self.save().is_err();
            }
            left += widths[i] + GAP;
            let x = left - GAP / 2.;
            let stroke = if a.hovered() || a.dragged() {
                egui::Stroke::new(2., ui.visuals().selection.stroke.color)
            } else {
                ui.visuals().widgets.noninteractive.bg_stroke
            };
            ui.painter().vline(x, r.y_range(), stroke);
        }
        (widths, save_failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn narrow_window_keeps_space_without_changing_preferences() {
        let p = [440., 244., 210.];
        assert_eq!(Columns::fit(p, 1330.), p);
        let out = Columns::fit(p, 740.);
        assert!(out.iter().zip(MIN).all(|(a, b)| *a >= b));
        assert!(out.iter().sum::<f32>() + 3. * GAP + DETAIL <= 740.01);
        assert_eq!(Columns::fit(p, 1330.), p);
    }
}
