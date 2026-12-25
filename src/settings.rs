use windows::core::{w, Result};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::app::Ctx;
use crate::config::{self, Config, Palette, LAYOUTS, NOTCH_EDGES, NOTCH_MODES, PET_KINDS, PRESET_KEYS, WIDGET_KINDS};
use crate::gfx::{Align, Color, Rect, Surface};
use crate::i18n::{self, tr, LANGUAGES};
use crate::menu::{self, Entry};
use crate::monitors::Monitor;
use crate::skin;
use crate::util;

pub const SETTINGS_WND: isize = 2;
const W: f32 = 860.0;
const H: f32 = 580.0;
const SIDE: f32 = 210.0;
const WM_MOUSELEAVE_: u32 = 0x02A3;

const SECTIONS: [(char, &str, &str); 7] = [
    ('\u{E790}', "Görünüm", "Appearance"),
    ('\u{E8A9}', "Görev çubuğu", "Taskbar"),
    ('\u{E8A0}', "Çentik", "Notch"),
    ('\u{E774}', "Manzara ve pet", "Scenery & pet"),
    ('\u{ECA5}', "Widget'lar", "Widgets"),
    ('\u{EA8F}', "Bildirimler", "Notifications"),
    ('\u{E713}', "Genel", "General"),
];

fn l<'a>(trk: &'a str, en: &'a str) -> &'a str {
    if i18n::en() { en } else { trk }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Id {
    Language,
    IconSize,
    AccentColor,
    BarColor,
    TextColor,
    ResetColors,
    Magnify,
    MagnifyScale,
    StartIcon,
    StartMenu,
    WallAccent,
    IcsAdd,
    IcsClear,
    Github,
    City,
    StartIconReset,
    ImportPins,
    BarEnabled,
    Position,
    Monitors,
    PerMonitor,
    ShowMedia,
    ShowWeather,
    ShowSys,
    Hotkeys,
    ShowClock,
    Seconds,
    ShowTray,
    HiddenApps,
    MutedBadges,
    NotchMode,
    NotchEdge,
    NotchLock,
    NotchMonitor,
    NotchTab(usize),
    NotchApprovals,
    PetEnabled,
    PetKind,
    PetPixel,
    PetSize,
    Terrain,
    TerrainStyle,
    Car,
    Show,
    Widget(usize),
    AddWidget,
    SideLeft,
    SideRight,
    Panel,
    PanelSections,
    Lock,
    Autostart,
    SoundOn,
    SoundTheme,
    SoundVolume,
    SoundFile,
    SoundTest,
    SoundDone,
    SoundAttention,
    SoundError,
    OpenConfig,
    Reload,
    Exit,
}

enum Ctl {
    Toggle(bool),
    Choice(String),
    Stepper(String),
    Button(String, bool),
    Input(String),
    /// Renk kutusu: tıklayınca renk seçici açılır
    Swatch(Color),
    /// Yan yana düğmeler; her biri kendi ayarına gider
    Buttons(Vec<(Id, String)>),
    /// Satırın tamamını kaplayan aç/kapa çipleri
    Chips(Vec<(Id, String, bool)>),
}

struct Group {
    title: String,
    rows: Vec<RowDef>,
}

struct RowDef {
    id: Id,
    title: String,
    desc: String,
    ctl: Ctl,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Section(usize),
    Theme(usize),
    Layout(usize),
    Row(Id),
    Step(Id, i32),
}

pub enum SettingsOut {
    Reload,
    Exit,
}

pub struct Settings {
    pub hwnd: HWND,
    surf: Surface,
    mon: Monitor,
    section: usize,
    scroll: f32,
    content_h: f32,
    hits: Vec<(Rect, Hit)>,
    hover: Option<Hit>,
    tracking: bool,
    logo: Option<ID2D1Bitmap>,
    monitors: usize,
    edit: Option<String>,
    searching: bool,
}

pub const WM_APP_PLACE: u32 = WM_APP + 21;

impl Settings {
    pub fn new(ctx: &Ctx, mon: Monitor, monitors: usize) -> Result<Settings> {
        let sc = mon.scale;
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut r = RECT { left: 0, top: 0, right: (W * sc) as i32, bottom: (H * sc) as i32 };
        unsafe {
            let _ = AdjustWindowRectEx(&mut r, style, false, WS_EX_APPWINDOW);
        }
        let (ww, wh) = (r.right - r.left, r.bottom - r.top);
        let x = mon.work.left + ((mon.work.right - mon.work.left) - ww) / 2;
        let y = mon.work.top + ((mon.work.bottom - mon.work.top) - wh) / 2;
        let hwnd = unsafe {
            let inst = GetModuleHandleW(None)?;
            CreateWindowExW(WS_EX_APPWINDOW, w!("TaskbaroqueWnd"), w!("Taskbaroque"), style, x, y, ww, wh, None, None, inst, None)?
        };
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, SETTINGS_WND);
            let dark: u32 = 1;
            let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(20), &dark as *const _ as _, 4);
            let bg = base_color(&ctx.pal);
            let cr = (bg.r * 255.0) as u32 | ((bg.g * 255.0) as u32) << 8 | ((bg.b * 255.0) as u32) << 16;
            let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(35), &cr as *const _ as _, 4);
        }
        let surf = Surface::new(W, H, sc, &ctx.pal.font)?;
        let logo = surf.bitmap_from_bytes(include_bytes!("../assets/taskbaroque_icon.png"), 256);
        let mut s = Settings { hwnd, surf, mon, section: 0, scroll: 0.0, content_h: 0.0, hits: Vec::new(), hover: None, tracking: false, logo, monitors, edit: None, searching: false };
        s.draw(ctx);
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(hwnd);
        }
        Ok(s)
    }

    pub fn show(&self) {
        unsafe {
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    pub fn set_monitors(&mut self, n: usize) {
        self.monitors = n;
    }

    /// Bölümün ayarları; başlıklı gruplar halinde. Bir ayara bağlı olanlar yalnızca o açıkken görünür.
    fn groups(&self, cfg: &Config) -> Vec<Group> {
        let b = &cfg.bar;
        let pal = cfg.palette();
        let row = |id, title: &str, desc: &str, ctl| RowDef { id, title: title.to_string(), desc: desc.to_string(), ctl };
        let group = |title: &str, rows: Vec<RowDef>| Group { title: title.to_string(), rows };
        let label_of = |list: &[(&str, &str)], key: &str| tr(list.iter().find(|(k, _)| *k == key).map(|(_, v)| *v).unwrap_or(key)).to_string();
        let lang = if cfg.general.language.is_empty() { "auto" } else { cfg.general.language.as_str() };
        let multi = self.monitors > 1;
        match self.section {
            0 => {
                let mut colors = vec![
                    row(Id::AccentColor, l("Vurgu rengi", "Accent color"), "", Ctl::Swatch(Color { a: 1.0, ..pal.accent })),
                    row(Id::BarColor, l("Çubuk rengi", "Bar color"), "", Ctl::Swatch(Color { a: 1.0, ..pal.bar_bg })),
                    row(Id::TextColor, l("Yazı rengi", "Text color"), "", Ctl::Swatch(Color { a: 1.0, ..pal.text })),
                    row(Id::WallAccent, l("Vurguyu duvar kağıdından al", "Accent from wallpaper"), "", Ctl::Toggle(cfg.general.wallpaper_accent)),
                ];
                if custom_colors(cfg) {
                    colors.push(row(Id::ResetColors, l("Temanın renklerine dön", "Back to the theme's colors"), "", Ctl::Button(l("Sıfırla", "Reset").into(), false)));
                }
                let mut icons = vec![
                    row(Id::IconSize, l("Simge boyutu", "Icon size"), "", Ctl::Stepper(format!("{:.0}", b.icon_size))),
                    row(Id::Magnify, l("Büyütme", "Magnification"), l("Fare yaklaşınca simgeler büyür", "Icons grow as the mouse nears"), Ctl::Toggle(b.magnify())),
                ];
                if b.magnify() {
                    icons.push(row(Id::MagnifyScale, l("Büyütme oranı", "Magnification amount"), "", Ctl::Stepper(format!("{:.1}x", b.magnify_scale()))));
                }
                vec![group(l("Renkler", "Colors"), colors), group(l("Simgeler", "Icons"), icons)]
            }
            1 => {
                let mut main = vec![
                    row(Id::BarEnabled, l("Özel görev çubuğu", "Custom taskbar"), l("Kapalıyken Windows görev çubuğu geri gelir", "When off, the Windows taskbar comes back"), Ctl::Toggle(b.enabled)),
                    row(Id::Position, l("Konum", "Position"), "", Ctl::Choice(if b.top() { l("Üst", "Top") } else { l("Alt", "Bottom") }.into())),
                ];
                if multi {
                    main.push(row(Id::Monitors, l("Ekranlar", "Screens"), "", Ctl::Choice(if b.all_monitors() { l("Tüm ekranlar", "All screens") } else { l("Ana ekran", "Main screen") }.into())));
                    if b.all_monitors() {
                        main.push(row(Id::PerMonitor, l("Her ekranda kendi pencereleri", "Each screen shows its own windows"), "", Ctl::Toggle(b.windows_per_monitor)));
                    }
                }
                let mut start_btns = vec![(Id::StartIcon, l("Görsel seç", "Choose image").to_string())];
                if !b.start_icon.is_empty() {
                    start_btns.push((Id::StartIconReset, l("Sıfırla", "Reset").to_string()));
                }
                let start = vec![
                    row(
                        Id::StartMenu,
                        l("Başlat düğmesi açar", "Start button opens"),
                        "",
                        Ctl::Choice(if b.start_menu == "windows" { l("Windows menüsü", "Windows menu") } else { l("Taskbaroque başlatıcı", "Taskbaroque launcher") }.into()),
                    ),
                    row(Id::StartIcon, l("Başlat simgesi", "Start icon"), if b.start_icon.is_empty() { l("Windows logosu", "Windows logo") } else { l("Özel görsel", "Custom image") }, Ctl::Buttons(start_btns)),
                    row(Id::ImportPins, l("Windows sabitlemelerini al", "Import Windows pins"), "", Ctl::Button(l("İçe aktar", "Import").into(), false)),
                ];
                let mut shown = vec![row(Id::ShowClock, l("Saat", "Clock"), "", Ctl::Toggle(b.show_clock))];
                if b.show_clock {
                    shown.push(row(Id::Seconds, l("Saniyeler", "Seconds"), "", Ctl::Toggle(b.clock_seconds)));
                }
                shown.push(row(Id::ShowTray, l("Bildirim alanı", "Notification area"), "", Ctl::Toggle(b.show_tray)));
                shown.push(row(Id::ShowSys, l("CPU ve RAM", "CPU and RAM"), "", Ctl::Toggle(b.show_sysinfo)));
                shown.push(row(Id::ShowMedia, l("Çalan medya", "Playing media"), "", Ctl::Toggle(b.show_media)));
                shown.push(row(Id::ShowWeather, l("Hava durumu", "Weather"), "", Ctl::Toggle(b.show_weather)));
                if b.show_weather {
                    let desc = if self.searching { l("Aranıyor…", "Searching…") } else { l("Şehri yazıp Enter'a bas", "Type a city and press Enter") };
                    shown.push(row(Id::City, l("Şehir", "City"), desc, Ctl::Input(cfg.weather.city.clone())));
                }
                let mut other = vec![row(Id::Hotkeys, l("Klavye kısayolları", "Keyboard shortcuts"), l("Win+1…9 uygulamalar, Alt+Boşluk başlatıcı", "Win+1…9 apps, Alt+Space launcher"), Ctl::Toggle(b.hotkeys))];
                if !b.hidden_apps.is_empty() {
                    let desc = if i18n::en() { format!("{} hidden app(s)", b.hidden_apps.len()) } else { format!("{} gizli uygulama", b.hidden_apps.len()) };
                    other.push(row(Id::HiddenApps, l("Gizlenen uygulamalar", "Hidden apps"), &desc, Ctl::Button(l("Hepsini göster", "Show all").into(), false)));
                }
                if !b.no_badges.is_empty() {
                    let desc = b.no_badges.join(", ");
                    other.push(row(Id::MutedBadges, l("Rozeti kapatılanlar", "Hidden badges"), &desc, Ctl::Button(l("Hepsini göster", "Show all").into(), false)));
                }
                vec![
                    group("", main),
                    group(l("Başlat", "Start"), start),
                    group(l("Çubukta gösterilenler", "Shown on the bar"), shown),
                    group(l("Diğer", "Other"), other),
                ]
            }
            2 => {
                let mut main = vec![
                    row(Id::NotchMode, l("Görünürlük", "Visibility"), "", Ctl::Choice(label_of(&NOTCH_MODES, &cfg.notch.mode))),
                    row(Id::NotchEdge, l("Kenar", "Edge"), "", Ctl::Choice(label_of(&NOTCH_EDGES, &cfg.notch.edge))),
                ];
                if multi {
                    main.push(row(Id::NotchMonitor, l("Ekran", "Screen"), "", Ctl::Choice(format!("{} {}", l("Ekran", "Screen"), cfg.notch.monitor))));
                }
                main.push(row(Id::NotchLock, l("Konumu kilitle", "Lock position"), l("Kapalıyken boş bir yerinden sürükleyip taşıyabilirsin", "When off, drag it by an empty spot to move it"), Ctl::Toggle(cfg.notch.locked)));
                let chips = crate::notch::tab_choices()
                    .enumerate()
                    .map(|(i, (key, label))| (Id::NotchTab(i), tr(label).to_string(), cfg.notch.tabs.is_empty() || cfg.notch.tabs.iter().any(|k| k == key)))
                    .collect();
                let n = cfg.calendar.ics.len();
                let mut cal_btns = vec![(Id::IcsAdd, l("Panodan ekle", "Add from clipboard").to_string())];
                if n > 0 {
                    cal_btns.push((Id::IcsClear, l("Kaldır", "Remove").to_string()));
                }
                let cal_desc = if n > 0 {
                    if i18n::en() { format!("{n} calendar(s) connected") } else { format!("{n} takvim bağlı") }
                } else {
                    l("Google/Outlook ICS bağlantısını kopyalayıp ekle", "Copy a Google/Outlook ICS link, then add").to_string()
                };
                vec![
                    group("", main),
                    group(l("Sekmeler", "Tabs"), vec![row(Id::NotchTab(usize::MAX), "", "", Ctl::Chips(chips))]),
                    group(
                        l("Bağlantılar", "Connections"),
                        vec![
                            row(Id::NotchApprovals, l("Agent onayları", "Agent approvals"), l("Claude Code izin isteyince çentikte sorulur", "Claude Code permission prompts appear in the notch"), Ctl::Toggle(cfg.notch.approvals)),
                            row(Id::Github, "GitHub", l("Açık PR'lar ve CI (gh CLI)", "Open PRs and CI (gh CLI)"), Ctl::Toggle(cfg.github.enabled)),
                            row(Id::IcsAdd, l("Takvim", "Calendar"), &cal_desc, Ctl::Buttons(cal_btns)),
                        ],
                    ),
                ]
            }
            3 => {
                let mut scene = vec![row(Id::Terrain, l("Çubuğun yanlarında manzara", "Scenery beside the bar"), "", Ctl::Toggle(b.terrain))];
                if b.terrain {
                    scene.push(row(Id::TerrainStyle, l("Manzara", "Scenery"), "", Ctl::Choice(terrain_label(&b.terrain_style))));
                    if b.terrain_style == "road" {
                        scene.push(row(Id::Car, l("Araba", "Car"), "", Ctl::Toggle(b.car)));
                    }
                    let show = match b.terrain_style.as_str() {
                        "stadium" => Some(l("Futbol maçı", "Football match")),
                        "galaxy" | "developer" | "construction" => Some(l("Hareketli karakterler", "Moving characters")),
                        "moon" | "space" => Some(l("Uzay savaşı", "Space fight")),
                        _ => None,
                    };
                    if let Some(name) = show {
                        scene.push(row(Id::Show, name, "", Ctl::Toggle(b.show)));
                    }
                }
                let mut pet = vec![row(Id::PetEnabled, l("Evcil hayvan", "Pet"), l("Görev çubuğunda dolaşır", "Roams the taskbar"), Ctl::Toggle(cfg.pet.enabled))];
                if cfg.pet.enabled {
                    pet.push(row(Id::PetKind, l("Karakter", "Character"), "", Ctl::Choice(label_of(&PET_KINDS, &cfg.pet.kind))));
                    pet.push(row(Id::PetPixel, l("Pixel art", "Pixel art"), "", Ctl::Toggle(cfg.pet.pixel)));
                    pet.push(row(Id::PetSize, l("Boyut", "Size"), "", Ctl::Stepper(format!("{:.1}", cfg.pet.size))));
                }
                vec![group(l("Manzara", "Scenery"), scene), group(l("Evcil hayvan", "Pet"), pet)]
            }
            4 => {
                let mut desk: Vec<RowDef> = cfg
                    .widgets
                    .iter()
                    .enumerate()
                    .map(|(i, wc)| {
                        let desc = if multi { format!("{} {}", l("Ekran", "Screen"), wc.monitor) } else { String::new() };
                        row(Id::Widget(i), tr(config::widget_label(&wc.kind)), &desc, Ctl::Toggle(wc.enabled))
                    })
                    .collect();
                desk.push(row(Id::AddWidget, l("Widget ekle", "Add widget"), "", Ctl::Choice(l("Seç", "Choose").into())));
                desk.push(row(Id::Lock, l("Yerlerini kilitle", "Lock positions"), "", Ctl::Toggle(cfg.general.locked)));
                let names = |list: &[String]| match list {
                    [] => l("Yok", "None").to_string(),
                    [one] => tr(config::widget_label(one)).to_string(),
                    many => format!("{} widget", many.len()),
                };
                let desc = if b.floating() { "" } else { l("Yalnızca yüzen düzende görünür", "Only shown in the floating layout") };
                let side = vec![
                    row(Id::SideLeft, l("Sol", "Left"), desc, Ctl::Choice(names(&b.side_left))),
                    row(Id::SideRight, l("Sağ", "Right"), desc, Ctl::Choice(names(&b.side_right))),
                ];
                let pc = &cfg.panel;
                let mut panel = vec![row(Id::Panel, l("Kenar paneli", "Side panel"), l("Sağ kenarın ortasında bekle · Win+Alt+Sağ", "Rest on the middle of the right edge · Win+Alt+Right"), Ctl::Toggle(pc.enabled))];
                if pc.enabled {
                    let n = pc.sections.iter().filter(|k| crate::panel::SECTIONS.iter().any(|(s, _)| s == *k)).count();
                    let summary = if i18n::en() { format!("{n} sections") } else { format!("{n} bölüm") };
                    panel.push(row(Id::PanelSections, l("Bölümler", "Sections"), "", Ctl::Choice(summary)));
                }
                vec![group(l("Masaüstü", "Desktop"), desk), group(l("Çubuğun yanları", "Beside the bar"), side), group(l("Panel", "Panel"), panel)]
            }
            5 => {
                let sc = &cfg.sound;
                let theme = crate::sound::THEMES.iter().find(|(k, _)| *k == sc.theme).map_or(sc.theme.as_str(), |(_, v)| *v);
                let mut sound = vec![row(Id::SoundOn, l("Bildirim sesi", "Notification sound"), "", Ctl::Toggle(sc.enabled))];
                if !sc.enabled {
                    return vec![group("", sound)];
                }
                sound.push(row(Id::SoundTheme, l("Ses türü", "Sound style"), "", Ctl::Choice(tr(theme).to_string())));
                if !matches!(sc.theme.as_str(), "windows" | "custom") {
                    sound.push(row(Id::SoundVolume, l("Ses seviyesi", "Volume"), "", Ctl::Stepper(format!("%{:.0}", sc.volume * 100.0))));
                }
                if sc.theme == "custom" {
                    let name = std::path::Path::new(&sc.file).file_name().map(|n| n.to_string_lossy().into_owned());
                    let desc = name.unwrap_or_else(|| l("Henüz dosya seçilmedi (.wav)", "No file chosen yet (.wav)").to_string());
                    sound.push(row(Id::SoundFile, l("Ses dosyası", "Sound file"), &desc, Ctl::Button(l("Dosya seç", "Choose file").into(), false)));
                }
                sound.push(row(Id::SoundTest, l("Dene", "Try it"), "", Ctl::Button(l("Dinle", "Listen").into(), false)));
                let when = vec![
                    row(Id::SoundDone, l("Görev bitince", "When a task finishes"), "", Ctl::Toggle(sc.done)),
                    row(Id::SoundAttention, l("Onay ya da yanıt beklerken", "When waiting for approval or an answer"), "", Ctl::Toggle(sc.attention)),
                    row(Id::SoundError, l("Hata olunca", "On errors"), "", Ctl::Toggle(sc.error)),
                ];
                vec![group("", sound), group(l("Claude Code için çal", "Play for Claude Code"), when)]
            }
            _ => vec![
                group(
                    "",
                    vec![
                        row(Id::Language, l("Dil", "Language"), "", Ctl::Choice(label_of(&LANGUAGES, lang))),
                        row(Id::Autostart, l("Windows ile başlat", "Start with Windows"), "", Ctl::Toggle(util::autostart_enabled())),
                    ],
                ),
                group(
                    l("Gelişmiş", "Advanced"),
                    vec![
                        row(Id::OpenConfig, l("Ayar dosyası", "Settings file"), "config.toml", Ctl::Button(l("Aç", "Open").into(), false)),
                        row(Id::Reload, l("Ayarları dosyadan yeniden oku", "Reload settings from the file"), "", Ctl::Button(l("Yükle", "Reload").into(), false)),
                        row(Id::Exit, l("Taskbaroque'u kapat", "Quit Taskbaroque"), l("Windows görev çubuğu geri gelir", "The Windows taskbar comes back"), Ctl::Button(l("Çıkış", "Exit").into(), true)),
                    ],
                ),
            ],
        }
    }

    pub fn draw(&mut self, ctx: &Ctx) {
        let p = &ctx.pal;
        let base = base_color(p);
        let white = p.text;
        let dim = p.dim;
        let accent = Color { a: 1.0, ..p.accent };
        let mut hits = Vec::new();
        let groups = self.groups(ctx.cfg);
        let s = &self.surf;
        s.begin();
        s.fill_round(Rect::new(0.0, 0.0, W, H), 0.0, base);
        // Kenar çubuğu
        s.fill_round(Rect::new(0.0, 0.0, SIDE, H), 0.0, white.alpha(0.035));
        if let Some(logo) = &self.logo {
            s.image(logo, Rect::new(18.0, 16.0, 40.0, 40.0), 0.0);
        }
        s.text("Taskbaroque", Rect::new(64.0, 18.0, SIDE - 70.0, 22.0), 15.0, 700, white, Align::Left);
        s.text(l("Ayarlar", "Settings"), Rect::new(64.0, 38.0, SIDE - 70.0, 18.0), 11.5, 500, dim, Align::Left);
        for (i, (g, trk, en)) in SECTIONS.iter().enumerate() {
            let r = Rect::new(10.0, 76.0 + i as f32 * 40.0, SIDE - 20.0, 36.0);
            let sel = self.section == i;
            if sel {
                s.fill_round(r, 8.0, white.alpha(0.09));
                s.fill_round(Rect::new(r.x, r.y + 10.0, 3.0, 16.0), 1.5, accent);
            } else if self.hover == Some(Hit::Section(i)) {
                s.fill_round(r, 8.0, white.alpha(0.05));
            }
            s.glyph(*g, Rect::new(r.x + 10.0, r.y, 24.0, r.h), 14.0, if sel { accent } else { dim });
            s.text(l(trk, en), Rect::new(r.x + 42.0, r.y, r.w - 46.0, r.h), 13.0, if sel { 600 } else { 400 }, white, Align::Left);
            hits.push((r, Hit::Section(i)));
        }

        // İçerik
        let cx = SIDE + 28.0;
        let cw = W - cx - 28.0;
        s.push_clip(Rect::new(SIDE, 0.0, W - SIDE, H));
        let mut y = 24.0 - self.scroll;
        s.text(l(SECTIONS[self.section].1, SECTIONS[self.section].2), Rect::new(cx, y, cw, 32.0), 22.0, 700, white, Align::Left);
        y += 48.0;

        // Düzen galerisi: küçük ekran çizimleri
        if self.section == 0 {
            s.text(l("Düzen", "Layout"), Rect::new(cx, y, cw, 20.0), 12.5, 600, dim, Align::Left);
            y += 26.0;
            let cols = 4;
            let gap = 12.0;
            let tw = (cw - gap * (cols as f32 - 1.0)) / cols as f32;
            let th = 104.0;
            let cur = config::layout_of(ctx.cfg);
            for (i, (key, name)) in LAYOUTS.iter().enumerate() {
                let r = Rect::new(cx + (i % cols) as f32 * (tw + gap), y + (i / cols) as f32 * (th + gap), tw, th);
                let sel = cur == *key;
                s.fill_round(r, 10.0, white.alpha(if self.hover == Some(Hit::Layout(i)) { 0.08 } else { 0.04 }));
                layout_thumb(s, Rect::new(r.x + 10.0, r.y + 10.0, r.w - 20.0, 62.0), key, p);
                s.text(tr(name), Rect::new(r.x + 12.0, r.y + 76.0, r.w - 24.0, 22.0), 12.0, if sel { 700 } else { 500 }, white, Align::Left);
                if sel {
                    s.stroke_round(r.inset(1.0), 9.0, 2.0, accent);
                }
                hits.push((r, Hit::Layout(i)));
            }
            y += (LAYOUTS.len().div_ceil(cols)) as f32 * (th + gap) + 14.0;
        }

        // Tema galerisi
        if self.section == 0 {
            s.text(l("Tema", "Theme"), Rect::new(cx, y, cw, 20.0), 12.5, 600, dim, Align::Left);
            y += 26.0;
            let cols = 4;
            let gap = 12.0;
            let tw = (cw - gap * (cols as f32 - 1.0)) / cols as f32;
            let th = 78.0;
            for (i, key) in PRESET_KEYS.iter().enumerate() {
                let r = Rect::new(cx + (i % cols) as f32 * (tw + gap), y + (i / cols) as f32 * (th + gap), tw, th);
                let mut c = ctx.cfg.clone();
                c.theme.preset = key.to_string();
                c.theme.overrides = Default::default();
                let tp = c.palette();
                let sel = ctx.cfg.theme.preset == *key;
                s.fill_round(r, 10.0, white.alpha(if self.hover == Some(Hit::Theme(i)) { 0.08 } else { 0.04 }));
                let mini = Rect::new(r.x + 12.0, r.y + 12.0, r.w - 24.0, 30.0);
                skin::panel(s, mini, tp.radius.min(15.0), &tp, true);
                for k in 0..4 {
                    let col = if k == 0 { tp.accent } else { tp.text.alpha(0.55) };
                    s.fill_round(Rect::new(mini.x + 10.0 + k as f32 * 16.0, mini.y + 9.0, 11.0, 11.0), 3.0, col);
                }
                let name = c.theme_list().into_iter().find(|(k, _)| k == key).map(|(_, n)| n).unwrap_or_default();
                s.text(&name, Rect::new(r.x + 12.0, r.y + 48.0, r.w - 24.0, 22.0), 12.0, if sel { 700 } else { 500 }, white, Align::Left);
                if sel {
                    s.stroke_round(r.inset(1.0), 9.0, 2.0, accent);
                }
                hits.push((r, Hit::Theme(i)));
            }
            y += (PRESET_KEYS.len().div_ceil(cols)) as f32 * (th + gap) + 14.0;
        }

        for g in &groups {
            if !g.title.is_empty() {
                s.text(&g.title, Rect::new(cx + 2.0, y, cw, 20.0), 12.5, 600, dim, Align::Left);
                y += 26.0;
            }
            let heights: Vec<f32> = g.rows.iter().map(|rd| row_height(s, rd, cw)).collect();
            s.fill_round(Rect::new(cx, y, cw, heights.iter().sum()), 10.0, white.alpha(0.04));
            for (i, (rd, rh)) in g.rows.iter().zip(&heights).enumerate() {
                let r = Rect::new(cx, y, cw, *rh);
                if i > 0 {
                    s.fill_round(Rect::new(cx + 16.0, y, cw - 32.0, 1.0), 0.0, white.alpha(0.06));
                }
                y += rh;
                if let Ctl::Chips(chips) = &rd.ctl {
                    let (rects, _) = chip_rects(s, chips, r.x + 16.0, r.y + 14.0, r.w - 32.0);
                    for ((id, label, on), c) in chips.iter().zip(rects) {
                        let h = self.hover == Some(Hit::Row(*id));
                        if *on {
                            s.fill_round(c, 15.0, accent.alpha(if h { 0.3 } else { 0.2 }));
                            s.stroke_round(c.inset(0.5), 14.5, 1.0, accent.alpha(0.8));
                            s.glyph('\u{E73E}', Rect::new(c.x + 8.0, c.y, 18.0, c.h), 10.0, white);
                        } else {
                            s.fill_round(c, 15.0, white.alpha(if h { 0.1 } else { 0.05 }));
                            s.glyph('\u{E710}', Rect::new(c.x + 8.0, c.y, 18.0, c.h), 10.0, dim);
                        }
                        s.text(label, Rect::new(c.x + 26.0, c.y, c.w - 32.0, c.h), 12.5, 500, if *on { white } else { dim }, Align::Left);
                        hits.push((c, Hit::Row(*id)));
                    }
                    continue;
                }
                let hov = matches!(self.hover, Some(Hit::Row(id)) | Some(Hit::Step(id, _)) if id == rd.id);
                if hov {
                    s.fill_round(r.inset(2.0), 8.0, white.alpha(0.03));
                }
                if rd.desc.is_empty() {
                    s.text(&rd.title, Rect::new(r.x + 16.0, r.y, r.w - 260.0, r.h), 13.0, 500, white, Align::Left);
                } else {
                    s.text(&rd.title, Rect::new(r.x + 16.0, r.y + 10.0, r.w - 260.0, 20.0), 13.0, 500, white, Align::Left);
                    s.text(&rd.desc, Rect::new(r.x + 16.0, r.y + 30.0, r.w - 260.0, 18.0), 11.5, 400, dim, Align::Left);
                }
                let my = r.y + r.h / 2.0;
                let right = r.x + r.w - 16.0;
                match &rd.ctl {
                    Ctl::Toggle(on) => {
                        let t = Rect::new(right - 40.0, my - 10.0, 40.0, 20.0);
                        if *on {
                            s.fill_round(t, 10.0, accent);
                            s.fill_circle(t.x + t.w - 10.0, my, 6.0, p.on_accent);
                        } else {
                            s.stroke_round(t.inset(0.75), 9.25, 1.5, white.alpha(0.5));
                            s.fill_circle(t.x + 10.0, my, 5.0, white.alpha(0.7));
                        }
                        hits.push((r, Hit::Row(rd.id)));
                    }
                    Ctl::Choice(v) => {
                        let c = Rect::new(right - 190.0, my - 15.0, 190.0, 30.0);
                        s.fill_round(c, 8.0, white.alpha(if hov { 0.12 } else { 0.08 }));
                        s.text(v, Rect::new(c.x + 12.0, c.y, c.w - 40.0, c.h), 12.5, 500, white, Align::Left);
                        s.glyph('\u{E70D}', Rect::new(c.x + c.w - 30.0, c.y, 24.0, c.h), 10.0, dim);
                        hits.push((r, Hit::Row(rd.id)));
                    }
                    Ctl::Stepper(v) => {
                        let plus = Rect::new(right - 30.0, my - 15.0, 30.0, 30.0);
                        let minus = Rect::new(right - 110.0, my - 15.0, 30.0, 30.0);
                        for (b, g, d) in [(minus, '\u{E738}', -1), (plus, '\u{E710}', 1)] {
                            let h = self.hover == Some(Hit::Step(rd.id, d));
                            s.fill_round(b, 8.0, white.alpha(if h { 0.16 } else { 0.08 }));
                            s.glyph(g, b, 11.0, white);
                            hits.push((b, Hit::Step(rd.id, d)));
                        }
                        s.text(v, Rect::new(minus.x + 30.0, my - 15.0, 50.0, 30.0), 13.0, 600, white, Align::Center);
                    }
                    Ctl::Input(current) => {
                        let c = Rect::new(right - 190.0, my - 15.0, 190.0, 30.0);
                        let tr_ = Rect::new(c.x + 12.0, c.y, c.w - 24.0, c.h);
                        match &self.edit {
                            Some(text) => {
                                s.fill_round(c, 8.0, white.alpha(0.12));
                                s.stroke_round(c.inset(0.5), 7.5, 1.0, accent);
                                s.push_clip(c);
                                s.text(text, tr_, 12.5, 500, white, Align::Left);
                                let cx = tr_.x + s.measure(text, 12.5, 500) + 1.0;
                                s.fill_round(Rect::new(cx, my - 8.0, 1.5, 16.0), 0.0, white);
                                s.pop_clip();
                            }
                            None => {
                                s.fill_round(c, 8.0, white.alpha(if hov { 0.12 } else { 0.08 }));
                                s.text(current, Rect::new(c.x + 12.0, c.y, c.w - 40.0, c.h), 12.5, 500, white, Align::Left);
                                s.glyph('\u{E721}', Rect::new(c.x + c.w - 30.0, c.y, 24.0, c.h), 11.0, dim);
                            }
                        }
                        hits.push((r, Hit::Row(rd.id)));
                    }
                    Ctl::Swatch(c) => {
                        let b = Rect::new(right - 120.0, my - 15.0, 120.0, 30.0);
                        s.fill_round(b, 8.0, white.alpha(if hov { 0.14 } else { 0.08 }));
                        s.fill_round(Rect::new(b.x + 6.0, b.y + 6.0, 18.0, 18.0), 5.0, *c);
                        s.stroke_round(Rect::new(b.x + 6.5, b.y + 6.5, 17.0, 17.0), 4.5, 1.0, white.alpha(0.3));
                        let hex = format!("#{:02X}{:02X}{:02X}", (c.r * 255.0) as u8, (c.g * 255.0) as u8, (c.b * 255.0) as u8);
                        s.text(&hex, Rect::new(b.x + 30.0, b.y, b.w - 36.0, b.h), 12.0, 600, white, Align::Left);
                        hits.push((r, Hit::Row(rd.id)));
                    }
                    Ctl::Button(label, danger) => {
                        let bw = s.measure(label, 12.5, 600) + 32.0;
                        let b = Rect::new(right - bw, my - 15.0, bw, 30.0);
                        let c = if *danger { Color::rgba(196, 43, 28, 255) } else { white.alpha(if hov { 0.16 } else { 0.1 }) };
                        s.fill_round(b, 8.0, c);
                        s.text(label, b, 12.5, 600, if *danger { Color::rgba(255, 255, 255, 255) } else { white }, Align::Center);
                        hits.push((b, Hit::Row(rd.id)));
                    }
                    Ctl::Buttons(list) => {
                        let mut x = right;
                        for (id, label) in list.iter().rev() {
                            let bw = s.measure(label, 12.5, 600) + 32.0;
                            x -= bw;
                            let b = Rect::new(x, my - 15.0, bw, 30.0);
                            let h = self.hover == Some(Hit::Row(*id));
                            s.fill_round(b, 8.0, white.alpha(if h { 0.16 } else { 0.1 }));
                            s.text(label, b, 12.5, 600, white, Align::Center);
                            hits.push((b, Hit::Row(*id)));
                            x -= 8.0;
                        }
                    }
                    Ctl::Chips(_) => {}
                }
            }
            y += 22.0;
        }
        if self.section == SECTIONS.len() - 1 {
            if let Some(logo) = &self.logo {
                s.image(logo, Rect::new(cx + cw / 2.0 - 60.0, y + 16.0, 120.0, 120.0), 0.0);
            }
            s.text(concat!("Taskbaroque ", env!("CARGO_PKG_VERSION")), Rect::new(cx, y + 142.0, cw, 22.0), 13.0, 600, dim, Align::Center);
            y += 180.0;
        }
        s.pop_clip();
        s.end();
        self.content_h = y + self.scroll + 20.0;
        self.hits = hits;
        self.blit();
    }

    fn blit(&self) {
        unsafe {
            let dc = GetDC(self.hwnd);
            self.surf.blit(dc);
            ReleaseDC(self.hwnd, dc);
        }
    }

    fn hit(&self, lp: LPARAM) -> Option<Hit> {
        let x = (lp.0 & 0xFFFF) as i16 as f32 / self.surf.scale;
        let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / self.surf.scale;
        self.hits.iter().find(|(r, _)| r.contains(x, y)).map(|(_, h)| *h)
    }

    fn choose(&self, pal: &Palette, options: Vec<(String, bool)>) -> Option<usize> {
        let entries = options.into_iter().enumerate().map(|(i, (label, on))| Entry::check(i as u32 + 1, label, on)).collect();
        let mut c = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut c);
        }
        menu::popup(pal, self.mon, entries, c, false).map(|i| (i & !menu::RIGHT) as usize - 1)
    }

    fn click(&mut self, h: Hit, ctx: &Ctx) -> Option<SettingsOut> {
        let cfg = ctx.cfg;
        let b = &cfg.bar;
        let flag = |key: &str, v: bool| config::set_bar_flag(key, v);
        match h {
            Hit::Section(i) => {
                self.section = i;
                self.scroll = 0.0;
                return None;
            }
            Hit::Theme(i) => config::set_theme(PRESET_KEYS[i]),
            Hit::Layout(i) => config::set_layout(LAYOUTS[i].0),
            Hit::Step(id, d) => match id {
                Id::IconSize => config::set_value("bar", "icon_size", (b.icon_size as i64 + 2 * d as i64).clamp(16, 32)),
                Id::MagnifyScale => config::set_value("bar", "magnify_scale", ((b.magnify_scale() + 0.1 * d as f32).clamp(1.2, 2.2) * 10.0).round() as f64 / 10.0),
                Id::PetSize => config::set_value("pet", "size", ((cfg.pet.size + 0.1 * d as f32).clamp(0.5, 2.0) * 10.0).round() as f64 / 10.0),
                Id::SoundVolume => {
                    let v = ((cfg.sound.volume + 0.1 * d as f32).clamp(0.1, 1.0) * 10.0).round() / 10.0;
                    config::set_value("sound", "volume", v as f64);
                    crate::sound::play(&config::SoundCfg { volume: v, ..cfg.sound.clone() }, "done");
                }
                _ => return None,
            },
            Hit::Row(id) => match id {
                Id::Language => {
                    let cur = if cfg.general.language.is_empty() { "auto" } else { cfg.general.language.as_str() };
                    let opts = LANGUAGES.iter().map(|(k, v)| (tr(v).to_string(), cur == *k)).collect();
                    config::set_language(LANGUAGES[self.choose(&ctx.pal, opts)?].0);
                }
                Id::BarEnabled => config::set_bar_enabled(!b.enabled),
                Id::Position => {
                    let opts = vec![(l("Alt", "Bottom").to_string(), !b.top()), (l("Üst", "Top").to_string(), b.top())];
                    config::set_value("bar", "position", ["bottom", "top"][self.choose(&ctx.pal, opts)?]);
                }
                Id::Monitors => {
                    let opts = vec![(l("Tüm ekranlar", "All screens").to_string(), b.all_monitors()), (l("Ana ekran", "Main screen").to_string(), !b.all_monitors())];
                    config::set_value("bar", "monitors", ["all", "primary"][self.choose(&ctx.pal, opts)?]);
                }
                Id::PerMonitor => flag("windows_per_monitor", !b.windows_per_monitor),
                Id::ShowMedia => flag("show_media", !b.show_media),
                Id::ShowWeather => flag("show_weather", !b.show_weather),
                Id::ShowSys => flag("show_sysinfo", !b.show_sysinfo),
                Id::Hotkeys => flag("hotkeys", !b.hotkeys),
                Id::ShowClock => flag("show_clock", !b.show_clock),
                Id::Seconds => flag("clock_seconds", !b.clock_seconds),
                Id::ShowTray => flag("show_tray", !b.show_tray),
                Id::HiddenApps => config::clear_hidden_apps(),
                Id::MutedBadges => config::clear_muted_badges(),
                Id::NotchMode => {
                    let opts = NOTCH_MODES.iter().map(|(k, v)| (tr(v).to_string(), cfg.notch.mode == *k)).collect();
                    config::set_notch_mode(NOTCH_MODES[self.choose(&ctx.pal, opts)?].0);
                }
                Id::NotchEdge => {
                    let opts = NOTCH_EDGES.iter().map(|(k, v)| (tr(v).to_string(), cfg.notch.edge == *k)).collect();
                    let edge = NOTCH_EDGES[self.choose(&ctx.pal, opts)?].0;
                    config::set_notch_place(edge, 0.5, cfg.notch.monitor);
                }
                Id::NotchLock => config::set_value("notch", "locked", !cfg.notch.locked),
                Id::NotchApprovals => config::set_value("notch", "approvals", !cfg.notch.approvals),
                Id::NotchTab(i) => {
                    let all: Vec<&str> = crate::notch::tab_choices().map(|(k, _)| k).collect();
                    let flip = *all.get(i)?;
                    let on = |k: &str| cfg.notch.tabs.is_empty() || cfg.notch.tabs.iter().any(|x| x == k);
                    let keys: Vec<&str> = all.iter().copied().filter(|k| on(k) != (*k == flip)).collect();
                    // En az bir sekme kalmalı
                    if keys.is_empty() {
                        return None;
                    }
                    config::set_list("notch", "tabs", &keys);
                }
                Id::NotchMonitor => {
                    let opts = (1..=self.monitors.max(1)).map(|i| (format!("{} {i}", l("Ekran", "Screen")), cfg.notch.monitor == i)).collect();
                    config::set_value("notch", "monitor", self.choose(&ctx.pal, opts)? as i64 + 1);
                }
                Id::PetEnabled => config::set_pet(if cfg.pet.enabled { None } else { Some(cfg.pet.kind.as_str()) }),
                Id::PetPixel => config::set_value("pet", "pixel", !cfg.pet.pixel),
                Id::PetKind => {
                    let opts = PET_KINDS.iter().map(|(k, v)| (tr(v).to_string(), cfg.pet.kind == *k)).collect();
                    config::set_pet(Some(PET_KINDS[self.choose(&ctx.pal, opts)?].0));
                }
                Id::Terrain => flag("terrain", !b.terrain),
                Id::WallAccent => config::set_value("general", "wallpaper_accent", !cfg.general.wallpaper_accent),
                Id::StartMenu => {
                    let win = b.start_menu == "windows";
                    let opts = vec![(l("Taskbaroque başlatıcı", "Taskbaroque launcher").to_string(), !win), (l("Windows menüsü", "Windows menu").to_string(), win)];
                    config::set_value("bar", "start_menu", ["launcher", "windows"][self.choose(&ctx.pal, opts)?]);
                }
                Id::IcsAdd => {
                    let text = crate::system::clipboard_text(self.hwnd).unwrap_or_default();
                    let url = text.trim();
                    if url.starts_with("http") || url.starts_with("webcal") {
                        config::add_ics(url);
                    } else {
                        crate::util::message_box(l("Panoda bir takvim bağlantısı yok. Önce ICS bağlantısını kopyala.", "No calendar link on the clipboard. Copy the ICS link first."));
                        return None;
                    }
                }
                Id::IcsClear => config::clear_ics(),
                Id::Github => config::set_value("github", "enabled", !cfg.github.enabled),
                Id::SoundOn => config::set_value("sound", "enabled", !cfg.sound.enabled),
                Id::SoundDone => config::set_value("sound", "done", !cfg.sound.done),
                Id::SoundAttention => config::set_value("sound", "attention", !cfg.sound.attention),
                Id::SoundError => config::set_value("sound", "error", !cfg.sound.error),
                Id::SoundTheme => {
                    let themes = crate::sound::THEMES;
                    let opts = themes.iter().map(|(k, v)| (tr(v).to_string(), cfg.sound.theme == *k)).collect();
                    let key = themes[self.choose(&ctx.pal, opts)?].0;
                    let mut sc = cfg.sound.clone();
                    sc.theme = key.to_string();
                    if key == "custom" && !std::path::Path::new(&sc.file).is_file() {
                        if let Some(f) = pick_wav(self.hwnd) {
                            sc.file = f.to_string_lossy().into_owned();
                            config::set_value("sound", "file", sc.file.as_str());
                        }
                    }
                    config::set_value("sound", "theme", key);
                    crate::sound::play(&sc, "done");
                }
                Id::SoundFile => {
                    let f = pick_wav(self.hwnd)?;
                    let path = f.to_string_lossy().into_owned();
                    config::set_value("sound", "file", path.as_str());
                    crate::sound::play(&config::SoundCfg { file: path, theme: "custom".into(), ..cfg.sound.clone() }, "done");
                }
                Id::SoundTest => {
                    // Üç sesi aralıklarla çal (PlaySound aynı anda tek ses çalar)
                    let sc = cfg.sound.clone();
                    std::thread::spawn(move || {
                        for kind in ["done", "attention", "error"] {
                            crate::sound::play(&sc, kind);
                            std::thread::sleep(std::time::Duration::from_millis(1300));
                        }
                    });
                    return None;
                }
                Id::City => {
                    if self.edit.is_none() && !self.searching {
                        self.edit = Some(String::new());
                    }
                    return None;
                }
                Id::TerrainStyle => {
                    let keys = terrain_keys();
                    let opts = keys.iter().map(|k| (terrain_label(k), b.terrain_style == *k)).collect();
                    config::set_value("bar", "terrain_style", keys[self.choose(&ctx.pal, opts)?]);
                }
                Id::Car => flag("car", !b.car),
                Id::Show => flag("show", !b.show),
                Id::StartIcon => config::set_start_icon(Some(&pick_image(self.hwnd)?)),
                Id::AccentColor => config::set_custom_color("accent", pick_color(self.hwnd, ctx.pal.accent)?),
                Id::BarColor => config::set_custom_color("bar", pick_color(self.hwnd, ctx.pal.bar_bg)?),
                Id::TextColor => config::set_custom_color("text", pick_color(self.hwnd, ctx.pal.text)?),
                Id::ResetColors => config::reset_custom_colors(),
                Id::ImportPins => {
                    if crate::bar::import_windows_pins(&b.pinned, true).is_none() {
                        crate::util::message_box(l("Eklenecek yeni sabitlenmiş uygulama bulunamadı.", "No new pinned apps to import."));
                        return None;
                    }
                }
                Id::StartIconReset => {
                    if b.start_icon.is_empty() {
                        return None;
                    }
                    config::set_start_icon(None);
                }
                Id::Widget(i) => config::set_widget_enabled(i, !cfg.widgets.get(i)?.enabled),
                Id::AddWidget => {
                    let opts = WIDGET_KINDS.iter().map(|(_, v)| (tr(v).to_string(), false)).collect();
                    config::add_widget(WIDGET_KINDS[self.choose(&ctx.pal, opts)?].0, 1);
                }
                Id::SideLeft | Id::SideRight => {
                    let (key, list) = if id == Id::SideLeft { ("side_left", &b.side_left) } else { ("side_right", &b.side_right) };
                    let kinds = crate::side::KINDS;
                    let opts = kinds.iter().map(|(k, _)| (tr(config::widget_label(k)).to_string(), list.iter().any(|x| x == k))).collect();
                    config::toggle_side(key, kinds[self.choose(&ctx.pal, opts)?].0);
                }
                Id::Panel => config::set_value("panel", "enabled", !cfg.panel.enabled),
                Id::PanelSections => {
                    let cur = &cfg.panel.sections;
                    let all = crate::panel::SECTIONS;
                    let opts = all.iter().map(|(k, v)| (tr(v).to_string(), cur.iter().any(|x| x == k))).collect();
                    let pick = all[self.choose(&ctx.pal, opts)?].0;
                    // Varsayılan sırayı korur
                    let on = |k: &str| (k == pick) != cur.iter().any(|x| x == k);
                    let keys: Vec<&str> = all.iter().map(|(k, _)| *k).filter(|k| on(k)).collect();
                    config::set_panel_sections(&keys);
                }
                Id::Lock => config::save_locked(!cfg.general.locked),
                Id::Autostart => {
                    util::set_autostart(!util::autostart_enabled());
                    return None;
                }
                Id::OpenConfig => {
                    util::open_path(&config::path());
                    return None;
                }
                Id::Reload => {}
                Id::Exit => return Some(SettingsOut::Exit),
                Id::Magnify => config::set_value("bar", "magnify", !b.magnify()),
                Id::IconSize | Id::MagnifyScale | Id::PetSize | Id::SoundVolume => return None,
            },
        }
        Some(SettingsOut::Reload)
    }

    pub fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM, ctx: &Ctx) -> Option<Option<SettingsOut>> {
        match msg {
            WM_PAINT => unsafe {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(self.hwnd, &mut ps);
                self.surf.blit(dc);
                let _ = EndPaint(self.hwnd, &ps);
            },
            WM_ERASEBKGND => return Some(None),
            WM_MOUSEMOVE => {
                if !self.tracking {
                    let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
                    unsafe {
                        let _ = TrackMouseEvent(&mut tme);
                    }
                    self.tracking = true;
                }
                let h = self.hit(lp);
                if h != self.hover {
                    self.hover = h;
                    self.draw(ctx);
                }
            }
            WM_MOUSELEAVE_ => {
                self.tracking = false;
                if self.hover.take().is_some() {
                    self.draw(ctx);
                }
            }
            WM_MOUSEWHEEL => {
                let delta = (wp.0 >> 16) as u16 as i16 as f32 / 120.0;
                let max = (self.content_h - H).max(0.0);
                self.scroll = (self.scroll - delta * 60.0).clamp(0.0, max);
                self.draw(ctx);
            }
            WM_CHAR if self.edit.is_some() => {
                let c = char::from_u32(wp.0 as u32).unwrap_or('\0');
                match c {
                    '\u{1b}' => self.edit = None,
                    '\u{8}' => {
                        self.edit.as_mut().map(|t| t.pop());
                    }
                    '\r' => {
                        let q = self.edit.take().unwrap_or_default();
                        if !q.trim().is_empty() {
                            self.searching = true;
                            let hwnd = self.hwnd.0 as isize;
                            std::thread::spawn(move || {
                                let found = crate::weather::find_place(&q);
                                if let Some((name, lat, lon)) = &found {
                                    config::set_weather_place(name, *lat, *lon);
                                }
                                unsafe {
                                    let _ = PostMessageW(util::hwnd(hwnd), WM_APP_PLACE, WPARAM(found.is_some() as usize), LPARAM(0));
                                }
                            });
                        }
                    }
                    c if !c.is_control() && self.edit.as_ref().is_some_and(|t| t.chars().count() < 40) => {
                        if let Some(t) = self.edit.as_mut() { t.push(c) }
                    }
                    _ => {}
                }
                self.draw(ctx);
            }
            WM_APP_PLACE => {
                self.searching = false;
                if wp.0 == 0 {
                    self.draw(ctx);
                    util::message_box(l("Bu isimde bir şehir bulunamadı.", "No city found with that name."));
                    return Some(None);
                }
                return Some(Some(SettingsOut::Reload));
            }
            WM_LBUTTONUP => {
                if self.edit.is_some() && self.hit(lp) != Some(Hit::Row(Id::City)) {
                    self.edit = None;
                }
                let out = self.hit(lp).and_then(|h| self.click(h, ctx));
                self.draw(ctx);
                return Some(out);
            }
            _ => return None,
        }
        Some(None)
    }
}

