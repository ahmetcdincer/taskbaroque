//! macOS düzenindeki üst menü çubuğu: solda Başlat ve öndeki uygulamanın adı, sağda medya,
//! ağ/ses/pil, tarih-saat ve kenar paneli düğmesi. Ekranın üstünde yer ayırır (appbar).

use windows::core::Result;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_A, VK_N};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::app::{create_layered, Action, Ctx};
use crate::gfx::{Align, Color, Rect, Surface};
use crate::i18n::tr;
use crate::media::MediaCmd;
use crate::monitors::Monitor;
use crate::util;

pub const MENUBAR_WND: isize = 5;
const H: f32 = 28.0;
const TIMER_POLL: usize = 31;
const WM_MOUSELEAVE_: u32 = 0x02A3;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Start,
    App,
    Media,
    Quick,
    Clock,
    Panel,
}

pub struct MenuBar {
    pub hwnd: HWND,
    mon: Monitor,
    surf: Surface,
    hits: Vec<(Rect, Hit)>,
    hover: Option<Hit>,
    tracking: bool,
    sig: String,
    /// Öndeki pencere ve adı (her seferinde dosya sürümü okunmasın)
    app: (isize, String),
    hidden: bool,
}

const DAYS_TR: [&str; 7] = ["Paz", "Pzt", "Sal", "Çar", "Per", "Cum", "Cmt"];
const DAYS_EN: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS_TR: [&str; 12] = ["Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas", "Ara"];
const MONTHS_EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

