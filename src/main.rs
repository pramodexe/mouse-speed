mod boost;
mod kwin;
mod ui;

use eframe::egui;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => {}
        Some("--unlock") => {
            if let Err(error) = boost::unlock(args.get(1).map_or("", String::as_str)) {
                eprintln!("mouse-speed: {error}");
                std::process::exit(1);
            }
            return;
        }
        Some("--version") => return println!("mouse-speed {}", env!("CARGO_PKG_VERSION")),
        Some(_) => {
            eprintln!("usage: mouse-speed [--version]");
            std::process::exit(2);
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("mouse-speed")
            .with_inner_size([640.0, 300.0])
            .with_min_inner_size([460.0, 280.0]),
        ..Default::default()
    };
    if let Err(error) = eframe::run_native(
        "Mouse Speed",
        options,
        Box::new(|cc| Ok(Box::new(ui::App::new(cc)))),
    ) {
        eprintln!("mouse-speed: {error}");
        std::process::exit(1);
    }
}