impl Drop for Settings {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// Pencere zemini: temanın arka planı koyu bir tabana karıştırılmış (opak)
pub(crate) fn base_color(p: &Palette) -> Color {
    let dark = p.text.r > 0.5;
    let base = if dark { Color::rgba(28, 28, 32, 255) } else { Color::rgba(243, 243, 245, 255) };
    let bg = p.bg;
    let mix = |a: f32, b: f32| a * bg.a * 0.35 + b * (1.0 - bg.a * 0.35);
    Color { r: mix(bg.r, base.r), g: mix(bg.g, base.g), b: mix(bg.b, base.b), a: 1.0 }
}

fn chip_rects(s: &Surface, chips: &[(Id, String, bool)], x: f32, y: f32, w: f32) -> (Vec<Rect>, f32) {
    let (mut cx, mut cy) = (x, y);
    let mut out = Vec::new();
    for (_, label, _) in chips {
        let cw = s.measure(label, 12.5, 500) + 40.0;
        if cx + cw > x + w && cx > x {
            cx = x;
            cy += 38.0;
        }
        out.push(Rect::new(cx, cy, cw, 30.0));
        cx += cw + 8.0;
    }
    (out, cy + 30.0 - y)
}

fn row_height(s: &Surface, rd: &RowDef, cw: f32) -> f32 {
    match &rd.ctl {
        Ctl::Chips(chips) => chip_rects(s, chips, 0.0, 0.0, cw - 32.0).1 + 28.0,
        _ if rd.desc.is_empty() => 48.0,
        _ => 58.0,
    }
}

/// Seçili temanın renkleri elle değiştirilmiş mi
fn custom_colors(cfg: &Config) -> bool {
    let mut c = cfg.clone();
    c.theme.overrides = Default::default();
    let (a, b) = (cfg.palette(), c.palette());
    let same = |x: Color, y: Color| (x.r - y.r).abs() + (x.g - y.g).abs() + (x.b - y.b).abs() < 0.01;
    !(same(a.accent, b.accent) && same(a.bar_bg, b.bar_bg) && same(a.text, b.text))
}

fn terrain_keys() -> Vec<&'static str> {
    let mut v = vec!["road"];
    v.extend(crate::scene::SCENES.iter().map(|(k, _)| *k));
    v
}

