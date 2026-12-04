//! Ekranın sağ kenarından açılan panel: saat ve hava, medya, favoriler ve gruplar, sistem,
//! piyasalar, GitHub ve hızlı not.
//!
//! Fare sağ kenarın ortasında kısa bir süre bekleyince ya da Win+Alt+Sağ ile açılır, fare panelden
//! çıkınca kapanır. Kenarın yalnızca ortası tetikler ve beklemek gerekir: kaydırma çubuklarını
//! kullanırken kendiliğinden açılmasın. Bölümler `[panel] sections` sırasıyla dizilir, sığmayanlar
//! gösterilmez. Favoriler `panel.json`'da, not `panel-note.txt`'de tutulur.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use windows::core::{Result, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Gdi::{DeleteObject, ScreenToClient};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DragAcceptFiles, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::app::{create_layered, Action, Ctx};
use crate::config::Config;
use crate::gfx::{Align, Color, Rect, Surface};
use crate::i18n::{self, tr};
use crate::media::MediaCmd;
use crate::menu::{self, Entry};
use crate::monitors::Monitor;
use crate::side;
use crate::widgets::{draw_sky, save_file, take_focus};

pub const PANEL_WND: isize = 4;
const W: f32 = 360.0;
const MARGIN: f32 = 8.0;
const PAD: f32 = 16.0;
const GAP: f32 = 12.0;
const RADIUS: f32 = 14.0;
const COLS: usize = 5;
const TILE_H: f32 = 76.0;
const MAX_ROWS: usize = 4;
const HEAD_H: f32 = 28.0;
const PR_ROW: f32 = 34.0;
const NOTE_SIZE: f32 = 13.5;
const NOTE_MIN: f32 = 120.0;
const TIMER_POLL: usize = 21;
const TIMER_ANIM: usize = 22;
const ANIM_MS: f32 = 170.0;
const SLIDE: f32 = 20.0;

/// Ayar anahtarı ve adı, varsayılan sırayla
pub const SECTIONS: [(&str, &str); 9] = [
    ("clock", "Saat ve hava durumu"),
    ("actions", "Hızlı işlemler"),
    ("media", "Medya"),
    ("favorites", "Favoriler"),
    ("sysmon", "Sistem"),
    ("markets", "Piyasalar"),
    ("github", "GitHub"),
    ("vscode", "VS Code projeleri"),
    ("notes", "Not"),
];

pub fn uses(cfg: &Config, key: &str) -> bool {
    cfg.panel.enabled && cfg.panel.sections.iter().any(|s| s == key)
}

// ---------------------------------------------------------------- favoriler

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Fav {
    pub name: String,
    /// Dosya, klasör, program yolu ya da `shell:AppsFolder\…`
    pub target: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Tile {
    Item(Fav),
    Group { name: String, items: Vec<Fav> },
}

impl Tile {
    fn name(&self) -> &str {
        match self {
            Tile::Item(f) => &f.name,
            Tile::Group { name, .. } => name,
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Store {
    tiles: Vec<Tile>,
}

fn store_path() -> PathBuf {
    crate::config::dir().join("panel.json")
}

/// Küçültülmüş bölümler (ör. "github", "vscode")
fn folded_path() -> PathBuf {
    crate::config::dir().join("panel-folded.json")
}

fn load_folded() -> Vec<String> {
    std::fs::read_to_string(folded_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Küçültülüp büyütülebilen bölümler
const FOLDABLE: [&str; 2] = ["github", "vscode"];

fn note_path() -> PathBuf {
    crate::config::dir().join("panel-note.txt")
}

fn load_tiles() -> Vec<Tile> {
    std::fs::read_to_string(store_path()).ok().and_then(|t| serde_json::from_str::<Store>(&t).ok()).unwrap_or_default().tiles
}

fn save_tiles(tiles: &[Tile]) {
    if let Ok(t) = serde_json::to_string_pretty(&Store { tiles: tiles.to_vec() }) {
        save_file(&store_path(), &t);
    }
}

fn same_target(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || crate::bar::app_key(a) == crate::bar::app_key(b)
}

fn contains(tiles: &[Tile], target: &str) -> bool {
    tiles.iter().any(|t| match t {
        Tile::Item(f) => same_target(&f.target, target),
        Tile::Group { items, .. } => items.iter().any(|f| same_target(&f.target, target)),
    })
}

/// Hedef için gösterilecek ad: programın açıklaması, kısayolun ya da dosyanın adı.
pub fn display_name(target: &str) -> String {
    let p = Path::new(target);
    if target.to_lowercase().ends_with(".exe") {
        if let Some(d) = crate::util::file_description(&crate::bar::resolve_app(target)) {
            return d;
        }
    }
    let name = if p.is_dir() { p.file_name() } else { p.file_stem() };
    name.map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| target.to_string())
}

/// Favorilere ekler (çubuk ve başlatıcı menülerinden). Zaten varsa false döner.
pub fn add_favorite(target: &str, name: Option<&str>) -> bool {
    let mut tiles = load_tiles();
    if contains(&tiles, target) {
        return false;
    }
    let name = name.map(str::to_string).unwrap_or_else(|| display_name(target));
    tiles.push(Tile::Item(Fav { name, target: target.to_string() }));
    save_tiles(&tiles);
    true
}

pub fn is_favorite(target: &str) -> bool {
    contains(&load_tiles(), target)
}

fn open_target(t: &str) {
    let t = if t.to_lowercase().ends_with(".exe") { crate::bar::resolve_app(t) } else { t.to_string() };
    unsafe {
        ShellExecuteW(None, windows::core::w!("open"), &HSTRING::from(t), None, None, SW_SHOWNORMAL);
    }
}

fn unique_group_name(tiles: &[Tile]) -> String {
    let base = tr("Grup");
    (1..).map(|i| format!("{base} {i}")).find(|n| !tiles.iter().any(|t| t.name() == n)).unwrap()
}

// ---------------------------------------------------------------- yazı alanı

#[derive(Clone, Copy, PartialEq, Debug)]
enum EditTarget {
    Note,
    /// Grup adı (kök listedeki sırası)
    Group(usize),
}

struct Field {
    target: EditTarget,
    text: String,
    caret: usize,
}

impl Field {
    fn byte(&self, c: usize) -> usize {
        self.text.char_indices().nth(c).map_or(self.text.len(), |(b, _)| b)
    }
    fn len(&self) -> usize {
        self.text.chars().count()
    }
    fn utf16(&self) -> u32 {
        self.text.chars().take(self.caret).map(|c| c.len_utf16() as u32).sum()
    }
    fn from_utf16(&self, u: u32) -> usize {
        let mut acc = 0u32;
        for (i, c) in self.text.chars().enumerate() {
            if acc >= u {
                return i;
            }
            acc += c.len_utf16() as u32;
        }
        self.len()
    }
    fn insert(&mut self, s: &str) {
        let b = self.byte(self.caret);
        self.text.insert_str(b, s);
        self.caret += s.chars().count();
    }
    fn backspace(&mut self) {
        if self.caret > 0 {
            let (a, b) = (self.byte(self.caret - 1), self.byte(self.caret));
            self.text.replace_range(a..b, "");
            self.caret -= 1;
        }
    }
    fn delete(&mut self) {
        if self.caret < self.len() {
            let (a, b) = (self.byte(self.caret), self.byte(self.caret + 1));
            self.text.replace_range(a..b, "");
        }
    }
}

// ---------------------------------------------------------------- panel

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Clock,
    Weather,
    Media(i8),
    /// Hızlı işlem: 0 ekran alıntısı, 1 renk seç, 2 kilitle, 3 ayarlar
    Quick(u8),
    Add,
    Back,
    GroupTitle,
    Tile(usize),
    /// Favoriler bölümünün boş yeri
    Favs,
    Sys,
    Markets,
    GhAll,
    Pr(usize),
    Code(usize),
    /// Bölüm başlığı: küçült / büyüt (FOLDABLE sırası)
    Fold(usize),
    Note,
}

pub struct Panel {
    pub hwnd: HWND,
    mon: Monitor,
    surf: Surface,
    /// Çizimin kullanabileceği en büyük yükseklik ve içeriğin gerçek yüksekliği
    max_h: f32,
    content_h: f32,
    x0: i32,
    y0: i32,
    shown: bool,
    /// 0: kapalı, 1: tam açık
    level: f32,
    last_step: Instant,
    edge_since: Option<Instant>,
    away_since: Option<Instant>,
    hover: Option<Hit>,
    hits: Vec<(Rect, Hit)>,
    tiles: Vec<Tile>,
    /// Açık grup (kök listedeki sırası)
    group: Option<usize>,
    icons: HashMap<String, Option<ID2D1Bitmap>>,
    art: Option<(String, Option<ID2D1Bitmap>)>,
    note: String,
    edit: Option<Field>,
    scroll: f32,
    note_area: Rect,
    /// Küçültülmüş bölümler
    folded: Vec<String>,
}

fn ease(k: f32) -> f32 {
    1.0 - (1.0 - k.clamp(0.0, 1.0)).powi(3)
}

fn cursor() -> POINT {
    let mut c = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut c);
    }
    c
}

fn buttons_down() -> bool {
    let down = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0 as i32) as u16 & 0x8000 != 0 };
    down(VK_LBUTTON) || down(VK_RBUTTON) || down(VK_MBUTTON)
}

