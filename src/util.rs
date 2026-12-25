use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_APP_REFRESH: u32 = WM_APP + 1;
pub const WM_APP_DATA: u32 = WM_APP + 2;
pub const WM_APP_APPBAR: u32 = WM_APP + 3;

pub fn app_icon(size: i32) -> HICON {
    unsafe {
        let inst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
        LoadImageW(inst, PCWSTR(1 as _), IMAGE_ICON, size, size, LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .unwrap_or_else(|_| LoadIconW(None, IDI_APPLICATION).unwrap_or_default())
    }
}

pub fn hwnd(v: isize) -> HWND {
    HWND(v as *mut _)
}

pub fn post_data_changed(host: isize) {
    unsafe {
        let _ = PostMessageW(hwnd(host), WM_APP_DATA, WPARAM(0), LPARAM(0));
    }
}

pub fn message_box(text: &str) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), w!("Taskbaroque"), MB_OK | MB_ICONWARNING);
    }
}

/// Uyarıyı ayrı bir iş parçacığında gösterir: çubuk, kutu kapatılana kadar donmaz.
pub fn message_box_async(text: String) {
    std::thread::spawn(move || message_box(&text));
}

pub struct Time {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub dow: u16,
    pub hour: u16,
    pub min: u16,
    pub sec: u16,
}

pub fn now() -> Time {
    let t = unsafe { GetLocalTime() };
    Time { year: t.wYear, month: t.wMonth, day: t.wDay, dow: t.wDayOfWeek, hour: t.wHour, min: t.wMinute, sec: t.wSecond }
}


pub fn fullscreen_busy() -> bool {
    use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE)
}

pub fn days_in_month(year: u16, month: u16) -> u16 {
    match month {
        2 if (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() },
        },
    }
}

pub fn send_win(extra: Option<VIRTUAL_KEY>) {
    let mut inputs = vec![key(VK_LWIN, false)];
    if let Some(k) = extra {
        inputs.push(key(k, false));
        inputs.push(key(k, true));
    }
    inputs.push(key(VK_LWIN, true));
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn send_combo(mods: &[VIRTUAL_KEY], k: VIRTUAL_KEY) {
    let mut inputs: Vec<INPUT> = mods.iter().map(|m| key(*m, false)).collect();
    inputs.push(key(k, false));
    inputs.push(key(k, true));
    inputs.extend(mods.iter().rev().map(|m| key(*m, true)));
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn open_path(p: &std::path::Path) {
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(p.as_os_str()), None, None, SW_SHOWNORMAL);
    }
}

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

pub fn migrate_autostart() {
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, w!("WinTheme"), RRF_RT_REG_SZ, None, None, None).is_ok() {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, w!("WinTheme"));
            set_autostart(true);
        }
    }
}

pub fn autostart_enabled() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, w!("Taskbaroque"), RRF_RT_REG_SZ, None, None, None).is_ok() }
}

pub fn autostart_target() -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, w!("Taskbaroque"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut len)).ok().ok()?;
    }
    let s = String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]);
    let s = s.trim();
    Some(s.strip_prefix('"').and_then(|r| r.split_once('"')).map(|(p, _)| p).unwrap_or(s).to_string())
}

pub fn set_autostart(on: bool) {
    unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else { return };
            let val: Vec<u16> = format!("\"{}\"", exe.display()).encode_utf16().chain(Some(0)).collect();
            let _ = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                w!("Taskbaroque"),
                REG_SZ.0,
                Some(val.as_ptr() as _),
                (val.len() * 2) as u32,
            );
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, w!("Taskbaroque"));
        }
    }
}

pub fn process_path(h: HWND) -> Option<String> {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    pid_path(pid)
}

