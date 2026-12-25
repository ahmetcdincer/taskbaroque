//! Çubuğun iki yanına, çubukla aynı yükseklikte konan küçük widget'lar.
//!
//! Ayarlar: `[bar] side_left` ve `side_right`; listede ilk yazılan çubuğa en yakın durur.
//! Manzara açıksa widget'ların bittiği yerden devam eder.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;

use crate::app::Ctx;
use crate::config::Config;
use crate::gfx::{Align, Color, Rect, Surface};
use crate::i18n::{self, tr};
use crate::markets::{self, Data, Item};
use crate::widgets::draw_sky;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Clock,
    Weather,
    Media,
    Sysmon,
    Markets,
    Github,
}

/// Ayar anahtarları masaüstü widget'larıyla aynıdır. Yazı yazılan ya da büyük alan isteyenler
/// (not, yapılacaklar, fotoğraf) bu yüksekliğe sığmadığı için yoktur.
pub const KINDS: [(&str, Kind); 6] = [
    ("clock", Kind::Clock),
    ("weather", Kind::Weather),
    ("media", Kind::Media),
    ("sysmon", Kind::Sysmon),
    ("markets", Kind::Markets),
    ("github", Kind::Github),
];

pub fn parse(list: &[String]) -> Vec<Kind> {
    list.iter().filter_map(|s| KINDS.iter().find(|(k, _)| k == s).map(|(_, kind)| *kind)).collect()
}

pub fn uses(cfg: &Config, key: &str) -> bool {
    cfg.bar.enabled && cfg.bar.floating() && cfg.bar.side_left.iter().chain(&cfg.bar.side_right).any(|k| k == key)
}

pub fn width(kind: Kind) -> f32 {
    match kind {
        Kind::Clock => 168.0,
        Kind::Weather => 160.0,
        Kind::Media => 260.0,
        Kind::Sysmon => 170.0,
        Kind::Markets => 170.0,
        Kind::Github => 140.0,
    }
}

/// `main` bloğunun iki yanına, [min_x, max_x] içine sığan widget'ları yerleştirir.
pub fn layout(main: Rect, left: &[Kind], right: &[Kind], gap: f32, min_x: f32, max_x: f32) -> Vec<(Rect, Kind)> {
    let mut out = Vec::new();
    let mut x = main.x;
    for &k in left {
        let w = width(k);
        if x - gap - w < min_x {
            break;
        }
        x -= gap + w;
        out.push((Rect::new(x, main.y, w, main.h), k));
    }
    let mut x = main.x + main.w;
    for &k in right {
        let w = width(k);
        if x + gap + w > max_x {
            break;
        }
        out.push((Rect::new(x + gap, main.y, w, main.h), k));
        x += gap + w;
    }
    out
}

struct Feed {
    items: Vec<Item>,
    state: Arc<Mutex<Data>>,
    stop: Arc<AtomicBool>,
}

thread_local! {
    /// Fiyatlar tek yerden çekilir; her ekrandaki çubuk aynı veriyi gösterir
    static FEED: RefCell<Option<Feed>> = const { RefCell::new(None) };
}

/// Piyasalar kullanılıyorsa fiyat güncellemesini başlatır, kullanılmıyorsa durdurur.
pub fn configure(cfg: &Config, notify: isize) {
    let want = (uses(cfg, "markets") || crate::panel::uses(cfg, "markets")).then(|| {
        let own = cfg.widgets.iter().find(|w| w.kind == "markets" && !w.items.is_empty());
        let src: Vec<String> = own.map(|w| w.items.clone()).unwrap_or_else(|| markets::DEFAULT_ITEMS.iter().map(|s| s.to_string()).collect());
        src.iter().filter_map(|s| markets::parse(s)).take(8).collect::<Vec<_>>()
    });
    FEED.with(|f| {
        let mut f = f.borrow_mut();
        if f.as_ref().map(|f| &f.items) == want.as_ref() {
            return;
        }
        if let Some(old) = f.take() {
            old.stop.store(true, Ordering::SeqCst);
        }
        *f = want.map(|items| {
            let state = Arc::new(Mutex::new(Data::default()));
            let stop = Arc::new(AtomicBool::new(false));
            markets::spawn(items.clone(), state.clone(), stop.clone(), notify);
            Feed { items, state, stop }
        });
    });
}

fn market_data() -> Data {
    FEED.with(|f| f.borrow().as_ref().map(|f| f.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone())).unwrap_or_default()
}