fn terrain_label(key: &str) -> String {
    match key {
        "road" => l("Yol", "Road").into(),
        k => crate::scene::SCENES.iter().find(|(s, _)| *s == k).map_or_else(|| l("Yol", "Road").into(), |(_, n)| tr(n).to_string()),
    }
}

fn pick_wav(owner: HWND) -> Option<std::path::PathBuf> {
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FILEMUSTEXIST, SIGDN_FILESYSPATH};
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let name = windows::core::HSTRING::from(l("Ses dosyaları (.wav)", "Sound files (.wav)"));
        let filter = [COMDLG_FILTERSPEC { pszName: windows::core::PCWSTR(name.as_ptr()), pszSpec: w!("*.wav") }];
        dlg.SetFileTypes(&filter).ok()?;
        let title = windows::core::HSTRING::from(l("Bildirim sesi seç", "Choose a notification sound"));
        let _ = dlg.SetTitle(&title);
        let _ = dlg.SetOptions(dlg.GetOptions().ok()? | FOS_FILEMUSTEXIST);
        if let Ok(media) = windows::Win32::UI::Shell::SHCreateItemFromParsingName::<_, _, windows::Win32::UI::Shell::IShellItem>(&windows::core::HSTRING::from("C:\\Windows\\Media"), None) {
            let _ = dlg.SetFolder(&media);
        }
        dlg.Show(owner).ok()?;
        let item = dlg.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        path.map(std::path::PathBuf::from)
    }
}

