use eframe::egui;
use std::{
    fs,
    io::Write,
    path::PathBuf,
    time::{Duration, Instant},
};

pub const MIN: [f32; 2] = [760., 520.];
const DEFAULT: [f32; 2] = [1310., 690.];
const DEBOUNCE: Duration = Duration::from_millis(500);

pub struct WindowSize {
    path: Option<PathBuf>,
    current: [f32; 2],
    saved: [f32; 2],
    changed: Option<Instant>,
}
fn valid(d: [f32; 2]) -> bool {
    d.into_iter()
        .zip(MIN)
        .all(|(x, min)| (min..=8192.).contains(&x))
}
impl WindowSize {
    pub fn new() -> Self {
        let path = crate::sgc::staging().map(|d| d.join("window-size.json"));
        let size = path
            .as_ref()
            .and_then(|p| fs::read(p).ok())
            .filter(|bytes| bytes.len() < 128)
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .filter(|d| valid(*d))
            .unwrap_or(DEFAULT);
        Self {
            path,
            current: size,
            saved: size,
            changed: None,
        }
    }
    pub fn size(&self) -> [f32; 2] {
        self.current
    }
    pub fn observe(&mut self, ctx: &egui::Context) {
        let (size, closing) = ctx.input(|i| {
            let v = i.viewport();
            let ordinary = !(v.maximized == Some(true)
                || v.fullscreen == Some(true)
                || v.minimized == Some(true));
            // content_rect also reports the dimensions on Wayland, which omits inner_rect.
            let size = ordinary.then(|| v.inner_rect.unwrap_or_else(|| i.content_rect()).size());
            (size, v.close_requested())
        });
        if let Some(size) = size {
            let new = [size.x.round(), size.y.round()];
            if valid(new) && new != self.current {
                self.current = new;
                self.changed = Some(Instant::now());
            }
        }
        if let Some(changed) = self.changed {
            if closing || changed.elapsed() >= DEBOUNCE {
                self.changed = None;
                if self.current != self.saved && self.persist().is_ok() {
                    self.saved = self.current;
                }
            } else {
                ctx.request_repaint_after(DEBOUNCE.saturating_sub(changed.elapsed()));
            }
        }
    }
    fn persist(&self) -> anyhow::Result<()> {
        let file = self
            .path
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Pasta de preferências indisponível."))?;
        let dir = file.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut tmp, &self.current)?;
        tmp.flush()?;
        tmp.as_file().sync_all()?;
        tmp.persist(file)?;
        Ok(())
    }
}