pub fn end_task(wins: &[HWND]) {
    use std::os::windows::process::CommandExt;
    let me = unsafe { GetCurrentProcessId() };
    let mut pids: Vec<u32> = wins
        .iter()
        .map(|h| {
            let mut pid = 0u32;
            unsafe {
                GetWindowThreadProcessId(*h, Some(&mut pid));
            }
            pid
        })
        .filter(|p| *p != 0 && *p != me)
        .collect();
    pids.sort_unstable();
    pids.dedup();
    for pid in pids {
        let killed = unsafe {
            match OpenProcess(PROCESS_TERMINATE, false, pid) {
                Ok(p) => {
                    let ok = TerminateProcess(p, 1).is_ok();
                    let _ = CloseHandle(p);
                    ok
                }
                Err(_) => false,
            }
        };
        if !killed {
            let _ = std::process::Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/F"])
                .creation_flags(0x0800_0000)
                .spawn();
        }
    }
}

pub fn pid_path(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        (ok && n > 0).then(|| String::from_utf16_lossy(&buf[..n as usize]))
    }
}

pub fn file_description(path: &str) -> Option<String> {
    unsafe {
        let wpath = HSTRING::from(path);
        let size = GetFileVersionInfoSizeW(&wpath, None);
        if size == 0 {
            return None;
        }
        let mut block = vec![0u8; size as usize];
        GetFileVersionInfoW(&wpath, 0, size, block.as_mut_ptr() as _).ok()?;
        let query = |sub: &str| -> Option<(*const u8, u32)> {
            let mut ptr = std::ptr::null_mut();
            let mut len = 0u32;
            VerQueryValueW(block.as_ptr() as _, &HSTRING::from(sub), &mut ptr, &mut len)
                .as_bool()
                .then_some((ptr as *const u8, len))
        };
        let (tr, len) = query("\\VarFileInfo\\Translation")?;
        if len < 4 {
            return None;
        }
        let (lang, cp) = (*(tr as *const u16), *(tr as *const u16).add(1));
        let (s, n) = query(&format!("\\StringFileInfo\\{lang:04x}{cp:04x}\\FileDescription"))?;
        let text = std::slice::from_raw_parts(s as *const u16, n as usize);
        let d = String::from_utf16_lossy(text).trim_end_matches('\0').trim().to_string();
        (!d.is_empty()).then_some(d)
    }
}

