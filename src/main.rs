#![windows_subsystem = "windows"]

mod app;
mod bar;
mod config;
mod gfx;
mod feeds;
mod droptarget;
mod i18n;
mod integrations;
mod launcher;
mod devices;
mod hotkeys;
mod http;
mod picker;
mod screentime;
mod markets;
mod media;
mod menu;
mod monitors;
mod notch;
mod notify;
mod pet;
mod preview;
mod road;
mod scene;
mod settings;
mod menubar;
mod vscode;
mod panel;
mod side;
mod skin;
mod sound;
mod system;
mod sprites;
mod sysinfo;
mod taskbar;
mod taskband;
mod tray;
mod trayflyout;
mod util;
mod weather;
mod widgets;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    config::migrate_dir();
    i18n::set("auto");
    if args.iter().any(|a| a == "--hook" || a == "--notify") {
        if let Ok(c) = config::load() {
            i18n::set(&c.general.language);
        }
    }
    if args.iter().any(|a| a == "--hook") {
        // Claude Code'u hiçbir koşulda hatayla karşılama: panik sessizce yutulur, çıkış kodu 0
        // (hook hata verirse Claude her araç kullanımında uyarı gösterir)
        std::panic::set_hook(Box::new(|info| util::log_error(&format!("hook paniği: {info}"))));
        let _ = util::guard(notify::run_hook);
        return;
    }
    if let Some(n) = notify::from_args(&args) {
        std::process::exit(if notify::send(&n) { 0 } else { 1 });
    }
    if args.iter().any(|a| a == "--integrate") {
        integrations::heal();
        return;
    }
    if args.iter().any(|a| a == "--unregister") {
        integrations::unregister();
        return;
    }
    if args.iter().any(|a| a == "--restore") {
        taskbar::show_all();
        return;
    }
    // Panikler yalnızca günlüğe yazılır: pencere yordamlarındakiler `util::guard` ile yakalanır
    // ve program çalışmaya devam eder (burada Windows çubuğunu geri açmak iki çubuk gösterirdi).
    // Yakalanamayan bir panik ana döngüden taşarsa aşağıda çubuk geri verilir.
    static LOGGED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    std::panic::set_hook(Box::new(|info| {
        // Her karede tekrarlanan bir hata günlüğü doldurmasın
        if LOGGED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 50 {
            let thread = std::thread::current().name().unwrap_or("?").to_string();
            util::log_error(&format!("panik ({thread}): {info}"));
        }
    }));
    match util::guard(app::run) {
        Some(Ok(())) => {}
        Some(Err(e)) => {
            taskbar::restore();
            util::log_error(&format!("başlatılamadı: {e}"));
            util::message_box(&if i18n::en() { format!("Taskbaroque could not start: {e}") } else { format!("Taskbaroque başlatılamadı: {e}") });
        }
        None => taskbar::restore(),
    }
}