impl MenuBar {
    pub fn new(ctx: &Ctx, mon: Monitor) -> Result<MenuBar> {
        let sc = mon.scale;
        let w = (mon.rect.right - mon.rect.left) as f32 / sc;
        let hwnd = create_layered(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)?;
        let surf = Surface::new(w, H, sc, &ctx.pal.font)?;
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, MENUBAR_WND);
            SetTimer(hwnd, TIMER_POLL, 250, None);
        }
        let mut m = MenuBar { hwnd, mon, surf, hits: Vec::new(), hover: None, tracking: false, sig: String::new(), app: (0, String::new()), hidden: false };
        let mut abd = m.abd();
        unsafe {
            SHAppBarMessage(ABM_NEW, &mut abd);
        }
        m.reposition();
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        m.paint(ctx, true);
        Ok(m)
    }

    fn abd(&self) -> APPBARDATA {
        APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: self.hwnd,
            uEdge: ABE_TOP,
            rc: self.mon.rect,
            ..Default::default()
        }
    }

    pub fn reposition(&mut self) {
        let h = self.surf.h_px;
        let mut abd = self.abd();
        abd.rc.bottom = abd.rc.top + h;
        unsafe {
            SHAppBarMessage(ABM_QUERYPOS, &mut abd);
            abd.rc.bottom = abd.rc.top + h;
            SHAppBarMessage(ABM_SETPOS, &mut abd);
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, self.mon.rect.left, abd.rc.top, self.surf.w_px, h, SWP_NOACTIVATE);
        }
    }

    /// Öndeki uygulamanın görünen adı
    fn app_name(&mut self) -> String {
        let fg = unsafe { GetForegroundWindow() };
        if fg.0.is_null() || fg == self.hwnd {
            return self.app.1.clone();
        }
        if self.app.0 == fg.0 as isize {
            return self.app.1.clone();
        }
        let path = util::process_path(fg).unwrap_or_default();
        let exe = std::path::Path::new(&path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let name = match exe.to_lowercase().as_str() {
            "explorer" => {
                let mut cls = [0u16; 64];
                let n = unsafe { GetClassNameW(fg, &mut cls) } as usize;
                let cls = String::from_utf16_lossy(&cls[..n]);
                if cls == "Progman" || cls == "WorkerW" || cls == "Shell_TrayWnd" {
                    tr("Masaüstü").to_string()
                } else {
                    tr("Dosya Gezgini").to_string()
                }
            }
            // Mağaza uygulamaları: pencere başlığı uygulamanın adıdır
            "applicationframehost" => crate::preview::window_title(fg),
            _ => util::file_description(&path).filter(|d| !d.trim().is_empty()).unwrap_or(exe),
        };
        let name: String = name.chars().take(40).collect();
        self.app = (fg.0 as isize, name.clone());
        name
    }

    fn signature(&mut self, ctx: &Ctx) -> String {
        let t = &ctx.now;
        let sec = if ctx.cfg.menubar.seconds { t.sec } else { 0 };
        let app = self.app_name();
        format!(
            "{app}|{}:{}:{sec}|{:?}|{}|{}|{:?}|{}",
            t.hour,
            t.min,
            self.hover,
            ctx.media.title,
            ctx.media.playing,
            ctx.feeds.battery.map(|b| b.percent),
            ctx.pal.accent.r
        )
    }

    pub fn paint(&mut self, ctx: &Ctx, force: bool) {
        let sig = self.signature(ctx);
        if !force && sig == self.sig {
            return;
        }
        self.sig = sig;
        self.draw(ctx);
        let (x, y) = (self.mon.rect.left, self.mon.rect.top);
        self.surf.present(self.hwnd, x, y);
    }

    fn draw(&mut self, ctx: &Ctx) {
        let pal = &ctx.pal;
        let s = &self.surf;
        let w = s.w_px as f32 / s.scale;
        s.begin();
        let mut hits = Vec::new();
        let bg = Color { a: pal.bar_bg.a.max(0.82), ..pal.bar_bg };
        s.fill_round(Rect::new(0.0, 0.0, w, H), 0.0, bg);
        s.fill_round(Rect::new(0.0, H - 1.0, w, 1.0), 0.0, pal.text.alpha(0.08));
        let text = pal.text;
        let hover = self.hover;
        let pill = |r: Rect, h: Hit| {
            if hover == Some(h) {
                s.fill_round(r, 5.0, text.alpha(0.12));
            }
        };

        // Sol: Başlat ve uygulamanın adı
        let start = Rect::new(8.0, 3.0, 30.0, H - 6.0);
        pill(start, Hit::Start);
        // Windows logosu: dört kare
        let (lx, ly, q) = (start.x + start.w / 2.0 - 6.0, start.y + start.h / 2.0 - 6.0, 5.4);
        for (i, j) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            s.fill_round(Rect::new(lx + i * (q + 1.2), ly + j * (q + 1.2), q, q), 0.8, text);
        }
        hits.push((start, Hit::Start));
        let name = self.app.1.clone();
        let nw = s.measure(&name, 13.0, 700).min(320.0) + 18.0;
        let app = Rect::new(start.x + start.w + 4.0, 3.0, nw, H - 6.0);
        pill(app, Hit::App);
        s.text(&name, Rect::new(app.x + 9.0, 0.0, nw - 14.0, H), 13.0, 700, text, Align::Left);
        hits.push((app, Hit::App));

        // Sağ: panel, saat, hızlı ayarlar, medya (sağdan sola)
        let mut x = w - 8.0;
        let panel = Rect::new(x - 30.0, 3.0, 30.0, H - 6.0);
        pill(panel, Hit::Panel);
        s.glyph('\u{E8A0}', panel, 13.0, text);
        hits.push((panel, Hit::Panel));
        x = panel.x - 4.0;

        let t = &ctx.now;
        let en = crate::i18n::en();
        let (days, months) = if en { (DAYS_EN, MONTHS_EN) } else { (DAYS_TR, MONTHS_TR) };
        let day = days[(t.dow as usize).min(6)];
        let month = months[(t.month as usize).clamp(1, 12) - 1];
        let time = if ctx.cfg.menubar.seconds { format!("{:02}:{:02}:{:02}", t.hour, t.min, t.sec) } else { format!("{:02}:{:02}", t.hour, t.min) };
        let clock = if en { format!("{day} {month} {}  {time}", t.day) } else { format!("{day} {} {month}  {time}", t.day) };
        let cw = s.measure(&clock, 13.0, 500) + 18.0;
        let cr = Rect::new(x - cw, 3.0, cw, H - 6.0);
        pill(cr, Hit::Clock);
        s.text(&clock, cr, 13.0, 500, text, Align::Center);
        hits.push((cr, Hit::Clock));
        x = cr.x - 4.0;

        // Ağ, ses ve pil tek düğme: Windows hızlı ayarlarını açar
        let bat = ctx.feeds.battery;
        let bat_txt = bat.map(|b| format!("%{}", b.percent)).unwrap_or_default();
        let qw = 26.0 * 2.0 + if bat.is_some() { 26.0 + s.measure(&bat_txt, 12.0, 600) + 4.0 } else { 0.0 } + 10.0;
        let q = Rect::new(x - qw, 3.0, qw, H - 6.0);
        pill(q, Hit::Quick);
        let mut gx = q.x + 5.0;
        for g in ['\u{E701}', '\u{E767}'] {
            s.glyph(g, Rect::new(gx, 0.0, 26.0, H), 13.0, text);
            gx += 26.0;
        }
        if let Some(b) = bat {
            let g = if b.charging { '\u{EBB5}' } else { '\u{EBA7}' };
            s.glyph(g, Rect::new(gx, 0.0, 26.0, H), 14.0, text);
            s.text(&bat_txt, Rect::new(gx + 24.0, 0.0, 60.0, H), 12.0, 600, text, Align::Left);
        }
        hits.push((q, Hit::Quick));
        x = q.x - 4.0;

        if ctx.media.active && !ctx.media.title.is_empty() {
            let label = if ctx.media.artist.is_empty() { ctx.media.title.clone() } else { format!("{} — {}", ctx.media.title, ctx.media.artist) };
            let mw = (s.measure(&label, 12.0, 500) + 40.0).min(300.0);
            let mr = Rect::new(x - mw, 3.0, mw, H - 6.0);
            pill(mr, Hit::Media);
            let g = if ctx.media.playing { '\u{E769}' } else { '\u{E768}' };
            s.glyph(g, Rect::new(mr.x + 4.0, 0.0, 22.0, H), 11.0, pal.accent);
            s.text(&label, Rect::new(mr.x + 28.0, 0.0, mw - 34.0, H), 12.0, 500, text.alpha(0.85), Align::Left);
            hits.push((mr, Hit::Media));
        }
        s.end();
        self.hits = hits;
    }

    fn hit_at(&self, lp: LPARAM) -> Option<Hit> {
        let x = (lp.0 & 0xFFFF) as i16 as f32 / self.surf.scale;
        let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / self.surf.scale;
        self.hits.iter().find(|(r, _)| r.contains(x, y)).map(|(_, h)| *h)
    }

    pub fn on_timer(&mut self, ctx: &Ctx) {
        // Tam ekran uygulama varken gizlenir (yer ayırması da kalkar)
        let full = util::fullscreen_on(self.mon.hmon, &self.mon.rect);
        if full != self.hidden {
            self.hidden = full;
            unsafe {
                let _ = ShowWindow(self.hwnd, if full { SW_HIDE } else { SW_SHOWNOACTIVATE });
            }
            if !full {
                self.paint(ctx, true);
            }
        }
        if !self.hidden {
            self.paint(ctx, false);
        }
    }

    /// Yeni pencere mesajı; Some(eylem) dönerse uygulama yapar
    pub fn handle(&mut self, msg: u32, _wp: WPARAM, lp: LPARAM, ctx: &Ctx) -> Option<Option<Action>> {
        match msg {
            WM_MOUSEMOVE => {
                if !self.tracking {
                    let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
                    unsafe {
                        let _ = TrackMouseEvent(&mut tme);
                    }
                    self.tracking = true;
                }
                let h = self.hit_at(lp);
                if h != self.hover {
                    self.hover = h;
                    self.paint(ctx, false);
                }
                Some(None)
            }
            WM_MOUSELEAVE_ => {
                self.tracking = false;
                if self.hover.take().is_some() {
                    self.paint(ctx, false);
                }
                Some(None)
            }
            WM_LBUTTONUP => {
                let act = match self.hit_at(lp) {
                    Some(Hit::Start) => Some(if ctx.cfg.bar.start_menu == "windows" {
                        util::send_win(None);
                        return Some(None);
                    } else {
                        Action::Launcher
                    }),
                    Some(Hit::App) => (self.app.0 != 0).then(|| Action::AppMenu(vec![self.app.0])),
                    Some(Hit::Media) => Some(Action::Media(MediaCmd::Toggle)),
                    Some(Hit::Quick) => {
                        util::send_win(Some(VK_A));
                        None
                    }
                    Some(Hit::Clock) => {
                        util::send_win(Some(VK_N));
                        None
                    }
                    Some(Hit::Panel) => Some(Action::Panel),
                    None => None,
                };
                Some(act)
            }
            WM_RBUTTONUP => Some(Some(Action::Menu { widget: None })),
            _ => None,
        }
    }
}

impl Drop for MenuBar {
    fn drop(&mut self) {
        let mut abd = self.abd();
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_POLL);
            SHAppBarMessage(ABM_REMOVE, &mut abd);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