fn pick_image(owner: HWND) -> Option<std::path::PathBuf> {
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FILEMUSTEXIST, SIGDN_FILESYSPATH};
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let name = windows::core::HSTRING::from(l("Görseller", "Images"));
        let filter = [COMDLG_FILTERSPEC { pszName: windows::core::PCWSTR(name.as_ptr()), pszSpec: w!("*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.ico") }];
        dlg.SetFileTypes(&filter).ok()?;
        let title = windows::core::HSTRING::from(l("Başlat simgesi seç", "Choose Start icon"));
        let _ = dlg.SetTitle(&title);
        let _ = dlg.SetOptions(dlg.GetOptions().ok()? | FOS_FILEMUSTEXIST);
        dlg.Show(owner).ok()?;
        let item = dlg.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        path.map(std::path::PathBuf::from)
    }
}

/// Windows renk seçicisi; iptal edilirse None
fn pick_color(owner: HWND, cur: Color) -> Option<Color> {
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::UI::Controls::Dialogs::{ChooseColorW, CC_ANYCOLOR, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW};
    thread_local! {
        static CUSTOM: std::cell::RefCell<[COLORREF; 16]> = const { std::cell::RefCell::new([COLORREF(0x00FF_FFFF); 16]) };
    }
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    CUSTOM.with(|cust| {
        let mut cust = cust.borrow_mut();
        let mut cc = CHOOSECOLORW {
            lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
            hwndOwner: owner,
            rgbResult: COLORREF(b(cur.r) | b(cur.g) << 8 | b(cur.b) << 16),
            lpCustColors: cust.as_mut_ptr(),
            Flags: CC_RGBINIT | CC_FULLOPEN | CC_ANYCOLOR,
            ..Default::default()
        };
        unsafe { ChooseColorW(&mut cc) }.as_bool().then(|| {
            let v = cc.rgbResult.0;
            Color::rgba((v & 0xFF) as u8, (v >> 8 & 0xFF) as u8, (v >> 16 & 0xFF) as u8, 255)
        })
    })
}

