//! ITaskbarList3 mesajlarını yakalar: başka uygulamaların görev çubuğu düğmesine
//! koyduğu rozet (overlay) ikonları — ör. Discord'un kırmızı okunmamış rozeti.
//!
//! Windows'un ITaskbarList uygulaması, `Shell_TrayWnd` penceresinin "TaskbandHWND"
//! özelliğindeki pencereye WM_USER+N mesajları gönderir (ManagedShell/RetroBar ile aynı yöntem).
//! Bu özelliği kendi gizli penceremize yönlendirir, çıkışta eski değerine geri alırız.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime};

use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::util;

const PROP: windows::core::PCWSTR = w!("TaskbandHWND");
/// Rozetler burada da tutulur: Windows'un çubuğu rozeti hatırlar, uygulamalar (Discord gibi) ise
/// yalnızca okunmamış sayısı değişince yeniden gönderir. Taskbaroque yeniden başlayınca rozetler
/// kaybolmasın diye son hâl diske yazılır ve açılışta, pencere hâlâ aynı süreçteyse geri yüklenir.
const STORE: &str = "badges.bin";
const SET_OVERLAY: u32 = WM_USER + 79;
/// ITaskbarList3::SetProgressValue: lParam 0..=65534
const SET_PROGRESS_VALUE: u32 = WM_USER + 64;
/// ITaskbarList3::SetProgressState: lParam TBPF_* (0 yok, 1 belirsiz, 2 normal, 4 hata, 8 duraklatıldı)
const SET_PROGRESS_STATE: u32 = WM_USER + 65;
const PROGRESS_MAX: f32 = 65534.0;
/// Taskbaroque bundan uzun süre kapalı kaldıysa kayıtlı rozetler geri yüklenmez: o arada uygulama
/// rozeti kaldırmış olabilir (ör. bilgisayar kapalıyken mesajlar telefondan okunmuş).
const RESTORE_WITHIN: Duration = Duration::from_secs(120);
/// Rozet yeni geldiyse pencereye geçmek onu silmez (bildirimle birlikte öne gelen uygulamalar için).
const FRESH: Duration = Duration::from_secs(3);

struct State {
    hwnd: HWND,
    notify: isize,
    /// (tray penceresi, önceki TaskbandHWND değeri)
    saved: Vec<(isize, isize)>,
    /// pencere -> kendi kopyamız olan rozet ikonu
    overlays: HashMap<isize, isize>,
    /// pencere -> rozetin geldiği an
    set_at: HashMap<isize, Instant>,
    /// pencere -> (durum, ilerleme 0..=65534)
    progress: HashMap<isize, (u8, u32)>,
    /// pencere -> en son çizimi tetikleyen ilerleme (küçük adımlar birikince yeniden çizilsin)
    drawn: HashMap<isize, (u8, u32)>,
    /// Rozet dosyasının en son yazıldığı an (açık kaldığımızı gösteren nabız)
    saved_at: Instant,
}

/// Görev çubuğu düğmesindeki ilerleme (indirme, kopyalama…)
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Progress {
    /// Ne kadar kaldığı bilinmiyor
    Indeterminate,
    Normal(f32),
    Error(f32),
    Paused(f32),
}

static GENERATION: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Rozet ya da ilerleme her değiştiğinde artar (çubuğun yeniden çizilmesi gerekir mi?)
pub fn generation() -> u32 {
    GENERATION.load(std::sync::atomic::Ordering::Relaxed)
}