fn class_of(h: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Ekranı geçici olarak kaplayan sistem arayüzleri: ekran alıntısı seçimi (Win+Shift+S), görev görünümü,
/// Alt+Tab, Başlat ve arama. Tam ekran uygulama sayılmazlar; yoksa çubuk kaybolup geri gelir.
fn shell_overlay(h: HWND) -> bool {
    if matches!(class_of(h).as_str(), "XamlExplorerHostIslandWindow" | "MultitaskingViewFrame" | "ForegroundStaging" | "Windows.UI.Core.CoreWindow") {
        return true;
    }
    let exe = process_path(h).and_then(|p| p.rsplit('\\').next().map(|n| n.to_ascii_lowercase())).unwrap_or_default();
    matches!(
        exe.as_str(),
        "screenclippinghost.exe" | "snippingtool.exe" | "screensketch.exe" | "shellexperiencehost.exe" | "startmenuexperiencehost.exe" | "searchhost.exe" | "searchapp.exe" | "textinputhost.exe"
    )
}

fn covers(h: HWND, mon: &RECT) -> bool {
    let mut r = RECT::default();
    let ok = unsafe { GetWindowRect(h, &mut r).is_ok() };
    ok && r.left <= mon.left && r.top <= mon.top && r.right >= mon.right && r.bottom >= mon.bottom
}

fn exact(h: HWND, mon: &RECT) -> bool {
    let mut r = RECT::default();
    let ok = unsafe { GetWindowRect(h, &mut r).is_ok() };
    ok && (r.left - mon.left).abs() <= 1 && (r.top - mon.top).abs() <= 1 && (r.right - mon.right).abs() <= 1 && (r.bottom - mon.bottom).abs() <= 1
}

/// Bu ekranda tam ekran bir pencere (video, oyun, sunum) var mı?
///
/// Önce öndeki pencereye bakılır. Öndeki pencere başka bir ekrandaysa (kullanıcı diğer ekranda bir
/// şeye tıkladıysa) bu ekrandaki en üstteki gerçek pencereye bakılır; video orada tam ekran açık
/// kalmaya devam ettiği sürece çubuk da gizli kalır.
pub fn fullscreen_on(hmon: windows::Win32::Graphics::Gdi::HMONITOR, mon: &RECT) -> bool {
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
    unsafe {
        let desktop = |h: HWND| matches!(class_of(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd");
        let fg = GetForegroundWindow();
        if !fg.is_invalid() && MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) == hmon && !shell_overlay(fg) {
            return covers(fg, mon) && !desktop(fg);
        }
        let me = GetCurrentProcessId();
        let mut h = GetTopWindow(None).unwrap_or_default();
        while !h.is_invalid() {
            let next = GetWindow(h, GW_HWNDNEXT).unwrap_or_default();
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            // Kendi pencerelerimiz, görünmeyenler, simge durumundakiler, bindirme/araç pencereleri sayılmaz
            let overlay = ex & (WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0) != 0;
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
            if pid != me && IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && !overlay && cloaked == 0 && MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) == hmon && !shell_overlay(h) {
                // Bu ekrandaki en üstteki pencere: tam ekransa gizle. Tarayıcılar tam ekrana geçince de
                // "büyütülmüş" işaretini korur; büyütülmüş normal pencere ise kenarlıkları yüzünden ekranın
                // birkaç piksel dışına taşar. O yüzden büyütülmüşse ekranla birebir aynı olmalı.
                return !desktop(h) && covers(h, mon) && (!IsZoomed(h).as_bool() || exact(h, mon));
            }
            h = next;
        }
        false
    }
}

/// Pencerenin uygulama kimliği (AUMID). Mağaza uygulamaları (ör. Windows Güvenliği)
/// ApplicationFrameHost.exe içinde açılır; gerçek uygulama ancak bu kimlikle bulunur.
pub fn window_aumid(h: HWND) -> Option<String> {
    use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow, PROPERTYKEY};
    // PKEY_AppUserModel_ID
    const KEY: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };
    let from_store = unsafe {
        SHGetPropertyStoreForWindow::<_, IPropertyStore>(h).ok().and_then(|st| st.GetValue(&KEY).ok()).and_then(|v| {
            let p = PropVariantToStringAlloc(&v).ok()?;
            let s = p.to_string().ok();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
            s
        })
    };
    if let Some(s) = from_store.filter(|s| !s.is_empty()) {
        return Some(s);
    }
    // Çerçevenin içindeki asıl pencerenin (CoreWindow) süreci paketliyse kimliği oradan alınır
    let mut pids = vec![];
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    pids.push(pid);
    /// Panik korumalı giriş noktası; asıl iş `child_body`.
    unsafe extern "system" fn child(c: HWND, lp: LPARAM) -> BOOL {
        crate::util::guard(|| unsafe { child_body(c, lp) }).unwrap_or(BOOL(1))
    }

    unsafe fn child_body(c: HWND, lp: LPARAM) -> BOOL {
        let v = &mut *(lp.0 as *mut Vec<u32>);
        let mut pid = 0u32;
        GetWindowThreadProcessId(c, Some(&mut pid));
        if !v.contains(&pid) {
            v.push(pid);
        }
        TRUE
    }
    unsafe {
        let _ = EnumChildWindows(h, Some(child), LPARAM(&mut pids as *mut _ as isize));
    }
    pids.into_iter().rev().find_map(pid_aumid)
}

fn pid_aumid(pid: u32) -> Option<String> {
    use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 260];
        let mut n = buf.len() as u32;
        let r = GetApplicationUserModelId(p, &mut n, PWSTR(buf.as_mut_ptr()));
        let _ = CloseHandle(p);
        (r.is_ok() && n > 1).then(|| String::from_utf16_lossy(&buf[..n as usize - 1]))
    }
}


/// Hata günlüğüne bir satır ekler (`crash.log`, en fazla ~256 KB; büyürse baştan başlar).
pub fn log_error(what: &str) {
    use std::io::Write;
    let path = crate::config::dir().join("crash.log");
    let big = std::fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024);
    let file = if big { std::fs::File::create(&path) } else { std::fs::OpenOptions::new().create(true).append(true).open(&path) };
    if let Ok(mut f) = file {
        let t = unsafe { GetLocalTime() };
        let _ = writeln!(
            f,
            "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] v{} {what}",
            t.wYear,
            t.wMonth,
            t.wDay,
            t.wHour,
            t.wMinute,
            t.wSecond,
            env!("CARGO_PKG_VERSION")
        );
    }
}