/// Düzen galerisindeki küçük ekran: masaüstü ve o düzenin çubukları
fn layout_thumb(s: &Surface, r: Rect, key: &str, p: &Palette) {
    let a = Color { a: 1.0, ..p.accent };
    s.fill_round_grad(r, 7.0, &[Color { r: a.r * 0.55, g: a.g * 0.55, b: a.b * 0.55, a: 1.0 }, Color::rgba(18, 18, 26, 255)], true);
    let bar = Color { a: 0.92, ..p.bar_bg };
    let icon = p.text.alpha(0.75);
    let icons = |x0: f32, y: f32, n: usize, sz: f32, big: Option<usize>| {
        let mut x = x0;
        for k in 0..n {
            let z = if big == Some(k) { sz * 1.6 } else if big.is_some_and(|b| b.abs_diff(k) == 1) { sz * 1.25 } else { sz };
            s.fill_round(Rect::new(x, y + sz - z, z, z), z * 0.25, if k == 0 { a } else { icon });
            x += z + 3.0;
        }
    };
    let (x, y, w, h) = (r.x, r.y, r.w, r.h);
    match key {
        "win11" | "win10" | "top" => {
            let bh = 9.0;
            let by = if key == "top" { y } else { y + h - bh };
            let br = Rect::new(x, by, w, bh);
            s.push_clip(r);
            s.fill_round(br, if key == "top" { 0.0 } else { 0.0 }, bar);
            s.pop_clip();
            let n = 6;
            let span = n as f32 * 8.0;
            let x0 = if key == "win10" { x + 5.0 } else { x + (w - span) / 2.0 };
            icons(x0, by + 2.0, n, 5.0, None);
            s.fill_round(Rect::new(x + w - 18.0, by + 3.0, 13.0, 3.0), 1.5, icon);
        }
        "floating" => {
            let bw = w * 0.62;
            let br = Rect::new(x + (w - bw) / 2.0, y + h - 15.0, bw, 11.0);
            s.fill_round(br, 5.5, bar);
            icons(br.x + 6.0, br.y + 3.0, 6, 5.0, None);
            s.fill_round(Rect::new(br.x + br.w - 17.0, br.y + 4.0, 11.0, 3.0), 1.5, icon);
        }
        "modular" => {
            let y0 = y + h - 15.0;
            let parts = [(x + w * 0.16, 12.0), (x + w * 0.16 + 16.0, w * 0.4), (x + w * 0.16 + 20.0 + w * 0.4, w * 0.2)];
            for (k, (px, pw)) in parts.iter().enumerate() {
                s.fill_round(Rect::new(*px, y0, *pw, 11.0), 4.0, bar);
                if k == 1 {
                    icons(px + 4.0, y0 + 3.0, 5, 5.0, None);
                }
            }
            s.fill_round(Rect::new(x + w * 0.16 + 3.5, y0 + 3.0, 5.0, 5.0), 1.5, a);
        }
        "dock" | "macos" => {
            if key == "macos" {
                s.push_clip(r);
                s.fill_round(Rect::new(x, y, w, 6.0), 0.0, bar);
                s.pop_clip();
                s.fill_round(Rect::new(x + 4.0, y + 2.0, 3.0, 2.0), 1.0, icon);
                s.fill_round(Rect::new(x + 10.0, y + 2.0, 12.0, 2.0), 1.0, icon);
                s.fill_round(Rect::new(x + w - 16.0, y + 2.0, 12.0, 2.0), 1.0, icon);
            }
            let bw = w * 0.5;
            let br = Rect::new(x + (w - bw) / 2.0, y + h - 14.0, bw, 11.0);
            s.fill_round(br, 4.0, bar);
            icons(br.x + 5.0, br.y + 2.5, 6, 6.0, if key == "macos" { Some(2) } else { None });
        }
        _ => {}
    }
    s.stroke_round(r.inset(0.5), 6.5, 1.0, Color::rgba(255, 255, 255, 30));
}