fn bump() {
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// Pencerenin ilerleme durumu.
pub fn progress(h: HWND) -> Option<Progress> {
    ST.with(|s| {
        let (state, v) = *s.borrow().as_ref()?.progress.get(&(h.0 as isize))?;
        Some(decode(state, v))
    })
}

fn decode(state: u8, v: u32) -> Progress {
    let f = (v as f32 / PROGRESS_MAX).clamp(0.0, 1.0);
    match state {
        1 => Progress::Indeterminate,
        4 => Progress::Error(f),
        8 => Progress::Paused(f),
        _ => Progress::Normal(f),
    }
}

/// Eski (durum, değer) + gelen mesaj → yeni hâl. Windows gibi: değer verilince "yok" ya da
/// "belirsiz" durumdan normale geçilir; durum 0 ilerlemeyi kaldırır.
fn next_progress(old: Option<(u8, u32)>, state: Option<u8>, value: Option<u32>) -> Option<(u8, u32)> {
    match (state, value) {
        (Some(0), _) => None,
        (Some(state), _) => Some((state, old.map_or(0, |o| o.1))),
        (None, Some(v)) => Some((old.map_or(2, |o| if o.0 == 1 { 2 } else { o.0 }), v.min(PROGRESS_MAX as u32))),
        (None, None) => old,
    }
}

fn needs_redraw(drawn: Option<(u8, u32)>, new: Option<(u8, u32)>) -> bool {
    match (drawn, new) {
        (Some(a), Some(b)) => a.0 != b.0 || a.1.abs_diff(b.1) >= 655,
        (None, None) => false,
        _ => true,
    }
}

/// İlerleme mesajını işler; görünür bir değişiklik olduysa `notify` penceresini döndürür.
fn set_progress(h: isize, state: Option<u8>, value: Option<u32>) -> Option<isize> {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        let st = s.as_mut()?;
        let old = st.progress.get(&h).copied();
        let new = next_progress(old, state, value);
        match new {
            Some(n) => st.progress.insert(h, n),
            None => st.progress.remove(&h),
        };
        // Her küçük adımda değil, son çizilene göre en az %1'lik değişimde yeniden çiz
        let drawn = st.drawn.get(&h).copied();
        if !needs_redraw(drawn, new) {
            return None;
        }
        match new {
            Some(n) => st.drawn.insert(h, n),
            None => st.drawn.remove(&h),
        };
        bump();
        Some(st.notify)
    })
}

thread_local! {
    static ST: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn trays() -> Vec<HWND> {
    let mut v = Vec::new();
    unsafe {
        let mut after = HWND::default();
        while let Ok(h) = FindWindowExW(None, after, w!("Shell_TrayWnd"), None) {
            if h.is_invalid() {
                break;
            }
            v.push(h);
            after = h;
        }
    }
    v
}

pub fn start(notify: isize) {
    if ST.with(|s| s.borrow().is_some()) {
        apply();
        return;
    }
    unsafe {
        let Ok(inst) = GetModuleHandleW(None) else { return };
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: inst.into(),
            lpszClassName: w!("TaskbaroqueTaskband"),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let Ok(hwnd) = CreateWindowExW(WS_EX_TOOLWINDOW, w!("TaskbaroqueTaskband"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, inst, None) else {
            return;
        };
        ST.with(|s| *s.borrow_mut() = Some(State { hwnd, notify, saved: Vec::new(), overlays: load(), set_at: HashMap::new(), progress: HashMap::new(), drawn: HashMap::new(), saved_at: Instant::now() }));
    }
    apply();
}

fn pid_of(h: isize) -> u32 {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(util::hwnd(h), Some(&mut pid));
    }
    pid
}

/// Kayıt: pencere (i64), süreç (u32), genişlik, yükseklik (u32), BGRA pikseller
fn save(overlays: &HashMap<isize, isize>) {
    let mut out = Vec::new();
    for (h, icon) in overlays {
        let Some((w, ht, px)) = crate::gfx::icon_pixels(HICON(*icon as _)) else { continue };
        out.extend((*h as i64).to_le_bytes());
        out.extend(pid_of(*h).to_le_bytes());
        out.extend(w.to_le_bytes());
        out.extend(ht.to_le_bytes());
        out.extend(px);
    }
    let _ = crate::util::write_atomic(&crate::config::dir().join(STORE), out);
}

fn load() -> HashMap<isize, isize> {
    let mut map = HashMap::new();
    let path = crate::config::dir().join(STORE);
    // Dosya kapanışta da yazılır; değişme zamanı Taskbaroque'un en son ne zaman çalıştığını gösterir
    let recent = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|d| d < RESTORE_WITHIN);
    if !recent {
        return map;
    }
    let Ok(b) = std::fs::read(path) else { return map };
    let u32_at = |i: usize| b.get(i..i + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap()));
    let mut i = 0;
    while let (Some(hb), Some(pid), Some(w), Some(h)) = (b.get(i..i + 8), u32_at(i + 8), u32_at(i + 12), u32_at(i + 16)) {
        let hwnd = i64::from_le_bytes(hb.try_into().unwrap()) as isize;
        let n = (w as usize) * (h as usize) * 4;
        let Some(px) = b.get(i + 20..i + 20 + n) else { break };
        i += 20 + n;
        // Pencere kapandıysa ya da tutamaç başka bir sürece geçtiyse rozet eskimiştir
        if !unsafe { IsWindow(util::hwnd(hwnd)) }.as_bool() || pid_of(hwnd) != pid {
            continue;
        }
        if let Some(icon) = crate::gfx::icon_from_pixels(w, h, px) {
            map.insert(hwnd, icon.0 as isize);
        }
    }
    map
}