/// Piyasalarda birkaç saniyede bir sıradaki fiyat gösterilir
fn market_slot(ctx: &Ctx) -> usize {
    (ctx.now.min as usize * 60 + ctx.now.sec as usize) / 6
}

/// Çubuğun kendi imzasında olmayan, yeniden çizim gerektiren değerler
pub fn signature(kinds: impl Iterator<Item = Kind>, ctx: &Ctx) -> String {
    kinds
        .map(|k| match k {
            Kind::Media => format!("{}{}", ctx.media.active, ctx.media.thumb.is_some()),
            Kind::Markets => format!("{}{:?}", market_slot(ctx), market_data()),
            Kind::Github => format!("{:?}{:?}{}", ctx.feeds.data.prs, ctx.feeds.data.gh_error, ctx.feeds.data.gh_loaded),
            _ => String::new(),
        })
        .collect()
}

const UP: Color = Color::rgba(46, 204, 113, 255);
const DOWN: Color = Color::rgba(255, 107, 107, 255);

/// İçeriği çizer; medya düğmelerinin yerlerini döndürür (-1 önceki, 0 oynat/duraklat, 1 sonraki).
pub fn draw(s: &Surface, ctx: &Ctx, kind: Kind, r: Rect, hover: Option<i8>, art: Option<&ID2D1Bitmap>) -> Vec<(Rect, i8)> {
    let p = &ctx.pal;
    let pad = 14.0;
    let mid = r.y + r.h / 2.0;
    let lh = (r.h / 2.0 - 3.0).min(18.0);
    // İki satırlık yazı alanı
    let two = |x: f32, w: f32| (Rect::new(x, mid - lh, w, lh), Rect::new(x, mid, w, lh));
    let full = r.w - 2.0 * pad;
    match kind {
        Kind::Clock => {
            let t = &ctx.now;
            let time = format!("{:02}:{:02}", t.hour, t.min);
            let size = (r.h * 0.48).min(26.0);
            let tw = s.measure(&time, size, 600) + 4.0;
            s.text(&time, Rect::new(r.x + pad, r.y, tw, r.h), size, 600, p.text, Align::Left);
            let (a, b) = two(r.x + pad + tw + 8.0, full - tw - 8.0);
            s.text(i18n::day(t.dow), a, 11.5, 600, p.accent, Align::Left);
            s.text(&format!("{} {}", t.day, i18n::month(t.month)), b, 11.5, 400, p.dim, Align::Left);
        }
        Kind::Weather => {
            let Some(wt) = ctx.weather else {
                s.text(tr("Yükleniyor…"), Rect::new(r.x + pad, r.y, full, r.h), 12.0, 400, p.dim, Align::Left);
                return Vec::new();
            };
            let icon = (r.h - 12.0).min(36.0);
            draw_sky(s, wt.sky(), wt.is_day, r.x + pad + icon / 2.0, mid, icon * 1.1);
            let (a, b) = two(r.x + pad + icon + 8.0, full - icon - 8.0);
            let mut line = format!("{:.0}°", wt.temp);
            if wt.tmax.is_finite() && wt.tmin.is_finite() {
                line = format!("{line}  ↑{:.0}° ↓{:.0}°", wt.tmax, wt.tmin);
            }
            s.text(&line, a, 12.5, 600, p.text, Align::Left);
            s.text(wt.description(), b, 11.5, 400, p.dim, Align::Left);
        }
        Kind::Media => {
            let m = ctx.media;
            let side = r.h - 12.0;
            let ar = Rect::new(r.x + 8.0, r.y + 6.0, side, side);
            match art {
                Some(b) if m.active => s.image(b, ar, 6.0),
                _ => {
                    s.fill_round(ar, 6.0, p.accent.alpha(0.18));
                    s.glyph('\u{E8D6}', ar, side * 0.4, p.accent);
                }
            }
            let tx = ar.x + side + 8.0;
            if !m.active {
                s.text(tr("Çalan bir şey yok"), Rect::new(tx, r.y, r.x + r.w - tx - 8.0, r.h), 12.0, 500, p.dim, Align::Left);
                return Vec::new();
            }
            let bw = 26.0;
            let bx = r.x + r.w - 8.0 - 3.0 * bw;
            let (a, b) = two(tx, bx - tx - 6.0);
            s.text(&m.title, a, 12.5, 600, p.text, Align::Left);
            s.text(&m.artist, b, 11.5, 400, p.dim, Align::Left);
            let mut out = Vec::new();
            for (i, (cmd, g)) in [(-1i8, '\u{E892}'), (0, if m.playing { '\u{E769}' } else { '\u{E768}' }), (1, '\u{E893}')].into_iter().enumerate() {
                let br = Rect::new(bx + i as f32 * bw, mid - bw / 2.0, bw, bw);
                if hover == Some(cmd) {
                    s.fill_circle(br.x + bw / 2.0, mid, bw / 2.0, p.text.alpha(0.1));
                }
                s.glyph(g, br, 12.0, if cmd == 0 { p.accent } else { p.text });
                out.push((br, cmd));
            }
            return out;
        }
        Kind::Sysmon => {
            let (a, b) = two(r.x + pad, full);
            for (row, label, v) in [(a, "CPU", ctx.sys.cpu), (b, "RAM", ctx.sys.ram)] {
                s.text(label, Rect::new(row.x, row.y, 32.0, row.h), 11.0, 600, p.dim, Align::Left);
                s.text(&format!("{v:.0}%"), Rect::new(row.x + row.w - 36.0, row.y, 36.0, row.h), 11.0, 600, p.text, Align::Right);
                let t = Rect::new(row.x + 34.0, row.y + row.h / 2.0 - 2.5, row.w - 74.0, 5.0);
                s.fill_round(t, 2.5, p.text.alpha(0.1));
                let c = if v > 85.0 { DOWN } else { p.accent };
                s.fill_round(Rect::new(t.x, t.y, (t.w * v / 100.0).clamp(5.0, t.w), t.h), 2.5, c);
            }
        }
        Kind::Markets => {
            let d = market_data();
            if d.quotes.is_empty() {
                let msg = if d.error { tr("Bağlantı yok") } else { tr("Yükleniyor…") };
                s.text(msg, Rect::new(r.x + pad, r.y, full, r.h), 12.0, 400, p.dim, Align::Left);
                return Vec::new();
            }
            let q = &d.quotes[market_slot(ctx) % d.quotes.len()];
            let (a, b) = two(r.x + pad, full);
            s.text(&q.label, Rect::new(a.x, a.y, a.w - 64.0, a.h), 11.5, 500, p.dim, Align::Left);
            s.text(&q.price, b, 13.0, 600, p.text, Align::Left);
            if let Some(c) = q.change {
                let (col, arrow) = if c >= 0.0 { (UP, '▲') } else { (DOWN, '▼') };
                s.text(&format!("{arrow} %{}", markets::fmt_num(c.abs(), 2)), a, 11.0, 600, col, Align::Right);
            }
        }
        Kind::Github => {
            let d = &ctx.feeds.data;
            s.glyph('\u{E943}', Rect::new(r.x + pad - 2.0, r.y, 22.0, r.h), 15.0, p.accent);
            let (a, b) = two(r.x + pad + 28.0, full - 28.0);
            let n = d.prs.len();
            s.text("GitHub", a, 11.5, 600, p.dim, Align::Left);
            let state = if d.gh_error.is_some() {
                tr("Bağlantı yok").to_string()
            } else if !d.gh_loaded {
                tr("Yükleniyor…").to_string()
            } else if i18n::en() {
                format!("{n} open PR")
            } else {
                format!("{n} açık PR")
            };
            s.text(&state, b, 12.5, 600, p.text, Align::Left);
            let failed = d.prs.iter().any(|pr| matches!(pr.ci.as_str(), "FAILURE" | "ERROR"));
            if n > 0 {
                s.fill_circle(r.x + r.w - pad, a.y + a.h / 2.0, 3.5, if failed { DOWN } else { UP });
            }
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_grows_outward_and_stays_on_screen() {
        let main = Rect::new(400.0, 1.0, 600.0, 46.0);
        let v = layout(main, &[Kind::Clock, Kind::Media], &[Kind::Sysmon, Kind::Media], 6.0, 8.0, 1200.0);
        // Solda saat sığar, medya sığmaz; sağda yalnızca sistem sığar
        assert_eq!(v.iter().map(|x| x.1).collect::<Vec<_>>(), [Kind::Clock, Kind::Sysmon]);
        assert_eq!(v[0].0.x + v[0].0.w, main.x - 6.0);
        assert_eq!(v[1].0.x, main.x + main.w + 6.0);
    }

    #[test]
    fn keys_match_desktop_widgets() {
        for (k, _) in KINDS {
            assert!(crate::config::WIDGET_KINDS.iter().any(|(w, _)| *w == k), "{k}");
        }
        assert_eq!(parse(&["clock".into(), "yok".into()]), [Kind::Clock]);
    }
}