fn lp_xy(lp: LPARAM, scale: f32) -> (f32, f32) {
    ((lp.0 & 0xFFFF) as i16 as f32 / scale, ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / scale)
}

impl Panel {
    pub fn new(ctx: &Ctx, mon: Monitor) -> Result<Panel> {
        let sc = mon.scale;
        let max_h = ((mon.work.bottom - mon.work.top) as f32 / sc - 2.0 * MARGIN).max(200.0);
        // Not yazarken klavye odağı alabilmeli; tıklamalar yine de etkinleştirmez (WM_MOUSEACTIVATE)
        let hwnd = create_layered(WS_EX_TOOLWINDOW | WS_EX_TOPMOST)?;
        let surf = Surface::new(W, max_h, sc, &ctx.pal.font)?;
        let x0 = mon.work.right - (MARGIN * sc) as i32 - surf.w_px;
        let y0 = mon.work.top + (MARGIN * sc) as i32;
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, PANEL_WND);
            DragAcceptFiles(hwnd, true);
            SetTimer(hwnd, TIMER_POLL, 50, None);
        }
        Ok(Panel {
            hwnd,
            mon,
            surf,
            max_h,
            content_h: max_h,
            x0,
            y0,
            shown: false,
            level: 0.0,
            last_step: Instant::now(),
            edge_since: None,
            away_since: None,
            hover: None,
            hits: Vec::new(),
            tiles: Vec::new(),
            group: None,
            icons: HashMap::new(),
            art: None,
            note: String::new(),
            edit: None,
            scroll: 0.0,
            note_area: Rect::new(0.0, 0.0, 0.0, 0.0),
            folded: load_folded(),
        })
    }

    pub fn visible(&self) -> bool {
        self.shown || self.level > 0.0
    }

    pub fn toggle(&mut self, ctx: &Ctx) {
        if self.shown {
            self.close();
        } else {
            self.open(ctx);
        }
    }

    fn open(&mut self, ctx: &Ctx) {
        if self.shown {
            return;
        }
        if self.level <= 0.0 {
            self.tiles = load_tiles();
            self.group = None;
            self.note = std::fs::read_to_string(note_path()).unwrap_or_default();
            self.scroll = 0.0;
        }
        self.shown = true;
        self.away_since = None;
        self.paint(ctx);
        unsafe {
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        self.start_anim();
    }

    fn close(&mut self) {
        if !self.shown {
            return;
        }
        self.commit();
        self.shown = false;
        self.hover = None;
        self.start_anim();
    }

    fn start_anim(&mut self) {
        self.last_step = Instant::now();
        unsafe {
            SetTimer(self.hwnd, TIMER_ANIM, 15, None);
        }
    }

    fn step_anim(&mut self) {
        let dt = self.last_step.elapsed().as_secs_f32() * 1000.0 / ANIM_MS;
        self.last_step = Instant::now();
        let target = if self.shown { 1.0 } else { 0.0 };
        self.level = if self.shown { (self.level + dt).min(1.0) } else { (self.level - dt).max(0.0) };
        self.place();
        if self.level == target {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_ANIM);
                if !self.shown {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            }
        }
    }

    fn place(&self) {
        let e = ease(self.level);
        let x = self.x0 + (SLIDE * self.surf.scale * (1.0 - e)) as i32;
        self.surf.present_alpha(self.hwnd, x, self.y0, (e * 255.0).round() as u8);
    }

    /// Fare kenara gelince açar, panelden çıkınca kapatır.
    fn poll(&mut self, ctx: &Ctx) {
        let c = cursor();
        let down = buttons_down();
        let m = self.mon.rect;
        if !self.shown {
            let h = (m.bottom - m.top) as f32;
            let y = c.y as f32;
            let at_edge = c.x >= m.right - 2 && c.x < m.right && y > m.top as f32 + h * 0.2 && y < m.bottom as f32 - h * 0.2;
            if at_edge && !ctx.feeds.quiet {
                let since = *self.edge_since.get_or_insert_with(Instant::now);
                // Basılı tuşla (sürüklerken) daha uzun beklenir
                let need = if down { 600 } else { 250 };
                if since.elapsed().as_millis() >= need {
                    self.edge_since = None;
                    self.open(ctx);
                }
            } else {
                self.edge_since = None;
            }
            return;
        }
        let sc = self.surf.scale;
        let bottom = self.y0 + (self.content_h * sc) as i32;
        let inside = c.x >= self.x0 - (6.0 * sc) as i32 && c.x <= m.right && c.y >= self.y0 - (8.0 * sc) as i32 && c.y <= bottom + (8.0 * sc) as i32;
        if inside {
            self.away_since = None;
            return;
        }
        if self.hover.take().is_some() {
            self.paint(ctx);
        }
        if self.edit.is_some() {
            // Yazarken fare uzaklaşınca kapanmaz; dışarı tıklayınca kapanır
            if down {
                self.close();
            }
            return;
        }
        if down {
            self.close();
            return;
        }
        let since = *self.away_since.get_or_insert_with(Instant::now);
        if since.elapsed().as_millis() >= 450 {
            self.close();
        }
    }

    pub fn on_timer(&mut self, id: usize, ctx: &Ctx) {
        match id {
            TIMER_ANIM => self.step_anim(),
            TIMER_POLL => self.poll(ctx),
            _ => {}
        }
    }

    // ------------------------------------------------------------ yerleşim

    fn view_len(&self) -> usize {
        match self.group.and_then(|g| self.tiles.get(g)) {
            Some(Tile::Group { items, .. }) => items.len(),
            _ => self.tiles.len(),
        }
    }

    fn fav_rows(&self) -> usize {
        self.view_len().div_ceil(COLS).clamp(1, MAX_ROWS)
    }

    fn section_h(&self, key: &str, ctx: &Ctx) -> Option<f32> {
        Some(match key {
            "clock" => 74.0,
            "actions" => 56.0,
            "media" => 96.0,
            "favorites" => HEAD_H + self.fav_rows() as f32 * TILE_H,
            "sysmon" | "markets" => 56.0,
            k if self.is_folded(k) => HEAD_H - 4.0,
            "github" => HEAD_H + ctx.feeds.data.prs.len().clamp(1, 4) as f32 * PR_ROW,
            "vscode" => HEAD_H + crate::vscode::recent(5).len().clamp(1, 5) as f32 * PR_ROW,
            _ => return None,
        })
    }

    /// Bölümler ve yükseklikleri. Not kalan yeri doldurur; sığmayan bölüm gösterilmez.
    fn plan(&self, ctx: &Ctx) -> Vec<(String, f32)> {
        let keys: Vec<&String> = ctx.cfg.panel.sections.iter().filter(|k| SECTIONS.iter().any(|(s, _)| s == k)).collect();
        let want_note = keys.iter().any(|k| *k == "notes");
        let avail = self.max_h - 2.0 * PAD;
        let reserve = if want_note { NOTE_MIN + GAP } else { 0.0 };
        let mut used = 0.0;
        let mut fit = Vec::new();
        for k in &keys {
            let Some(h) = self.section_h(k, ctx) else { continue };
            let need = h + if fit.is_empty() { 0.0 } else { GAP };
            if used + need + reserve <= avail {
                used += need;
                fit.push(k.as_str());
            }
        }
        let note_h = (avail - used - if fit.is_empty() { 0.0 } else { GAP }).min(320.0);
        keys.iter()
            .filter_map(|k| match k.as_str() {
                "notes" => (note_h >= NOTE_MIN).then(|| (k.to_string(), note_h)),
                _ if fit.contains(&k.as_str()) => Some((k.to_string(), self.section_h(k, ctx)?)),
                _ => None,
            })
            .collect()
    }

    fn view_targets(&self) -> Vec<String> {
        let mut out = Vec::new();
        let fav = |f: &Fav, out: &mut Vec<String>| out.push(f.target.clone());
        match self.group.and_then(|g| self.tiles.get(g)) {
            Some(Tile::Group { items, .. }) => items.iter().for_each(|f| fav(f, &mut out)),
            _ => {
                for t in &self.tiles {
                    match t {
                        Tile::Item(f) => fav(f, &mut out),
                        Tile::Group { items, .. } => items.iter().take(4).for_each(|f| fav(f, &mut out)),
                    }
                }
            }
        }
        out
    }

    fn icon(&mut self, target: &str) -> Option<ID2D1Bitmap> {
        if let Some(b) = self.icons.get(target) {
            return b.clone();
        }
        let px = (36.0 * self.surf.scale).round() as i32;
        let path = if target.to_lowercase().ends_with(".exe") { crate::bar::resolve_app(target) } else { target.to_string() };
        let std_px = [32, 40, 48, 64, 96, 128, 256].into_iter().find(|s| *s >= px).unwrap_or(256);
        let bmp = crate::system::shell_image(&path, std_px)
            .and_then(|h| {
                let b = self.surf.bitmap_from_shell_image(h, px as u32);
                unsafe {
                    let _ = DeleteObject(h);
                }
                b
            })
            .or_else(|| {
                let h = crate::system::file_icon(&path)?;
                let b = self.surf.bitmap_from_icon_px(h, px as u32);
                unsafe {
                    let _ = DestroyIcon(h);
                }
                b
            });
        self.icons.insert(target.to_string(), bmp.clone());
        bmp
    }

    // ------------------------------------------------------------ çizim

    pub fn paint(&mut self, ctx: &Ctx) {
        if !self.visible() {
            return;
        }
        for t in self.view_targets() {
            self.icon(&t);
        }
        if uses(ctx.cfg, "media") {
            let key = ctx.media.track_key();
            if self.art.as_ref().map(|a| &a.0) != Some(&key) || (ctx.media.thumb.is_some() && self.art.as_ref().is_some_and(|a| a.1.is_none())) {
                let bmp = ctx.media.thumb.as_ref().and_then(|b| self.surf.bitmap_from_bytes(b, 160));
                self.art = Some((key, bmp));
            }
        }
        let plan = self.plan(ctx);
        let p = &ctx.pal;
        let mut hits = Vec::new();
        let total: f32 = plan.iter().map(|(_, h)| h).sum::<f32>() + GAP * plan.len().saturating_sub(1) as f32;
        let content_h = (total + 2.0 * PAD).max(120.0).min(self.max_h);
        let s = &self.surf;
        s.begin();
        let full = Rect::new(0.0, 0.0, W, content_h);
        // Arkadaki pencereler okunmayı bozmasın diye tema renkleri neredeyse opak kullanılır
        let base = crate::settings::base_color(p);
        if p.bar_gradient.len() >= 2 {
            let cols: Vec<Color> = p.bar_gradient.iter().map(|c| c.alpha(c.a.max(0.96))).collect();
            s.fill_round(full, RADIUS, base);
            s.fill_round_grad(full, RADIUS, &cols, p.gradient_vertical);
        } else {
            s.fill_round(full, RADIUS, base);
        }
        s.stroke_round(full.inset(0.5), RADIUS, 1.0, p.text.alpha(0.10));

        let mut y = PAD;
        let mut note_area = self.note_area;
        for (key, h) in &plan {
            let r = Rect::new(PAD, y, W - 2.0 * PAD, *h);
            match key.as_str() {
                "clock" => self.draw_clock(ctx, r, &mut hits),
                "actions" => self.draw_actions(ctx, r, &mut hits),
                "media" => self.draw_media(ctx, r, &mut hits),
                "favorites" => self.draw_favs(ctx, r, &mut hits),
                "sysmon" => self.draw_card(ctx, r, side::Kind::Sysmon, Hit::Sys, &mut hits),
                "markets" => self.draw_card(ctx, r, side::Kind::Markets, Hit::Markets, &mut hits),
                "github" => self.draw_github(ctx, r, &mut hits),
                "vscode" => self.draw_vscode(ctx, r, &mut hits),
                "notes" => note_area = self.draw_note(ctx, r, &mut hits),
                _ => {}
            }
            y += h + GAP;
        }
        s.end();
        self.note_area = note_area;
        self.content_h = content_h;
        self.hits = hits;
        self.place();
    }

    fn hover_bg(&self, ctx: &Ctx, r: Rect, h: Hit, radius: f32) {
        if self.hover == Some(h) {
            self.surf.fill_round(r, radius, ctx.pal.text.alpha(0.07));
        }
    }

    fn card(&self, ctx: &Ctx, r: Rect) {
        self.surf.fill_round(r, 12.0, ctx.pal.text.alpha(0.05));
    }

    fn is_folded(&self, key: &str) -> bool {
        self.folded.iter().any(|k| k == key)
    }

    /// Küçültülebilen bölümün başlığı: tıklanınca bölüm kapanır / açılır. `right`: sağda
    /// başka düğmeye ayrılan genişlik. Bölüm kapalıysa true döner.
    fn fold_header(&self, ctx: &Ctx, r: Rect, glyph: char, title: &str, key: &str, right: f32, hits: &mut Vec<(Rect, Hit)>) -> bool {
        let i = FOLDABLE.iter().position(|k| *k == key).unwrap_or(0);
        let folded = self.is_folded(key);
        let hr = Rect::new(r.x - 4.0, r.y - 2.0, r.w + 4.0 - right, HEAD_H - 2.0);
        self.hover_bg(ctx, hr, Hit::Fold(i), 8.0);
        self.header(ctx, r, glyph, title);
        let tw = self.surf.measure(title, 12.5, 600);
        let chev = if folded { '\u{E76C}' } else { '\u{E70D}' };
        self.surf.glyph(chev, Rect::new(r.x + 28.0 + tw, r.y, 16.0, HEAD_H - 6.0), 9.0, ctx.pal.dim);
        hits.push((hr, Hit::Fold(i)));
        folded
    }

    fn header(&self, ctx: &Ctx, r: Rect, glyph: char, title: &str) {
        let p = &ctx.pal;
        self.surf.glyph(glyph, Rect::new(r.x, r.y, 20.0, HEAD_H - 6.0), 12.0, p.dim);
        self.surf.text(title, Rect::new(r.x + 24.0, r.y, r.w - 80.0, HEAD_H - 6.0), 12.5, 600, p.dim, Align::Left);
    }

    fn draw_clock(&self, ctx: &Ctx, r: Rect, hits: &mut Vec<(Rect, Hit)>) {
        let (s, p, t) = (&self.surf, &ctx.pal, &ctx.now);
        let left = Rect::new(r.x, r.y, r.w * 0.56, r.h);
        let right = Rect::new(r.x + r.w * 0.56, r.y, r.w * 0.44, r.h);
        self.hover_bg(ctx, left, Hit::Clock, 12.0);
        self.hover_bg(ctx, right, Hit::Weather, 12.0);
        let time = format!("{:02}:{:02}", t.hour, t.min);
        s.text(&time, Rect::new(left.x + 10.0, r.y + 4.0, left.w - 10.0, 42.0), 34.0, 600, p.text, Align::Left);
        let date = if i18n::en() { format!("{}, {} {}", i18n::day(t.dow), i18n::month(t.month), t.day) } else { format!("{}, {} {}", i18n::day(t.dow), t.day, i18n::month(t.month)) };
        s.text(&date, Rect::new(left.x + 12.0, r.y + 48.0, left.w - 12.0, 18.0), 12.0, 600, p.accent, Align::Left);
        hits.push((left, Hit::Clock));
        match ctx.weather {
            Some(wt) => {
                draw_sky(s, wt.sky(), wt.is_day, right.x + 28.0, r.y + 30.0, 40.0);
                s.text(&format!("{:.0}°", wt.temp), Rect::new(right.x + 50.0, r.y + 8.0, right.w - 60.0, 32.0), 24.0, 600, p.text, Align::Right);
                s.text(wt.description(), Rect::new(right.x + 6.0, r.y + 48.0, right.w - 16.0, 18.0), 11.5, 400, p.dim, Align::Right);
            }
            None => s.text(tr("Yükleniyor…"), Rect::new(right.x, r.y, right.w - 10.0, r.h), 12.0, 400, p.dim, Align::Right),
        }
        hits.push((right, Hit::Weather));
    }

    fn draw_actions(&self, ctx: &Ctx, r: Rect, hits: &mut Vec<(Rect, Hit)>) {
        let (s, p) = (&self.surf, &ctx.pal);
        let items = [('\u{E722}', tr("Ekran alıntısı")), ('\u{E790}', tr("Renk seç")), ('\u{E72E}', tr("Kilitle")), ('\u{E713}', tr("Ayarlar"))];
        let gap = 8.0;
        let bw = (r.w - gap * (items.len() as f32 - 1.0)) / items.len() as f32;
        for (i, (g, label)) in items.iter().enumerate() {
            let br = Rect::new(r.x + i as f32 * (bw + gap), r.y, bw, r.h);
            let hov = self.hover == Some(Hit::Quick(i as u8));
            s.fill_round(br, 12.0, p.text.alpha(if hov { 0.11 } else { 0.05 }));
            s.glyph(*g, Rect::new(br.x, br.y + 7.0, br.w, 22.0), 14.0, if i == 0 { p.accent } else { p.text });
            s.text(label, Rect::new(br.x + 3.0, br.y + 31.0, br.w - 6.0, 18.0), 10.5, 500, p.dim, Align::Center);
            hits.push((br, Hit::Quick(i as u8)));
        }
    }

    fn draw_media(&self, ctx: &Ctx, r: Rect, hits: &mut Vec<(Rect, Hit)>) {
        let (s, p, m) = (&self.surf, &ctx.pal, ctx.media);
        self.card(ctx, r);
        let side = r.h - 24.0;
        let ar = Rect::new(r.x + 12.0, r.y + 12.0, side, side);
        match self.art.as_ref().and_then(|a| a.1.as_ref()) {
            Some(b) if m.active => s.image(b, ar, 8.0),
            _ => {
                s.fill_round(ar, 8.0, p.accent.alpha(0.18));
                s.glyph('\u{E8D6}', ar, side * 0.36, p.accent);
            }
        }
        let tx = ar.x + side + 14.0;
        let tw = r.x + r.w - 12.0 - tx;
        if !m.active {
            s.text(tr("Çalan bir şey yok"), Rect::new(tx, r.y, tw, r.h), 12.5, 500, p.dim, Align::Left);
            return;
        }
        s.text(&m.title, Rect::new(tx, r.y + 12.0, tw, 20.0), 13.5, 600, p.text, Align::Left);
        s.text(&m.artist, Rect::new(tx, r.y + 32.0, tw, 18.0), 12.0, 400, p.dim, Align::Left);
        let by = r.y + r.h - 12.0 - 30.0;
        for (i, (cmd, g)) in [(-1i8, '\u{E892}'), (0, if m.playing { '\u{E769}' } else { '\u{E768}' }), (1, '\u{E893}')].into_iter().enumerate() {
            let br = Rect::new(tx - 4.0 + i as f32 * 38.0, by, 30.0, 30.0);
            let (cx, cy) = (br.x + 15.0, br.y + 15.0);
            if cmd == 0 {
                s.fill_circle(cx, cy, 15.0, if self.hover == Some(Hit::Media(0)) { p.accent } else { p.accent.alpha(0.85) });
                s.glyph(g, br, 12.0, p.on_accent);
            } else {
                if self.hover == Some(Hit::Media(cmd)) {
                    s.fill_circle(cx, cy, 15.0, p.text.alpha(0.1));
                }
                s.glyph(g, br, 12.0, p.text);
            }
            hits.push((br, Hit::Media(cmd)));
        }
    }

    fn draw_favs(&self, ctx: &Ctx, r: Rect, hits: &mut Vec<(Rect, Hit)>) {
        let (s, p) = (&self.surf, &ctx.pal);
        let group = self.group.and_then(|g| match self.tiles.get(g) {
            Some(Tile::Group { name, items }) => Some((g, name, items)),
            _ => None,
        });
        // Başlık: kökte "Favoriler", grupta geri düğmesi ve grup adı
        match group {
            Some((g, name, _)) => {
                let back = Rect::new(r.x - 4.0, r.y - 2.0, 26.0, HEAD_H - 2.0);
                self.hover_bg(ctx, back, Hit::Back, 8.0);
                s.glyph('\u{E72B}', back, 11.0, p.text);
                hits.push((back, Hit::Back));
                let tr_ = Rect::new(r.x + 26.0, r.y, r.w - 64.0, HEAD_H - 6.0);
                match self.edit.as_ref().filter(|e| e.target == EditTarget::Group(g)) {
                    Some(e) => {
                        s.fill_round(Rect::new(tr_.x - 4.0, tr_.y - 1.0, tr_.w, tr_.h + 2.0), 6.0, p.text.alpha(0.08));
                        self.draw_line_edit(ctx, e, tr_);
                    }
                    None => s.text(name, tr_, 12.5, 600, p.text, Align::Left),
                }
                hits.push((tr_, Hit::GroupTitle));
            }
            None => self.header(ctx, r, '\u{E728}', tr("Favoriler")),
        }
        let add = Rect::new(r.x + r.w - 26.0, r.y - 2.0, 26.0, HEAD_H - 2.0);
        self.hover_bg(ctx, add, Hit::Add, 8.0);
        s.glyph('\u{E710}', add, 11.0, p.accent);
        hits.push((add, Hit::Add));

        let grid = Rect::new(r.x, r.y + HEAD_H, r.w, r.h - HEAD_H);
        let tw = r.w / COLS as f32;
        let n = self.view_len().min(COLS * MAX_ROWS);
        if n == 0 {
            let e = Rect::new(grid.x, grid.y, grid.w, TILE_H - 6.0);
            s.stroke_round(e.inset(0.5), 12.0, 1.0, p.text.alpha(if self.hover == Some(Hit::Favs) { 0.3 } else { 0.15 }));
            let msg = if group.is_some() { tr("Boş grup: sağ tık › Gruba taşı") } else { tr("Dosya ya da klasör sürükle, + ile ekle") };
            s.text(msg, e.inset(10.0), 11.5, 400, p.dim, Align::Center);
        }
        for i in 0..n {
            let tr_ = Rect::new(grid.x + (i % COLS) as f32 * tw, grid.y + (i / COLS) as f32 * TILE_H, tw, TILE_H - 4.0);
            self.hover_bg(ctx, tr_.inset(2.0), Hit::Tile(i), 10.0);
            let ir = Rect::new(tr_.x + (tw - 36.0) / 2.0, tr_.y + 8.0, 36.0, 36.0);
            let (name, icon_of): (&str, Vec<&str>) = match (group, self.tiles.get(i)) {
                (Some((_, _, items)), _) => (items[i].name.as_str(), vec![items[i].target.as_str()]),
                (None, Some(Tile::Item(f))) => (f.name.as_str(), vec![f.target.as_str()]),
                (None, Some(Tile::Group { name, items })) => {
                    s.fill_round(ir, 10.0, p.text.alpha(0.10));
                    (name.as_str(), items.iter().take(4).map(|f| f.target.as_str()).collect())
                }
                _ => continue,
            };
            let is_group = group.is_none() && matches!(self.tiles.get(i), Some(Tile::Group { .. }));
            if is_group {
                // 2x2 küçük simge
                for (j, t) in icon_of.iter().enumerate() {
                    let mr = Rect::new(ir.x + 3.0 + (j % 2) as f32 * 16.0, ir.y + 3.0 + (j / 2) as f32 * 16.0, 14.0, 14.0);
                    if let Some(Some(b)) = self.icons.get(*t) {
                        s.image(b, mr, 0.0);
                    }
                }
                if icon_of.is_empty() {
                    s.glyph('\u{E8B7}', ir, 15.0, p.dim);
                }
            } else {
                match icon_of.first().and_then(|t| self.icons.get(*t)) {
                    Some(Some(b)) => s.image(b, ir, 0.0),
                    _ => {
                        s.fill_round(ir, 9.0, p.accent.alpha(0.3));
                        let letter: String = name.chars().next().unwrap_or('?').to_uppercase().collect();
                        s.text(&letter, ir, 15.0, 700, p.text, Align::Center);
                    }
                }
            }
            s.text(name, Rect::new(tr_.x + 3.0, tr_.y + 50.0, tr_.w - 6.0, 18.0), 11.0, 500, p.text, Align::Center);
            hits.push((tr_, Hit::Tile(i)));
        }
        hits.push((grid, Hit::Favs));
    }

    fn draw_card(&self, ctx: &Ctx, r: Rect, kind: side::Kind, hit: Hit, hits: &mut Vec<(Rect, Hit)>) {
        self.card(ctx, r);
        if hit != Hit::Markets {
            self.hover_bg(ctx, r, hit, 12.0);
        }
        side::draw(&self.surf, ctx, kind, r, None, None);
        hits.push((r, hit));
    }

    /// Son VS Code projeleri: açık olanlarda yeşil nokta; tıklayınca VS Code'da açılır
    fn draw_vscode(&self, ctx: &Ctx, r: Rect, hits: &mut Vec<(Rect, Hit)>) {
        let (s, p) = (&self.surf, &ctx.pal);
        if self.fold_header(ctx, r, '\u{E943}', tr("VS Code projeleri"), "vscode", 0.0, hits) {
            return;
        }
        let list = crate::vscode::recent(5);
        if list.is_empty() {
            let m = if crate::vscode::installed() { tr("Henüz proje yok") } else { tr("VS Code bulunamadı") };
            s.text(m, Rect::new(r.x + 4.0, r.y + HEAD_H, r.w - 8.0, PR_ROW), 12.0, 400, p.dim, Align::Left);
            return;
        }
        for (i, pr) in list.iter().enumerate() {
            let rr = Rect::new(r.x, r.y + HEAD_H + i as f32 * PR_ROW, r.w, PR_ROW - 2.0);
            self.hover_bg(ctx, rr, Hit::Code(i), 8.0);
            let c = if pr.open { Color::rgba(46, 204, 113, 255) } else { p.dim.alpha(0.35) };
            s.fill_circle(rr.x + 10.0, rr.y + rr.h / 2.0, 4.0, c);
            let nw = s.measure(&pr.name, 12.5, 600).min(rr.w * 0.5);
            s.text(&pr.name, Rect::new(rr.x + 22.0, rr.y, nw + 4.0, rr.h), 12.5, 600, p.text, Align::Left);
            let parent = std::path::Path::new(&pr.path).parent().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
            s.text(&parent, Rect::new(rr.x + 32.0 + nw, rr.y, rr.w - nw - 40.0, rr.h), 11.0, 400, p.dim, Align::Right);
            hits.push((rr, Hit::Code(i)));
        }
    }

    fn draw_github(&self, ctx: &Ctx, r: Rect, hits: &mut Vec<(Rect, Hit)>) {
        let (s, p, d) = (&self.surf, &ctx.pal, &ctx.feeds.data);
        let right = if d.prs.is_empty() { 0.0 } else { 114.0 };
        let folded = self.fold_header(ctx, r, '\u{E943}', "GitHub", "github", right, hits);
        let all = Rect::new(r.x + r.w - 110.0, r.y - 2.0, 110.0, HEAD_H - 2.0);
        if !d.prs.is_empty() {
            self.hover_bg(ctx, all, Hit::GhAll, 8.0);
            let n = d.prs.len();
            let label = if i18n::en() { format!("{n} open PR") } else { format!("{n} açık PR") };
            s.text(&label, Rect::new(all.x, all.y, all.w - 8.0, all.h), 12.0, 600, p.accent, Align::Right);
            hits.push((all, Hit::GhAll));
        }
        if folded {
            return;
        }
        let msg = match d.gh_error.as_deref() {
            Some("gh") => Some(tr("GitHub CLI (gh) bulunamadı")),
            Some(_) => Some(tr("Terminalde 'gh auth login' ile giriş yap")),
            None if !d.gh_loaded => Some(tr("Yükleniyor…")),
            None if d.prs.is_empty() => Some(tr("Açık pull request yok")),
            None => None,
        };
        if let Some(m) = msg {
            s.text(m, Rect::new(r.x + 4.0, r.y + HEAD_H, r.w - 8.0, PR_ROW), 12.0, 400, p.dim, Align::Left);
            return;
        }
        for (i, pr) in d.prs.iter().take(4).enumerate() {
            let rr = Rect::new(r.x, r.y + HEAD_H + i as f32 * PR_ROW, r.w, PR_ROW - 2.0);
            self.hover_bg(ctx, rr, Hit::Pr(i), 8.0);
            let c = match pr.ci.as_str() {
                "SUCCESS" => Color::rgba(46, 204, 113, 255),
                "FAILURE" | "ERROR" => Color::rgba(255, 107, 107, 255),
                "PENDING" | "EXPECTED" => Color::rgba(241, 196, 15, 255),
                _ => p.dim.alpha(0.5),
            };
            s.fill_circle(rr.x + 10.0, rr.y + rr.h / 2.0, 4.0, c);
            s.text(&pr.title, Rect::new(rr.x + 22.0, rr.y, rr.w - 120.0, rr.h), 12.5, 500, p.text, Align::Left);
            let repo = pr.repo.rsplit('/').next().unwrap_or(&pr.repo);
            s.text(&format!("{repo} #{}", pr.number), Rect::new(rr.x + rr.w - 96.0, rr.y, 88.0, rr.h), 11.0, 400, p.dim, Align::Right);
            hits.push((rr, Hit::Pr(i)));
        }
    }

    /// Not bölümünü çizer; yazı alanını döndürür.
    fn draw_note(&self, ctx: &Ctx, r: Rect, hits: &mut Vec<(Rect, Hit)>) -> Rect {
        let p = &ctx.pal;
        self.header(ctx, r, '\u{E70B}', tr("Not"));
        let card = Rect::new(r.x, r.y + HEAD_H, r.w, r.h - HEAD_H);
        let s = &self.surf;
        s.fill_round(card, 12.0, p.text.alpha(if self.edit.as_ref().is_some_and(|e| e.target == EditTarget::Note) { 0.08 } else { 0.05 }));
        let a = card.inset(12.0);
        let editing = self.edit.as_ref().filter(|e| e.target == EditTarget::Note);
        let text = editing.map_or(self.note.as_str(), |e| e.text.as_str());
        s.push_clip(a);
        if text.is_empty() && editing.is_none() {
            s.text(tr("Yazmak için tıkla…"), Rect::new(a.x, a.y, a.w, 22.0), NOTE_SIZE, 400, p.dim, Align::Left);
        } else {
            s.text_wrapped(text, a, NOTE_SIZE, 400, p.text, self.scroll);
        }
        if let Some(e) = editing {
            let (cx, cy, lh) = s.caret_xy(&e.text, a.w, NOTE_SIZE, 400, e.utf16());
            let y = a.y + cy - self.scroll;
            s.fill_round(Rect::new(a.x + cx, y + 1.0, 1.5, lh - 2.0), 0.5, p.accent);
        }
        s.pop_clip();
        hits.push((card, Hit::Note));
        a
    }

    /// Tek satırlık düzenleme (grup adı) ve imleci.
    fn draw_line_edit(&self, ctx: &Ctx, e: &Field, r: Rect) {
        let (s, p) = (&self.surf, &ctx.pal);
        let before: String = e.text.chars().take(e.caret).collect();
        let cw = s.measure(&before, 12.5, 600);
        let shift = (cw - (r.w - 4.0)).max(0.0);
        s.push_clip(r);
        s.text(&e.text, Rect::new(r.x - shift, r.y, r.w + shift + 2000.0, r.h), 12.5, 600, p.text, Align::Left);
        s.pop_clip();
        s.fill_round(Rect::new(r.x + cw - shift, r.y + 4.0, 1.5, r.h - 8.0), 0.5, p.accent);
    }

    // ------------------------------------------------------------ yazı

    fn start_note(&mut self, lp: LPARAM) {
        if self.edit.as_ref().is_some_and(|e| e.target != EditTarget::Note) {
            self.commit();
        }
        if self.edit.is_none() {
            let caret = self.note.chars().count();
            self.edit = Some(Field { target: EditTarget::Note, text: self.note.clone(), caret });
        }
        let a = self.note_area;
        let (x, y) = lp_xy(lp, self.surf.scale);
        let surf = &self.surf;
        let scroll = self.scroll;
        if let Some(e) = self.edit.as_mut() {
            let u = surf.text_hit(&e.text, a.w, NOTE_SIZE, 400, x - a.x, y - a.y + scroll);
            e.caret = e.from_utf16(u);
        }
        take_focus(self.hwnd);
    }

    fn start_rename(&mut self, g: usize) {
        self.commit();
        let Some(Tile::Group { name, .. }) = self.tiles.get(g) else { return };
        self.group = Some(g);
        self.edit = Some(Field { target: EditTarget::Group(g), text: name.clone(), caret: name.chars().count() });
        take_focus(self.hwnd);
    }

    /// Yazmayı bitirir; not her değişiklikte zaten kaydedilir.
    fn commit(&mut self) {
        let Some(e) = self.edit.take() else { return };
        match e.target {
            EditTarget::Note => {
                self.note = e.text;
                save_file(&note_path(), &self.note);
            }
            EditTarget::Group(g) => {
                let name = e.text.trim().to_string();
                if let (false, Some(Tile::Group { name: n, .. })) = (name.is_empty(), self.tiles.get_mut(g)) {
                    *n = name;
                    save_tiles(&self.tiles);
                }
            }
        }
    }

    fn follow_caret(&mut self) {
        let Some(e) = self.edit.as_ref().filter(|e| e.target == EditTarget::Note) else { return };
        let a = self.note_area;
        let (_, y, lh) = self.surf.caret_xy(&e.text, a.w, NOTE_SIZE, 400, e.utf16());
        if y + lh - self.scroll > a.h {
            self.scroll = y + lh - a.h;
        } else if y < self.scroll {
            self.scroll = y;
        }
        self.scroll = self.scroll.max(0.0);
    }

    fn edit_char(&mut self, c: char) -> bool {
        let Some(e) = self.edit.as_mut() else { return false };
        let note = e.target == EditTarget::Note;
        match c {
            '\r' if note => e.insert("\n"),
            '\r' => {
                self.commit();
                return true;
            }
            '\u{1b}' => {
                if note {
                    self.commit();
                } else {
                    self.edit = None;
                }
                return true;
            }
            '\u{8}' => e.backspace(),
            '\u{16}' => {
                if let Some(t) = crate::system::clipboard_text(self.hwnd) {
                    let t = t.replace("\r\n", "\n");
                    e.insert(&if note { t } else { t.replace('\n', " ") });
                }
            }
            '\u{1}' => e.caret = e.len(),
            c if c.is_control() => return false,
            c => e.insert(&c.to_string()),
        }
        if note {
            if let Some(e) = &self.edit {
                self.note = e.text.clone();
                save_file(&note_path(), &self.note);
            }
        }
        self.follow_caret();
        true
    }

    fn edit_key(&mut self, vk: VIRTUAL_KEY) -> bool {
        let a = self.note_area;
        let surf = &self.surf;
        let Some(e) = self.edit.as_mut() else { return false };
        let note = e.target == EditTarget::Note;
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        match vk {
            VK_LEFT => e.caret = e.caret.saturating_sub(1),
            VK_RIGHT => e.caret = (e.caret + 1).min(e.len()),
            VK_HOME if !note || ctrl => e.caret = 0,
            VK_END if !note || ctrl => e.caret = e.len(),
            VK_HOME | VK_END | VK_UP | VK_DOWN if note => {
                let (x, y, lh) = surf.caret_xy(&e.text, a.w, NOTE_SIZE, 400, e.utf16());
                let (tx, ty) = match vk {
                    VK_HOME => (0.0, y + lh / 2.0),
                    VK_END => (a.w + 1000.0, y + lh / 2.0),
                    VK_UP => (x, y - lh / 2.0),
                    _ => (x, y + lh * 1.5),
                };
                e.caret = if ty < 0.0 { 0 } else { e.from_utf16(surf.text_hit(&e.text, a.w, NOTE_SIZE, 400, tx, ty)) };
            }
            VK_DELETE => {
                e.delete();
                if note {
                    self.note = e.text.clone();
                    save_file(&note_path(), &self.note);
                }
            }
            _ => return false,
        }
        self.follow_caret();
        true
    }

    // ------------------------------------------------------------ favori işlemleri

    fn add_to_view(&mut self, targets: Vec<String>) {
        for t in targets {
            if contains(&self.tiles, &t) {
                continue;
            }
            let f = Fav { name: display_name(&t), target: t };
            match self.group.and_then(|g| self.tiles.get_mut(g)) {
                Some(Tile::Group { items, .. }) => items.push(f),
                _ => self.tiles.push(Tile::Item(f)),
            }
        }
        save_tiles(&self.tiles);
    }

    fn new_group(&mut self, items: Vec<Fav>) -> usize {
        let name = unique_group_name(&self.tiles);
        self.tiles.push(Tile::Group { name, items });
        save_tiles(&self.tiles);
        self.tiles.len() - 1
    }

    /// Açık görünümdeki i. öğenin hedefi (grup değilse)
    fn target_at(&self, i: usize) -> Option<String> {
        match self.group.and_then(|g| self.tiles.get(g)) {
            Some(Tile::Group { items, .. }) => items.get(i).map(|f| f.target.clone()),
            _ => match self.tiles.get(i) {
                Some(Tile::Item(f)) => Some(f.target.clone()),
                _ => None,
            },
        }
    }

    fn popup(&self, ctx: &Ctx, entries: Vec<Entry>) -> Option<u32> {
        menu::popup(&ctx.pal, self.mon, entries, cursor(), false).map(|i| i & !menu::RIGHT)
    }

    fn add_menu(&mut self, ctx: &Ctx) {
        const FILE: u32 = 1;
        const FOLDER: u32 = 2;
        const GROUP: u32 = 3;
        const PIN: u32 = 100;
        let pins = &ctx.cfg.bar.pinned;
        let mut e = vec![
            Entry::item(FILE, tr("Dosya ya da program…"), '\u{E8E5}'),
            Entry::item(FOLDER, tr("Klasör…"), '\u{E8B7}'),
        ];
        if self.group.is_none() {
            e.push(Entry::item(GROUP, tr("Yeni grup"), '\u{E8F4}'));
        }
        let free: Vec<&String> = pins.iter().filter(|p| !contains(&self.tiles, p)).collect();
        if !free.is_empty() {
            let items = free.iter().enumerate().map(|(i, p)| Entry::item(PIN + i as u32, display_name(p), '\u{E718}')).collect();
            e.push(Entry::Sep);
            e.push(Entry::Sub { label: tr("Çubuktaki sabitlemeler").into(), glyph: Some('\u{E718}'), items });
        }
        match self.popup(ctx, e) {
            Some(FILE) => {
                if let Some(p) = pick(self.hwnd, false) {
                    self.add_to_view(vec![p]);
                }
            }
            Some(FOLDER) => {
                if let Some(p) = pick(self.hwnd, true) {
                    self.add_to_view(vec![p]);
                }
            }
            Some(GROUP) => {
                let g = self.new_group(Vec::new());
                self.start_rename(g);
            }
            Some(i) if i >= PIN => {
                if let Some(p) = free.get((i - PIN) as usize) {
                    self.add_to_view(vec![p.to_string()]);
                }
            }
            _ => {}
        }
    }

    fn tile_menu(&mut self, ctx: &Ctx, i: usize) {
        const OPEN: u32 = 1;
        const LOCATION: u32 = 2;
        const LEFT: u32 = 3;
        const RIGHT: u32 = 4;
        const REMOVE: u32 = 5;
        const OUT: u32 = 6;
        const RENAME: u32 = 7;
        const UNGROUP: u32 = 8;
        const CODE: u32 = 9;
        const NEW_GROUP: u32 = 99;
        const TO_GROUP: u32 = 100;
        let in_group = self.group;
        let is_group = in_group.is_none() && matches!(self.tiles.get(i), Some(Tile::Group { .. }));
        let target = self.target_at(i);
        let len = self.view_len();
        let mut e = vec![Entry::item(OPEN, tr("Aç"), '\u{E8A7}')];
        if is_group {
            e.push(Entry::item(RENAME, tr("Yeniden adlandır"), '\u{E8AC}'));
            e.push(Entry::item(UNGROUP, tr("Grubu dağıt"), '\u{E8C6}'));
        } else {
            if target.as_deref().is_some_and(|t| Path::new(t).exists()) {
                e.push(Entry::item(LOCATION, tr("Dosya konumunu aç"), '\u{E838}'));
            }
            if target.as_deref().is_some_and(|t| Path::new(t).is_dir()) && crate::vscode::installed() {
                e.push(Entry::item(CODE, tr("VS Code'da aç"), '\u{E943}'));
            }
            if in_group.is_some() {
                e.push(Entry::item(OUT, tr("Gruptan çıkar"), '\u{E8C6}'));
            } else {
                let mut items: Vec<Entry> = self
                    .tiles
                    .iter()
                    .enumerate()
                    .filter_map(|(j, t)| match t {
                        Tile::Group { name, .. } => Some(Entry::item(TO_GROUP + j as u32, name.clone(), '\u{E8B7}')),
                        _ => None,
                    })
                    .collect();
                if !items.is_empty() {
                    items.push(Entry::Sep);
                }
                items.push(Entry::item(NEW_GROUP, tr("Yeni grup"), '\u{E8F4}'));
                e.push(Entry::Sub { label: tr("Gruba taşı").into(), glyph: Some('\u{E8B7}'), items });
            }
        }
        e.push(Entry::Sep);
        if i > 0 {
            e.push(Entry::item(LEFT, tr("Sola taşı"), '\u{E76B}'));
        }
        if i + 1 < len {
            e.push(Entry::item(RIGHT, tr("Sağa taşı"), '\u{E76C}'));
        }
        e.push(Entry::item(REMOVE, if is_group { tr("Grubu sil") } else { tr("Favorilerden kaldır") }, '\u{E74D}'));
        let Some(cmd) = self.popup(ctx, e) else { return };
        match cmd {
            OPEN => {
                if self.activate(i) {
                    self.close();
                }
                return;
            }
            CODE => {
                if let Some(t) = &target {
                    crate::vscode::open(t);
                    self.close();
                }
            }
            LOCATION => {
                if let Some(t) = target {
                    let args = HSTRING::from(format!("/select,\"{t}\""));
                    unsafe {
                        ShellExecuteW(None, windows::core::w!("open"), windows::core::w!("explorer.exe"), &args, None, SW_SHOWNORMAL);
                    }
                }
                return;
            }
            RENAME => {
                self.start_rename(i);
                return;
            }
            _ => {}
        }
        fn list_swap<T>(v: &mut [T], a: usize, b: usize) {
            if a < v.len() && b < v.len() {
                v.swap(a, b);
            }
        }
        match (cmd, in_group) {
            (LEFT | RIGHT, g) => {
                let j = if cmd == LEFT { i.wrapping_sub(1) } else { i + 1 };
                match g.and_then(|g| self.tiles.get_mut(g)) {
                    Some(Tile::Group { items, .. }) => list_swap(items, i, j),
                    _ => list_swap(&mut self.tiles, i, j),
                }
            }
            (REMOVE, Some(g)) => {
                if let Some(Tile::Group { items, .. }) = self.tiles.get_mut(g) {
                    if i < items.len() {
                        items.remove(i);
                    }
                }
            }
            (REMOVE, None) => {
                if i < self.tiles.len() {
                    self.tiles.remove(i);
                }
            }
            (OUT, Some(g)) => {
                if let Some(Tile::Group { items, .. }) = self.tiles.get_mut(g) {
                    if i < items.len() {
                        let f = items.remove(i);
                        self.tiles.push(Tile::Item(f));
                    }
                }
            }
            (UNGROUP, None) => {
                if let Some(Tile::Group { items, .. }) = self.tiles.get(i).cloned() {
                    self.tiles.splice(i..=i, items.into_iter().map(Tile::Item));
                }
            }
            (NEW_GROUP, None) => {
                if let Some(Tile::Item(f)) = self.tiles.get(i).cloned() {
                    self.tiles.remove(i);
                    let g = self.new_group(vec![f]);
                    self.start_rename(g);
                }
            }
            (c, None) if c >= TO_GROUP => {
                let g = (c - TO_GROUP) as usize;
                if let (Some(Tile::Item(f)), true) = (self.tiles.get(i).cloned(), matches!(self.tiles.get(g), Some(Tile::Group { .. }))) {
                    if let Some(Tile::Group { items, .. }) = self.tiles.get_mut(g) {
                        items.push(f);
                    }
                    self.tiles.remove(i);
                }
            }
            _ => return,
        }
        save_tiles(&self.tiles);
    }

    /// Öğeyi açar ya da grubu gösterir. Panel kapanacaksa true döner.
    fn activate(&mut self, i: usize) -> bool {
        if self.group.is_none() {
            if let Some(Tile::Group { .. }) = self.tiles.get(i) {
                self.commit();
                self.group = Some(i);
                return false;
            }
        }
        match self.target_at(i) {
            Some(t) => {
                open_target(&t);
                true
            }
            None => false,
        }
    }

    fn hit(&self, lp: LPARAM) -> Option<Hit> {
        let (x, y) = lp_xy(lp, self.surf.scale);
        self.hits.iter().find(|(r, _)| r.contains(x, y)).map(|(_, h)| *h)
    }

    fn click(&mut self, h: Hit, ctx: &Ctx) -> Option<Action> {
        let close = |me: &mut Panel, a: Option<Action>| {
            me.close();
            a
        };
        match h {
            Hit::Clock => {
                crate::util::send_win(Some(VK_N));
                close(self, None)
            }
            Hit::Weather => close(self, Some(Action::Open("msnweather://forecast"))),
            Hit::Quick(q) => {
                self.close();
                match q {
                    // Panel kapanıp ekrandan çekildikten sonra
                    0 => crate::system::screenshot_after(300),
                    1 => return Some(Action::PickColor),
                    2 => crate::system::lock(),
                    _ => return Some(Action::Settings),
                }
                None
            }
            Hit::Sys => close(self, Some(Action::Open("taskmgr"))),
            Hit::Media(c) => Some(Action::Media(match c {
                -1 => MediaCmd::Prev,
                0 => MediaCmd::Toggle,
                _ => MediaCmd::Next,
            })),
            Hit::Add => {
                self.add_menu(ctx);
                None
            }
            Hit::Back => {
                self.commit();
                self.group = None;
                None
            }
            Hit::GroupTitle => {
                if let Some(g) = self.group {
                    if self.edit.is_none() {
                        self.start_rename(g);
                    }
                }
                None
            }
            Hit::Tile(i) => {
                if self.activate(i) {
                    self.close();
                }
                None
            }
            Hit::Fold(i) => {
                let key = FOLDABLE[i].to_string();
                if self.is_folded(&key) {
                    self.folded.retain(|k| *k != key);
                } else {
                    self.folded.push(key);
                }
                if let Ok(t) = serde_json::to_string(&self.folded) {
                    save_file(&folded_path(), &t);
                }
                None
            }
            Hit::GhAll => close(self, Some(Action::OpenUrl("https://github.com/pulls".into()))),
            Hit::Pr(i) => {
                let url = ctx.feeds.data.prs.get(i)?.url.clone();
                close(self, Some(Action::OpenUrl(url)))
            }
            Hit::Code(i) => {
                let p = crate::vscode::recent(5).get(i)?.path.clone();
                crate::vscode::open(&p);
                self.close();
                None
            }
            Hit::Favs | Hit::Markets | Hit::Note => None,
        }
    }

    pub fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM, ctx: &Ctx) -> Option<Option<Action>> {
        let mut out = None;
        match msg {
            WM_SETCURSOR if (lp.0 & 0xFFFF) as u32 == HTCLIENT => unsafe {
                let mut c = cursor();
                let _ = ScreenToClient(self.hwnd, &mut c);
                let lpc = LPARAM(((c.y as u16 as isize) << 16) | c.x as u16 as isize);
                let id = match self.hit(lpc) {
                    Some(Hit::Note) => IDC_IBEAM,
                    Some(Hit::GroupTitle) if self.edit.is_some() => IDC_IBEAM,
                    Some(Hit::Favs | Hit::Markets) | None => IDC_ARROW,
                    Some(_) => IDC_HAND,
                };
                if let Ok(cur) = LoadCursorW(None, id) {
                    SetCursor(cur);
                }
                return Some(None);
            },
            WM_MOUSEMOVE => {
                let h = self.hit(lp);
                if h == self.hover {
                    return Some(None);
                }
                self.hover = h;
            }
            WM_LBUTTONDOWN => match self.hit(lp) {
                Some(Hit::Note) => self.start_note(lp),
                Some(Hit::GroupTitle) if self.edit.as_ref().is_some_and(|e| matches!(e.target, EditTarget::Group(_))) => {}
                _ => self.commit(),
            },
            WM_LBUTTONUP => {
                if let Some(h) = self.hit(lp) {
                    out = self.click(h, ctx);
                }
            }
            WM_RBUTTONUP => {
                self.commit();
                match self.hit(lp) {
                    Some(Hit::Tile(i)) => self.tile_menu(ctx, i),
                    Some(Hit::GroupTitle) => {
                        // Grup menüsü kök listedeki haliyle açılır; yeniden adlandırma grubu yine açar
                        if let Some(g) = self.group {
                            self.group = None;
                            self.tile_menu(ctx, g);
                        }
                    }
                    Some(Hit::Favs | Hit::Add) => self.add_menu(ctx),
                    _ => return Some(Some(Action::Menu { widget: None })),
                }
                self.group = self.group.filter(|g| matches!(self.tiles.get(*g), Some(Tile::Group { .. })));
            }
            WM_MOUSEWHEEL => {
                if self.hit_screen() != Some(Hit::Note) {
                    return Some(None);
                }
                let delta = (wp.0 >> 16) as u16 as i16 as f32 / 120.0;
                let a = self.note_area;
                let text = self.edit.as_ref().map_or(&self.note, |e| &e.text);
                let total = self.surf.text_height(text, a.w, NOTE_SIZE, 400);
                self.scroll = (self.scroll - delta * 40.0).clamp(0.0, (total - a.h).max(0.0));
            }
            WM_CHAR if self.edit.is_some() => {
                let c = char::from_u32(wp.0 as u32).unwrap_or('\0');
                if !self.edit_char(c) {
                    return Some(None);
                }
            }
            WM_KEYDOWN if self.edit.is_some() => {
                if !self.edit_key(VIRTUAL_KEY(wp.0 as u16)) {
                    return None;
                }
            }
            WM_KEYDOWN if VIRTUAL_KEY(wp.0 as u16) == VK_ESCAPE => self.close(),
            WM_KILLFOCUS if self.edit.is_some() => self.commit(),
            WM_ACTIVATE if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE && self.edit.is_some() => self.commit(),
            WM_DROPFILES => {
                let files = crate::system::dropped_files(wp);
                if !files.is_empty() {
                    if !self.shown {
                        self.open(ctx);
                    }
                    self.add_to_view(files);
                }
            }
            _ => return None,
        }
        self.paint(ctx);
        Some(out)
    }

    /// Fare tekerleği mesajı ekran koordinatı taşır
    fn hit_screen(&self) -> Option<Hit> {
        let mut c = cursor();
        unsafe {
            let _ = ScreenToClient(self.hwnd, &mut c);
        }
        let (x, y) = (c.x as f32 / self.surf.scale, c.y as f32 / self.surf.scale);
        self.hits.iter().find(|(r, _)| r.contains(x, y)).map(|(_, h)| *h)
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.commit();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// Dosya ya da klasör seçtirir. Kısayollar (.lnk) çözülmeden kısayol olarak eklenir.
fn pick(owner: HWND, folder: bool) -> Option<String> {
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_NODEREFERENCELINKS, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let extra = if folder { FOS_PICKFOLDERS } else { FOS_NODEREFERENCELINKS };
        let _ = dlg.SetOptions(dlg.GetOptions().ok()? | extra);
        let title = HSTRING::from(if folder { tr("Panele klasör ekle") } else { tr("Panele dosya ya da program ekle") });
        let _ = dlg.SetTitle(&title);
        dlg.Show(owner).ok()?;
        let item = dlg.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_round_trip() {
        let tiles = vec![
            Tile::Item(Fav { name: "Not Defteri".into(), target: "C:\\Windows\\notepad.exe".into() }),
            Tile::Group { name: "Oyunlar".into(), items: vec![Fav { name: "Steam".into(), target: "shell:AppsFolder\\Valve.Steam".into() }] },
        ];
        let json = serde_json::to_string(&Store { tiles: tiles.clone() }).unwrap();
        assert!(json.contains("\"type\":\"group\""));
        let back: Store = serde_json::from_str(&json).unwrap();
        assert_eq!(back.tiles, tiles);
        assert!(contains(&tiles, "c:\\windows\\NOTEPAD.EXE"));
        assert!(contains(&tiles, "shell:AppsFolder\\Valve.Steam"));
        assert_eq!(unique_group_name(&[Tile::Group { name: format!("{} 1", tr("Grup")), items: vec![] }]), format!("{} 2", tr("Grup")));
    }

    #[test]
    fn section_keys_are_known() {
        for k in crate::config::PanelCfg::default().sections {
            assert!(SECTIONS.iter().any(|(s, _)| *s == k), "{k}");
        }
    }
}