/// Tüm `Shell_TrayWnd` pencerelerini (Explorer'ınki ve bizimki) kendi penceremize yönlendirir.
/// Ucuz; Explorer yeniden başladığında veya tray penceremiz sonradan oluştuğunda tekrar çağrılır.
pub fn apply() {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        let Some(st) = s.as_mut() else { return };
        unsafe {
            st.saved.retain(|(t, _)| IsWindow(util::hwnd(*t)).as_bool());
            for t in trays() {
                let cur = GetPropW(t, PROP);
                if cur.0 as isize == st.hwnd.0 as isize {
                    continue;
                }
                if !st.saved.iter().any(|(x, _)| *x == t.0 as isize) {
                    st.saved.push((t.0 as isize, cur.0 as isize));
                }
                let _ = SetPropW(t, PROP, HANDLE(st.hwnd.0));
            }
        }
    });
}

fn explorer_tasklist(tray: HWND) -> isize {
    unsafe {
        FindWindowExW(tray, None, w!("ReBarWindow32"), None)
            .and_then(|rebar| FindWindowExW(rebar, None, w!("MSTaskSwWClass"), None))
            .map_or(0, |h| h.0 as isize)
    }
}

pub fn stop() {
    let Some(st) = ST.with(|s| s.borrow_mut().take()) else { return };
    unsafe {
        for (t, prev) in &st.saved {
            let t = util::hwnd(*t);
            if !IsWindow(t).as_bool() || GetPropW(t, PROP).0 as isize != st.hwnd.0 as isize {
                continue;
            }
            // Önceki değer ölü bir pencereyse (ör. önceki çalışmamız çöktüyse) Explorer'ın kendi
            // görev listesine geri bağla
            let prev = if *prev != 0 && IsWindow(util::hwnd(*prev)).as_bool() { *prev } else { explorer_tasklist(t) };
            if prev != 0 {
                let _ = SetPropW(t, PROP, HANDLE(prev as _));
            } else {
                let _ = RemovePropW(t, PROP);
            }
        }
        // Kapanış anını da kaydet: açılışta rozetlerin ne kadar eski olduğuna buna bakılır
        save(&st.overlays);
        for icon in st.overlays.values() {
            let _ = DestroyIcon(HICON(*icon as _));
        }
        let _ = DestroyWindow(st.hwnd);
    }
}

/// Pencerenin rozet ikonu (bize ait kopya; çağıran yok etmemeli).
pub fn overlay(h: HWND) -> Option<HICON> {
    ST.with(|s| s.borrow().as_ref()?.overlays.get(&(h.0 as isize)).map(|i| HICON(*i as _)))
}

/// Kullanıcı rozetli pencereye geçti: rozet görüldü sayılır ve kalkar. Bazı uygulamalar
/// (ör. Discord'un yeni istemcisi) sayıyı açılışta bir kez gönderip okununca kaldırmıyor;
/// rozeti hâlâ göstermek isteyen uygulama yeni bir değişiklikte zaten yeniden gönderir.
/// Rozet kalktıysa `true`.
pub fn seen(h: HWND) -> bool {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        let Some(st) = s.as_mut() else { return false };
        let k = h.0 as isize;
        if st.set_at.get(&k).is_some_and(|t| t.elapsed() < FRESH) {
            return false;
        }
        let Some(icon) = st.overlays.remove(&k) else { return false };
        st.set_at.remove(&k);
        unsafe {
            let _ = DestroyIcon(HICON(icon as _));
        }
        save(&st.overlays);
        bump();
        true
    })
}

/// Kapanmış pencerelerin rozetlerini bırakır.
pub fn prune() {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        let Some(st) = s.as_mut() else { return };
        let before = st.overlays.len();
        st.overlays.retain(|h, icon| unsafe {
            let alive = IsWindow(util::hwnd(*h)).as_bool();
            if !alive {
                let _ = DestroyIcon(HICON(*icon as _));
            }
            alive
        });
        let overlays = &st.overlays;
        st.set_at.retain(|h, _| overlays.contains_key(h));
        st.progress.retain(|h, _| unsafe { IsWindow(util::hwnd(*h)).as_bool() });
        let progress = &st.progress;
        st.drawn.retain(|h, _| progress.contains_key(h));
        // Rozetler değişmese de dakikada bir yaz: dosyanın tarihi "en son ne zaman açıktık"
        // demek; çökme ya da zorla kapatmadan sonra açılışta rozetler yine geri gelsin
        if st.overlays.len() != before || (!st.overlays.is_empty() && st.saved_at.elapsed() > Duration::from_secs(60)) {
            save(&st.overlays);
            st.saved_at = Instant::now();
        }
    });
}