/// Windows'tan çağrılan bir giriş noktasını (pencere yordamı, kanca…) panikten korur.
/// `extern "system"` fonksiyonundan taşan panik programı anında kapatır ve görev çubuğu
/// ortada kalmaz; burada yakalanır, günlüğe yazılır ve `None` döner, program çalışmaya devam eder.
pub fn guard<R>(f: impl FnOnce() -> R) -> Option<R> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok()
}

/// Dosyayı önce yanındaki geçici dosyaya yazar, sonra yerine taşır: yazım yarıda kalırsa
/// (elektrik kesintisi, program kapanması) eski dosya bozulmadan kalır.
pub fn write_atomic(path: &std::path::Path, data: impl AsRef<[u8]>) -> std::io::Result<()> {
    let data = data.as_ref();
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    // Bağlantı (symlink) ise yerine dosya koyma: hedefine doğrudan yaz
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return std::fs::write(path, data);
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", std::process::id()));
    let tmp = std::path::PathBuf::from(tmp);
    std::fs::write(&tmp, data)?;
    // Dosya o an başka bir programda açıksa (antivirüs, OneDrive, düzenleyici) taşıma başarısız
    // olabilir: birkaç kez dene, olmazsa eskisi gibi doğrudan yaz (değişiklik kaybolmasın)
    for i in 0..4 {
        if std::fs::rename(&tmp, path).is_ok() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(15 << i));
    }
    let _ = std::fs::remove_file(&tmp);
    std::fs::write(path, data)
}

/// Çalışan Taskbaroque'ların gizli ana pencereleri. Kapanırken takılmış bir eski kopyanın
/// penceresi (süreci çıkış kodunu almış) listeye girmez.
pub fn live_hosts() -> Vec<HWND> {
    const STILL_ACTIVE: u32 = 259;
    let mut out = Vec::new();
    unsafe {
        let mut after = HWND::default();
        while let Ok(h) = FindWindowExW(None, after, w!("TaskbaroqueWnd"), w!("TaskbaroqueHost")) {
            if h.is_invalid() {
                break;
            }
            after = h;
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let alive = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                Ok(p) => {
                    let mut code = STILL_ACTIVE;
                    let ok = GetExitCodeProcess(p, &mut code).is_ok();
                    let _ = CloseHandle(p);
                    !ok || code == STILL_ACTIVE
                }
                Err(_) => true,
            };
            if alive {
                out.push(h);
            }
        }
    }
    out
}

/// Kullanıcının son klavye/fare kullanımından bu yana geçen süre (sn).
pub fn idle_secs() -> f32 {
    use windows::Win32::System::SystemInformation::GetTickCount;
    let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        if !GetLastInputInfo(&mut li).as_bool() {
            return 0.0;
        }
        GetTickCount().wrapping_sub(li.dwTime) as f32 / 1000.0
    }
}

/// Kimse ekrana bakmıyorken (2 dakikadır girdi yok) süs animasyonları saniyede bir kareye iner.
pub fn throttle_ms(ms: u32) -> u32 {
    if idle_secs() > 120.0 {
        ms.max(1000)
    } else {
        ms
    }
}

/// Uzun süre çalışan bir arka plan işini başlatır; iş panik atarsa (ör. beklenmedik ağ verisi)
/// özellik sessizce ölmesin diye bekleyip yeniden başlatır (5 sn'den 60 sn'ye kadar artarak).
/// İş normal biterse iş parçacığı da biter.
pub fn spawn_resilient(name: &str, mut f: impl FnMut() + Send + 'static) {
    let label = name.to_string();
    let _ = std::thread::Builder::new().name(label.clone()).spawn(move || {
        let mut wait = 5;
        loop {
            if guard(&mut f).is_some() {
                return;
            }
            log_error(&format!("{label} yeniden başlatılıyor ({wait} sn sonra)"));
            std::thread::sleep(std::time::Duration::from_secs(wait));
            wait = (wait * 2).min(60);
        }
    });
}
