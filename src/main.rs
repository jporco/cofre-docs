mod api;
mod keyring;
mod merge;
mod model;
mod sgc;
mod storage;
mod ui;
mod window_size;

fn main() -> eframe::Result {
    let mut args = std::env::args().skip(1);
    let first = args.next();
    let demo = first.as_deref() == Some("--demo");
    let file = if demo {
        None
    } else {
        first.map(std::path::PathBuf::from)
    };
    let window_size = window_size::WindowSize::new();
    let opts = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size(window_size.size())
            .with_min_inner_size(window_size::MIN)
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/cofre-docs.png"))
                    .expect("ícone PNG válido"),
            ),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "cofre-docs",
        opts,
        Box::new(move |cc| Ok(Box::new(ui::Cofre::new(cc, demo, file, window_size)))),
    )
}