fn set_overlay(h: isize, icon: HICON) -> Option<isize> {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        let st = s.as_mut()?;
        unsafe {
            if let Some(old) = st.overlays.remove(&h) {
                let _ = DestroyIcon(HICON(old as _));
            }
            st.set_at.remove(&h);
            if !icon.is_invalid() {
                if let Ok(copy) = CopyIcon(icon) {
                    st.overlays.insert(h, copy.0 as isize);
                    st.set_at.insert(h, Instant::now());
                }
            }
        }
        save(&st.overlays);
        bump();
        Some(st.notify)
    })
}

/// Panik korumalı giriş noktası; asıl iş `wndproc_body`.
unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    crate::util::guard(|| unsafe { wndproc_body(hwnd, msg, wp, lp) }).unwrap_or_else(|| DefWindowProcW(hwnd, msg, wp, lp))
}

unsafe fn wndproc_body(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == SET_OVERLAY {
        if let Some(notify) = set_overlay(wp.0 as isize, HICON(lp.0 as _)) {
            let _ = PostMessageW(util::hwnd(notify), util::WM_APP_REFRESH, WPARAM(0), LPARAM(0));
        }
        return LRESULT(0);
    }
    if msg == SET_PROGRESS_STATE || msg == SET_PROGRESS_VALUE {
        let h = wp.0 as isize;
        let changed = if msg == SET_PROGRESS_STATE { set_progress(h, Some(lp.0 as u8), None) } else { set_progress(h, None, Some(lp.0 as u32)) };
        if let Some(notify) = changed {
            let _ = PostMessageW(util::hwnd(notify), util::WM_APP_REFRESH, WPARAM(0), LPARAM(0));
        }
        return LRESULT(0);
    }
    // Diğer ITaskbarList mesajları (küçük resim düğmeleri…) şimdilik yok sayılır
    if (WM_USER..WM_USER + 100).contains(&msg) {
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

#[cfg(test)]
mod tests {
    #[test]
    fn progress_follows_windows_rules() {
        use super::{decode, next_progress, Progress};
        // Küçük adımlar birikince yeniden çizilir (son çizilene göre)
        assert!(!super::needs_redraw(Some((2, 1000)), Some((2, 1300))));
        assert!(super::needs_redraw(Some((2, 1000)), Some((2, 1700))));
        assert!(super::needs_redraw(Some((2, 1000)), None));
        // Değer tek başına gelince normal ilerleme başlar
        let p = next_progress(None, None, Some(32767));
        assert_eq!(p, Some((2, 32767)));
        assert!(matches!(decode(2, 32767), Progress::Normal(f) if (f - 0.5).abs() < 0.01));
        // Belirsizken değer gelirse normale geçer; duraklatılmışken değer durumu bozmaz
        assert_eq!(next_progress(Some((1, 0)), None, Some(100)), Some((2, 100)));
        assert_eq!(next_progress(Some((8, 10)), None, Some(100)), Some((8, 100)));
        // Durum değişince değer korunur, 0 kaldırır
        assert_eq!(next_progress(Some((2, 500)), Some(4), None), Some((4, 500)));
        assert_eq!(next_progress(Some((2, 500)), Some(0), None), None);
        // Taşan değer sınırda kalır
        assert_eq!(next_progress(None, None, Some(u32::MAX)), Some((2, 65534)));
        assert_eq!(decode(1, 0), Progress::Indeterminate);
    }

    #[test]
    fn badge_pixels_roundtrip() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        let _ = crate::gfx::init();
        // Yarı saydam kenarlı 16x16 kırmızı rozet
        let px: Vec<u8> = (0..16 * 16).flat_map(|i| [0u8, 0, 220, if i % 16 == 0 { 128 } else { 255 }]).collect();
        let icon = crate::gfx::icon_from_pixels(16, 16, &px).expect("simge oluşmadı");
        let (w, h, back) = crate::gfx::icon_pixels(icon).expect("pikseller okunamadı");
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyIcon(icon);
        }
        assert_eq!((w, h), (16, 16));
        assert_eq!(back, px);
    }
}
