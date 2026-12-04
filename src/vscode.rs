//! Visual Studio Code: son projeler (workspaceStorage), açık pencereler ve klasörü VS Code'da açma.
//! VS Code her proje için `workspaceStorage/<hash>/workspace.json` tutar; klasörün değişme zamanı
//! projenin en son ne zaman kullanıldığını gösterir.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use windows::core::{w, HSTRING};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub name: String,
    pub path: String,
    /// Şu an bir VS Code penceresinde açık
    pub open: bool,
}

thread_local! {
    static CACHE: RefCell<Option<(Instant, Vec<Project>)>> = const { RefCell::new(None) };
}

fn user_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Code").join("User"))
}

/// VS Code'un yürütülebilir dosyası (kullanıcı ya da sistem kurulumu)
pub fn exe() -> Option<PathBuf> {
    let mut c = Vec::new();
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        c.push(PathBuf::from(l).join("Programs").join("Microsoft VS Code").join("Code.exe"));
    }
    for v in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(p) = std::env::var_os(v) {
            c.push(PathBuf::from(p).join("Microsoft VS Code").join("Code.exe"));
        }
    }
    c.into_iter().find(|p| p.exists())
}

pub fn installed() -> bool {
    exe().is_some()
}

/// "file:///d%3A/Repos/x" -> "d:\Repos\x"
fn uri_path(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file:///")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    let s = String::from_utf8(out).ok()?.replace('/', "\\");
    // Sürücü harfi büyük olsun
    let mut ch = s.chars();
    Some(match ch.next() {
        Some(d) => d.to_ascii_uppercase().to_string() + ch.as_str(),
        None => s,
    })
}

/// Açık VS Code pencerelerinin klasörleri (storage.json)
fn open_folders(user: &Path) -> Vec<String> {
    let Ok(t) = std::fs::read_to_string(user.join("globalStorage").join("storage.json")) else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&t) else { return Vec::new() };
    let ws = &v["windowsState"];
    let mut out: Vec<String> = ws["openedWindows"].as_array().into_iter().flatten().chain(std::iter::once(&ws["lastActiveWindow"])).filter_map(|w| w["folder"].as_str()).filter_map(uri_path).collect();
    out.dedup();
    out
}

fn scan(limit: usize) -> Vec<Project> {
    let Some(user) = user_dir() else { return Vec::new() };
    let open = open_folders(&user);
    let mut found: Vec<(SystemTime, String)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(user.join("workspaceStorage")) {
        for e in rd.flatten() {
            let dir = e.path();
            let Ok(t) = std::fs::read_to_string(dir.join("workspace.json")) else { continue };
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&t) else { continue };
            let Some(path) = v["folder"].as_str().and_then(uri_path) else { continue };
            if !Path::new(&path).is_dir() {
                continue;
            }
            // state.vscdb proje her kullanıldığında yazılır
            let m = std::fs::metadata(dir.join("state.vscdb")).or_else(|_| std::fs::metadata(&dir)).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
            found.push((m, path));
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out: Vec<Project> = Vec::new();
    for (_, path) in found {
        if out.iter().any(|p| p.path.eq_ignore_ascii_case(&path)) {
            continue;
        }
        let name = Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone());
        let is_open = open.iter().any(|o| o.eq_ignore_ascii_case(&path));
        out.push(Project { name, path, open: is_open });
        if out.len() >= limit {
            break;
        }
    }
    // Açık olanlar başta
    out.sort_by_key(|p| !p.open);
    out
}

/// Son projeler (en fazla `limit`); 15 saniyede bir yeniden okunur
pub fn recent(limit: usize) -> Vec<Project> {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some((t, v)) = c.as_ref() {
            if t.elapsed().as_secs() < 15 {
                return v.iter().take(limit).cloned().collect();
            }
        }
        let v = scan(12);
        *c = Some((Instant::now(), v.clone()));
        v.into_iter().take(limit).collect()
    })
}

/// Klasörü (ya da dosyayı) VS Code'da açar; zaten açıksa o pencere öne gelir
pub fn open(path: &str) -> bool {
    let Some(exe) = exe() else { return false };
    let arg = HSTRING::from(format!("\"{}\"", path.trim_end_matches('\\')));
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(exe.as_os_str()), &arg, None, SW_SHOWNORMAL) }.0 as isize > 32
}

/// Görev çubuğu grubu VS Code mu
pub fn is_code_path(p: &str) -> bool {
    Path::new(p).file_name().is_some_and(|n| n.eq_ignore_ascii_case("code.exe"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris() {
        assert_eq!(uri_path("file:///d%3A/Repos/Trade%20Containers").as_deref(), Some("D:\\Repos\\Trade Containers"));
        assert_eq!(uri_path("file:///c%3A/Users/%C3%A7a%C4%9F").as_deref(), Some("C:\\Users\\çağ"));
        assert_eq!(uri_path("vscode-remote://wsl/x"), None);
        assert!(is_code_path("C:\\Users\\U\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe"));
    }
}
