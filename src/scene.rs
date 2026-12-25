//! Görev çubuğunun yanındaki pixel art manzaralar (dağlar, İstanbul, Ay…) ve bazılarında
//! ara sıra oynayan kısa sahneler: Ay'da savaşçı-uzaylı çatışması, stadyumda gol atağı.
//!
//! Manzaralar iki türlü çizilir:
//! - "segments": şeridin benzersiz parçaları (cami, Dünya, kulübe…) ekranda yalnızca bir kez,
//!   çubuğun iki yanına dağıtılarak çizilir; geri kalan yerde yalnızca zemin bandı devam eder.
//! - "tile": tekrarı doğal olan şeritler (stadyum tribünü) döşenir.
//!
//! Varlıklar `tools/assets.py` ile ChatGPT sayfalarından üretilir (assets/scenes, assets/actors).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::Deserialize;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;

use crate::app::Ctx;
use crate::gfx::{Color, Rect, Surface};
use crate::sprites::{Part, Size};

/// (ayar anahtarı, görünen ad)
pub const SCENES: [(&str, &str); 10] = [
    ("mountains", "Dağlar"),
    ("winter_cozy", "Karlı köy"),
    ("istanbul", "İstanbul"),
    ("antalya", "Antalya"),
    ("moon", "Ay"),
    ("space", "Uzay"),
    ("stadium", "Stadyum"),
    ("galaxy", "Galaksi"),
    ("developer", "Yazılım dünyası"),
    ("construction", "İnşaat alanı"),
];

pub fn is_scene(key: &str) -> bool {
    SCENES.iter().any(|(k, _)| *k == key)
}

#[derive(Deserialize, Clone, Debug)]
struct Prop {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    #[allow(dead_code)]
    name: String,
    #[serde(default)]
    fly: bool,
}

#[derive(Deserialize, Clone, Debug)]
struct Meta {
    mode: String,
    w: f32,
    h: f32,
    walk: f32,
    night: bool,
    props: Vec<Prop>,
    #[serde(default)]
    extra: HashMap<String, Part>,
    #[serde(default)]
    ground: Option<Size>,
    /// Soldan yumuşayan parçalar (panoramada; eski biçimde iki yandan)
    #[serde(default)]
    segments: Vec<Part>,
    /// Sağdan yumuşayan aynı parçalar (yoksa `segments` kullanılır)
    #[serde(default)]
    segments_r: Vec<Part>,
    #[serde(default)]
    fade: f32,
    /// Yanıp sönen ışık katmanının grup sayısı ve parça atlasının genişliği
    #[serde(default)]
    lights: u32,
    #[serde(default)]
    lights_w: f32,
    /// Kendi düzleminde dönen gök cisimleri (period 0: önde sabit duran katman)
    #[serde(default)]
    spin: Vec<Spin>,
}

#[derive(Deserialize, Clone, Debug)]
struct Spin {
    seg: usize,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    /// Katmanın parça içindeki yeri ve dönme merkezi (parça pikseli)
    ox: f32,
    oy: f32,
    cx: f32,
    cy: f32,
    ratio: f32,
    tilt: f32,
    period: f32,
    /// Kareli dönüş (küre): kare sayısı, atlastaki sütun sayısı, kare boyu ve döngü açısı
    #[serde(default)]
    frames: u32,
    #[serde(default)]
    cols: u32,
    #[serde(default)]
    fw: f32,
    #[serde(default)]
    fh: f32,
    #[serde(default)]
    span: f32,
}

/// 2x3 dönüşümler (D2D satır-vektör düzeni): önce a, sonra b
fn mat_mul(a: [f32; 6], b: [f32; 6]) -> [f32; 6] {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

fn mat_rot(r: f32) -> [f32; 6] {
    let (s, c) = r.sin_cos();
    [c, s, -s, c, 0.0, 0.0]
}

/// Elips düzleminde döndürme: (cx, cy) merkezli, basıklığı `ratio`, eğimi `tilt` olan diskte `a` radyan
fn mat_disk(cx: f32, cy: f32, ratio: f32, tilt: f32, a: f32) -> [f32; 6] {
    let mut m = [1.0, 0.0, 0.0, 1.0, -cx, -cy];
    m = mat_mul(m, mat_rot(-tilt));
    m = mat_mul(m, [1.0, 0.0, 0.0, 1.0 / ratio.max(0.01), 0.0, 0.0]);
    m = mat_mul(m, mat_rot(a));
    m = mat_mul(m, [1.0, 0.0, 0.0, ratio, 0.0, 0.0]);
    m = mat_mul(m, mat_rot(tilt));
    mat_mul(m, [1.0, 0.0, 0.0, 1.0, cx, cy])
}

#[derive(Deserialize, Clone, Copy, Debug)]
struct Anim {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    frames: u32,
}

#[derive(Deserialize, Clone, Debug)]
struct ActorMeta {
    /// Atlas pikselinin DIP karşılığı: 1/scale (46 DIP yüksekliğindeki manzarada)
    scale: f32,
    anims: HashMap<String, Anim>,
}

/// (ana gündüz, ana gece, parçalar gündüz, parçalar gece, süsler, json)
/// "tile" için ana = şerit; "segments" için ana = zemin bandı, parçalar = benzersiz parçalar atlası.
type Files = (&'static [u8], Option<&'static [u8]>, Option<&'static [u8]>, Option<&'static [u8]>, &'static [u8], &'static str);

macro_rules! asset {
    ($n:literal, $f:literal) => {
        include_bytes!(concat!("../assets/scenes/", $n, "/", $f)).as_slice()
    };
}

macro_rules! json {
    ($n:literal) => {
        include_str!(concat!("../assets/scenes/", $n, "/scene.json"))
    };
}

fn files(name: &str) -> Option<Files> {
    Some(match name {
        "stadium" => (asset!("stadium", "day.png"), Some(asset!("stadium", "night.png")), None, None, asset!("stadium", "parts.png"), json!("stadium")),
        "mountains" => (
            asset!("mountains", "ground_day.png"),
            Some(asset!("mountains", "ground_night.png")),
            Some(asset!("mountains", "segs_day.png")),
            Some(asset!("mountains", "segs_night.png")),
            asset!("mountains", "parts.png"),
            json!("mountains"),
        ),
        "istanbul" => (
            asset!("istanbul", "ground_day.png"),
            Some(asset!("istanbul", "ground_night.png")),
            Some(asset!("istanbul", "segs_day.png")),
            Some(asset!("istanbul", "segs_night.png")),
            asset!("istanbul", "parts.png"),
            json!("istanbul"),
        ),
        "antalya" => (
            asset!("antalya", "ground_day.png"),
            Some(asset!("antalya", "ground_night.png")),
            Some(asset!("antalya", "segs_day.png")),
            Some(asset!("antalya", "segs_night.png")),
            asset!("antalya", "parts.png"),
            json!("antalya"),
        ),
        "winter_cozy" => (asset!("winter_cozy", "ground_day.png"), None, Some(asset!("winter_cozy", "segs_day.png")), None, asset!("winter_cozy", "parts.png"), json!("winter_cozy")),
        "moon" => (asset!("moon", "ground_day.png"), None, Some(asset!("moon", "segs_day.png")), None, asset!("moon", "parts.png"), json!("moon")),
        "space" => (asset!("space", "ground_day.png"), None, Some(asset!("space", "segs_day.png")), None, asset!("space", "parts.png"), json!("space")),
        "galaxy" => (asset!("galaxy", "ground_day.png"), None, Some(asset!("galaxy", "segs_day.png")), None, asset!("galaxy", "parts.png"), json!("galaxy")),
        "developer" => (asset!("developer", "ground_day.png"), None, Some(asset!("developer", "segs_day.png")), None, asset!("developer", "parts.png"), json!("developer")),
        "construction" => (
            asset!("construction", "ground_day.png"),
            None,
            Some(asset!("construction", "segs_day.png")),
            None,
            asset!("construction", "parts.png"),
            json!("construction"),
        ),
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum ShowKind {
    Space,
    Football,
    /// Sürekli gelip giden ortam karakterleri
    Ambient(Theme),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Theme {
    Galaxy,
    Developer,
    Construction,
}

/// Ortam karakterinin davranışı
// Stay ve Launch: yerine sabitlenen makineler gelince yeniden kullanılacak
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Debug)]
enum How {
    /// Zeminde bir uçtan öbür uca yürür / sürer
    Walk,
    /// Gökyüzünde geçer; değer: üstten yükseklik oranı
    Fly(f32),
    /// Zeminde bir yerde durup çalışır (saniye)
    Stay(f32),
    /// Gökyüzünde bir yerde belirir (üstten oran, saniye)
    Sky(f32, f32),
    /// Kalkış: kareler oynar, sonra yukarı uçup gider
    Launch,
}

struct Cast {
    anim: &'static str,
    how: How,
    /// Boyu, manzara yüksekliğine oranla
    h: f32,
    /// DIP/sn
    speed: f32,
    /// Kaynak görselde sola bakıyor
    left: bool,
    /// Seçilme ağırlığı
    weight: u32,
    /// Kareler bir kez oynar, son karede kalır
    once: bool,
    /// Kalıcı: her alanda sürekli çalışan biri bulunur (kepçe, vinç, yazılımcı…)
    resident: bool,
    /// Arkasından toz kalkar
    dust: bool,
    /// Yürüyenlerde: kareler bir tur dönerken alınan yol, kare genişliğine oranla. Kare, alınan
    /// yola göre seçilir; böylece ayaklar yerde kaymaz, hızlı hızlı oynamaz.
    stride: f32,
}

const fn cast(anim: &'static str, how: How, h: f32, speed: f32, left: bool, weight: u32) -> Cast {
    Cast { anim, how, h, speed, left, weight, once: false, resident: false, dust: false, stride: 0.0 }
}

const fn walker(anim: &'static str, h: f32, speed: f32, stride: f32, weight: u32) -> Cast {
    Cast { anim, how: How::Walk, h, speed, left: false, weight, once: false, resident: false, dust: false, stride }
}

const fn vehicle(anim: &'static str, h: f32, speed: f32, stride: f32, weight: u32) -> Cast {
    Cast { anim, how: How::Walk, h, speed, left: false, weight, once: false, resident: false, dust: true, stride }
}

// Galakside gökyüzü kendisi canlı: galaksi, nebula ve kara deliğin diski döner (Spin), yıldız
// kaymaları çapraz düşer, gemiler hiper uzaydan çıkıp süzülür ve yeniden atlar. Balinalar geçer.
const GALAXY: [Cast; 1] = [cast("whale", How::Fly(0.12), 0.34, 12.0, true, 1)];

/// Hiper uzaydan gelen gemiler: (atlas adı, boy oranı, DIP/sn)
const SHIPS: [(&str, f32, f32); 3] = [("cruiser", 0.50, 4.0), ("frigate", 0.28, 7.0), ("shuttle", 0.20, 11.0)];

/// Hiper uzaydan gelip giden gemi
struct Ship {
    kind: usize,
    span: (f32, f32),
    /// Varış noktasında gövdenin ortası
    x: f32,
    /// Üstten oran (gövdenin altı)
    y: f32,
    dir: f32,
    t0: f32,
    /// Süzülme süresi
    stay: f32,
}

const ARRIVE: f32 = 0.55;
const CHARGE: f32 = 0.9;
const JUMP: f32 = 0.45;

// Yoldan geçenler. Sahnenin kendi makineleri ve çalışanları aşağıdaki SPOTS tablolarında:
// panoramanın ilgili parçasında (çukurun başı, iskeletin yanı, asfalt yol, ofis masaları…) dururlar.
const DEVELOPER: [Cast; 3] = [
    walker("bug", 0.28, 10.0, 0.8, 2),
    walker("robot", 0.52, 15.0, 1.2, 3),
    cast("drone", How::Fly(0.06), 0.30, 22.0, false, 2),
];

const CONSTRUCTION: [Cast; 5] = [
    walker("walk", 0.40, 15.0, 1.3, 4),
    walker("plank", 0.40, 13.0, 1.3, 2),
    Cast { dust: true, ..walker("wheelbarrow", 0.42, 12.0, 1.3, 3) },
    vehicle("dump_truck", 0.52, 34.0, 1.0, 2),
    vehicle("mixer", 0.52, 26.0, 1.0, 2),
];

/// Yerine sabitli bir karakterin kare akışı
#[derive(Clone, Copy)]
enum Play {
    /// Sürekli döngü (kare/sn)
    Loop(f32),
    /// İleri, bekle, geri, bekle (kare/sn, bekleme sn)
    PingPong(f32, f32),
    /// İlk karede bekle, bir kez oynat; true ise sonda kaybolup yeniden belirir
    Cycle(f32, f32, bool),
}

/// Yerine sabitli karakterin yeri: parçanın içinde u (0..1) ya da iki nokta arasında gidip gelme
#[derive(Clone, Copy)]
enum Path {
    At(f32),
    /// u0, u1, DIP/sn, adım uzunluğu (boya oranla)
    Patrol(f32, f32, f32, f32),
}

/// Panorama parçasına sabitli karakter. `seg`: parçanın sırası (kaynak görseldeki satır),
/// `v`: ayaklarının parçanın üstünden oranı, `h`: boyu (manzara yüksekliğine oranla).
struct Spot {
    seg: usize,
    path: Path,
    v: f32,
    anim: &'static str,
    h: f32,
    play: Play,
    flip: bool,
}

const fn spot(seg: usize, u: f32, v: f32, anim: &'static str, h: f32, play: Play) -> Spot {
    Spot { seg, path: Path::At(u), v, anim, h, play, flip: false }
}

const CONSTRUCTION_SPOTS: [Spot; 14] = [
    // 0: temel çukuru
    spot(0, 0.20, 0.90, "excavator", 0.54, Play::Loop(4.0)),
    spot(0, 0.47, 0.86, "shovel", 0.38, Play::Loop(6.0)),
    spot(0, 0.88, 0.90, "blueprint", 0.40, Play::PingPong(3.0, 1.5)),
    // 1: çelik iskelet
    spot(1, 0.30, 0.90, "crane", 0.96, Play::Loop(3.0)),
    Spot { seg: 1, path: Path::Patrol(0.76, 0.95, 12.0, 1.3), v: 0.90, anim: "plank", h: 0.40, play: Play::Loop(0.0), flip: false },
    // 2: tuğla bina
    spot(2, 0.21, 0.90, "bricks", 0.40, Play::Loop(5.0)),
    spot(2, 0.80, 0.90, "shovel", 0.38, Play::Loop(6.0)),
    spot(2, 0.06, 0.90, "sign", 0.42, Play::PingPong(2.0, 4.0)),
    // 3: yol: silindir taze asfaltta gidip gelir, serici asfaltın ucunda ilerler
    Spot { seg: 3, path: Path::Patrol(0.10, 0.42, 9.0, 1.0), v: 0.90, anim: "roller", h: 0.48, play: Play::Loop(0.0), flip: false },
    Spot { seg: 3, path: Path::Patrol(0.47, 0.60, 4.0, 1.0), v: 0.90, anim: "paver", h: 0.52, play: Play::Loop(0.0), flip: false },
    spot(3, 0.70, 0.90, "tipper", 0.50, Play::Cycle(4.0, 5.0, false)),
    spot(3, 0.86, 0.90, "sign", 0.42, Play::PingPong(2.0, 5.0)),
    // 4: beton döküm
    spot(4, 0.25, 0.90, "pump", 0.54, Play::PingPong(3.0, 4.0)),
    spot(4, 0.56, 0.86, "shovel", 0.38, Play::Loop(6.0)),
];

const DEVELOPER_SPOTS: [Spot; 4] = [
    // 1: ofis
    spot(1, 0.15, 0.85, "desk_a", 0.55, Play::Loop(4.0)),
    spot(1, 0.34, 0.85, "desk_b", 0.55, Play::Loop(3.0)),
    spot(1, 0.855, 0.85, "board", 0.60, Play::Loop(2.5)),
    // 3: fırlatma rampası
    spot(3, 0.505, 0.82, "launch", 0.75, Play::Cycle(5.0, 16.0, true)),
];

/// Panodaki boş terminal penceresine akan kod: (parça, hedef u0 v0 u1 v1, kaynak kare içi kırpım)
struct Screen {
    seg: usize,
    dst: [f32; 4],
    crop: [f32; 4],
    anim: &'static str,
    play: Play,
}

const DEVELOPER_SCREENS: [Screen; 1] = [Screen { seg: 4, dst: [0.334, 0.20, 0.670, 0.74], crop: [0.08, 0.26, 0.92, 0.90], anim: "term", play: Play::Cycle(2.0, 1.5, false) }];

fn spots_of(t: Theme) -> (&'static [Spot], &'static [Screen]) {
    match t {
        Theme::Galaxy => (&[], &[]),
        Theme::Developer => (&DEVELOPER_SPOTS, &DEVELOPER_SCREENS),
        Theme::Construction => (&CONSTRUCTION_SPOTS, &[]),
    }
}

/// (kare, saydamlık)
fn play_frame(play: Play, t: f32, n: u32) -> (u32, f32) {
    let n = n.max(1);
    let last = (n - 1) as f32;
    match play {
        Play::Loop(fps) => ((t.max(0.0) * fps) as u32 % n, 1.0),
        Play::PingPong(fps, hold) => {
            let run = last / fps.max(0.1);
            let p = t.max(0.0) % (2.0 * run + 2.0 * hold);
            let f = if p < run {
                p * fps
            } else if p < run + hold {
                last
            } else if p < 2.0 * run + hold {
                last - (p - run - hold) * fps
            } else {
                0.0
            };
            ((f.round() as u32).min(n - 1), 1.0)
        }
        Play::Cycle(fps, hold, fade) => {
            let run = n as f32 / fps.max(0.1);
            let out = if fade { 1.2 } else { 0.0 };
            let p = t.max(0.0) % (hold + run + out);
            if p < hold {
                (0, if fade { (p / 0.8).min(1.0) } else { 1.0 })
            } else if p < hold + run {
                ((((p - hold) * fps) as u32).min(n - 1), 1.0)
            } else {
                (n - 1, 1.0 - (p - hold - run) / out.max(0.01))
            }
        }
    }
}

fn cast_of(t: Theme) -> &'static [Cast] {
    match t {
        Theme::Galaxy => &GALAXY,
        Theme::Developer => &DEVELOPER,
        Theme::Construction => &CONSTRUCTION,
    }
}

/// Sahnedeki bir ortam karakteri
struct Amb {
    cast: usize,
    x: f32,
    w: f32,
    dir: f32,
    t0: f32,
    span: (f32, f32),
    /// Kalkışta yükselme (DIP)
    rise: f32,
    /// Çıktığı yer: yürüyüş karesi alınan yola göre
    x_start: f32,
}

fn show_of(name: &str) -> Option<(ShowKind, &'static [u8], &'static str)> {
    match name {
        "moon" | "space" => Some((ShowKind::Space, include_bytes!("../assets/actors/space_fighter.png"), include_str!("../assets/actors/space_fighter.json"))),
        "stadium" => Some((ShowKind::Football, include_bytes!("../assets/actors/football.png"), include_str!("../assets/actors/football.json"))),
        "galaxy" => Some((ShowKind::Ambient(Theme::Galaxy), include_bytes!("../assets/actors/galaxy.png"), include_str!("../assets/actors/galaxy.json"))),
        "developer" => Some((ShowKind::Ambient(Theme::Developer), include_bytes!("../assets/actors/developer.png"), include_str!("../assets/actors/developer.json"))),
        "construction" => Some((ShowKind::Ambient(Theme::Construction), include_bytes!("../assets/actors/construction.png"), include_str!("../assets/actors/construction.json"))),
        _ => None,
    }
}

pub struct SceneArt {
    main: ID2D1Bitmap,
    main_night: Option<ID2D1Bitmap>,
    segs: Option<ID2D1Bitmap>,
    segs_night: Option<ID2D1Bitmap>,
    parts: Option<ID2D1Bitmap>,
    meta: Meta,
    actors: Option<(ShowKind, ID2D1Bitmap, ActorMeta)>,
    lights: Option<ID2D1Bitmap>,
    spin: Option<ID2D1Bitmap>,
    /// Benzersiz parçaların diziliş sırası: çubuğa en yakın yerlere en canlı parçalar gelsin
    order: &'static [usize],
}

/// Yanıp sönen ışıklar (ledler, ekranlar, yıldızlar): parça atlasıyla aynı düzende
fn lights_file(name: &str) -> Option<&'static [u8]> {
    Some(match name {
        "developer" => asset!("developer", "lights.png"),
        _ => return None,
    })
}

/// Dönen gök cisimleri katmanı
fn spin_file(name: &str) -> Option<&'static [u8]> {
    Some(match name {
        "galaxy" => asset!("galaxy", "spin.png"),
        _ => return None,
    })
}

impl SceneArt {
    pub fn load(s: &Surface, name: &str) -> Option<SceneArt> {
        let (main, main_night, segs, segs_night, parts, json) = files(name)?;
        let actors = show_of(name).and_then(|(k, png, json)| Some((k, s.bitmap_from_bytes(png, 4096)?, serde_json::from_str(json).ok()?)));
        let bmp = |b: Option<&[u8]>| b.and_then(|b| s.bitmap_from_bytes(b, 4096));
        Some(SceneArt {
            main: s.bitmap_from_bytes(main, 4096)?,
            main_night: bmp(main_night),
            segs: bmp(segs),
            segs_night: bmp(segs_night),
            parts: s.bitmap_from_bytes(parts, 4096),
            meta: serde_json::from_str(json).ok()?,
            actors,
            lights: bmp(lights_file(name)),
            spin: bmp(spin_file(name)),
            order: match name {
                // ofis, terminal, fırlatma rampası, veri merkezi, sunucu şehri
                "developer" => &[1, 4, 3, 2, 0],
                _ => &[],
            },
        })
    }
}

struct Rng(u32);

impl Rng {
    fn next(&mut self, m: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 % m.max(1)
    }
    fn f(&mut self) -> f32 {
        self.next(10_000) as f32 / 10_000.0
    }
}

/// Görseli [x0, x1] aralığına döşer; kopyalar dönüşümlü aynalanır (birleşimler kusursuz kalır).
fn tile(s: &Surface, bmp: &ID2D1Bitmap, sw: f32, sh: f32, x0: f32, x1: f32, y: f32, k: f32, seed: f32) {
    let tw = sw * k;
    if tw < 1.0 || x1 <= x0 {
        return;
    }
    s.push_clip(Rect::new(x0, y - 1.0, x1 - x0, sh * k + 2.0));
    let phase = (x0 + seed).rem_euclid(2.0 * tw).floor();
    let mut cx = x0 - phase;
    let mut i = 0;
    while cx < x1 {
        s.sprite(bmp, Rect::new(0.0, 0.0, sw, sh), Rect::new(cx, y, tw + 0.5, sh * k), i % 2 == 1, 1.0);
        cx += tw;
        i += 1;
    }
    s.pop_clip();
}

/// Panellerin arasında ve yanlarında kalan, en az `min` genişliğindeki alanlar. Alanlar panele
/// bitişiktir; arada boşluk bırakılmaz.
pub fn free_spans(panels: &[Rect], w: f32, min: f32) -> Vec<(f32, f32)> {
    let mut sorted: Vec<Rect> = panels.to_vec();
    sorted.sort_by(|a, b| a.x.total_cmp(&b.x));
    let mut spans = Vec::new();
    let mut x = 0.0;
    for p in &sorted {
        spans.push((x, p.x));
        x = p.x + p.w;
    }
    spans.push((x, w));
    spans.retain(|&(a, b)| b - a >= min);
    spans
}

/// `bleed`: manzaranın panelin yuvarlak köşelerinin arkasına uzandığı pay. Panelin kendisi
/// çağıran tarafından maskelenir (`Surface::push_exclude`).
pub fn draw_scene(s: &Surface, art: &SceneArt, show: &mut Show, panels: &[Rect], bleed: f32, w: f32, h: f32, ctx: &Ctx, seed: i32) -> Option<f32> {
    let m = &art.meta;
    let night = m.night && !(6..20).contains(&ctx.now.hour);
    // Manzara çubuğun üst hizasından başlar, hiçbir zaman onu aşmaz
    let top = panels.iter().map(|p| p.y).fold(h, f32::min).clamp(0.0, h - 20.0);
    let sh = h - top;
    let k = sh / m.h;
    let walk_y = top + sh * m.walk;
    let segmented = m.mode != "tile";

    // Modüler panellerin arası (6) hariç dar alanlar da dolar
    let spans = free_spans(panels, w, 12.0);
    if spans.is_empty() {
        show.spans.clear();
        return None;
    }

    let main = if night { art.main_night.as_ref().unwrap_or(&art.main) } else { &art.main };
    let segs = if night { art.segs_night.as_ref().or(art.segs.as_ref()) } else { art.segs.as_ref() };

    // 1) Zemin (ya da döşenen şerit)
    let mut inner = Vec::new();
    for &(a, b) in &spans {
        let x0 = if a > 1.0 { a - bleed } else { a };
        let x1 = if b < w - 1.0 { b + bleed } else { b };
        inner.push((x0, x1));
        match (segmented, m.ground) {
            (true, Some(g)) => tile(s, main, g.w, g.h, x0, x1, h - g.h * k, k, seed as f32),
            _ => tile(s, main, m.w, m.h, x0, x1, top, k, seed as f32),
        }
    }

    // 2) Benzersiz parçalar: her biri bir kez, çubuğa bitişik başlayıp dışa doğru; sağ ve sol
    //    taraflara dönüşümlü dağıtılır, böylece iki yanda farklı manzara görünür
    let mut covered: Vec<Option<(f32, f32)>> = vec![None; spans.len()];
    show.placed.clear();
    if let (true, Some(bmp)) = (segmented, segs) {
        // (alan, imleç, yön): çubuğun sağındaki alan sağa, solundaki sola büyür
        let mut cursors: Vec<(usize, f32, f32)> = Vec::new();
        for (i, &(x0, x1)) in inner.iter().enumerate() {
            let (a, b) = spans[i];
            if a > 1.0 {
                cursors.push((i, x0, 1.0));
            } else if b < w - 1.0 {
                cursors.push((i, x1, -1.0));
            } else {
                cursors.push((i, (x0 + x1) / 2.0, 1.0));
            }
        }
        // Önce çubuğun sağı, sonra solu
        cursors.sort_by(|p, q| q.2.total_cmp(&p.2).then(p.0.cmp(&q.0)));
        // 3 fazlası: ölçeklenince yumuşayan kenarlar yüzünden parçaların arasında ince çizgi kalmasın
        let fade = m.fade * k + 3.0;
        let one_sided = m.segments_r.len() == m.segments.len();
        let mut ci = 0;
        let order: Vec<usize> = if art.order.len() == m.segments.len() { art.order.to_vec() } else { (0..m.segments.len()).collect() };
        for n in order {
            let seg_l = &m.segments[n];
            // Sıradaki, henüz dolmamış taraf (imleç alanın sonuna ulaşmadıysa). Son parça ekran
            // kenarına taşabilir; alan sınırında kırpılır, böylece boşluk kalmaz.
            let open = |c: &(usize, f32, f32)| {
                let (x0, x1) = inner[c.0];
                if c.2 > 0.0 {
                    c.1 < x1 - 1.0
                } else {
                    c.1 > x0 + 1.0
                }
            };
            let Some(slot) = (0..cursors.len()).map(|j| (ci + j) % cursors.len()).find(|&j| open(&cursors[j])) else { break };
            ci = slot + 1;
            let (si, cur, dir) = cursors[slot];
            let (x0, x1) = inner[si];
            // Sağa dizilen parça sol kenarından, sola dizilen sağ kenarından yumuşar (önceki parçanın
            // opak kenarının üstüne biner)
            let seg = if dir < 0.0 && one_sided { &m.segments_r[n] } else { seg_l };
            let sw = seg.w * k;
            // İlk parçanın yumuşak kenarı panelin arkasında kalır
            let x = if dir > 0.0 { cur - fade } else { cur - sw + fade };
            s.push_clip(Rect::new(x0, top - 1.0, x1 - x0, sh + 2.0));
            s.sprite(bmp, Rect::new(seg.x, seg.y, seg.w, seg.h), Rect::new(x, top, sw, sh), false, 1.0);
            // Dönen gök cisimleri (galaksi, nebula, kara deliğin diski); önde sabit küre en üstte
            if let Some(sb) = &art.spin {
                for sp in m.spin.iter().filter(|sp| sp.seg == n) {
                    if sp.frames > 0 && sp.cols > 0 {
                        // Küre: hazır kareler arasında yumuşak geçiş
                        let pos = show.t / sp.period * 360.0 / (sp.span / sp.frames as f32);
                        let i = (pos.floor() as i64).rem_euclid(sp.frames as i64) as u32;
                        let j = (i + 1) % sp.frames;
                        let at = |f: u32| Rect::new(sp.x + (f % sp.cols) as f32 * sp.fw, sp.y + (f / sp.cols) as f32 * sp.fh, sp.fw, sp.fh);
                        let dst = Rect::new(x + sp.ox * k, top + sp.oy * k, sp.fw * k, sp.fh * k);
                        s.sprite(sb, at(i), dst, false, 1.0);
                        s.sprite(sb, at(j), dst, false, pos.fract());
                        continue;
                    }
                    let dst = Rect::new(x + sp.ox * k, top + sp.oy * k, sp.w * k, sp.h * k);
                    let src = Rect::new(sp.x, sp.y, sp.w, sp.h);
                    if sp.period > 0.0 {
                        // Basık diskte tam tur, içeriği 90°'de sündürürdü. Bunun yerine yarım faz
                        // kaymalı iki kopya ±WINDOW/2 arasında aynı yönde döner ve dönüşümlü belirip
                        // kaybolur: göz sürekli bir dönüş görür, hiçbir an çok sünmez.
                        const WINDOW: f32 = 0.5;
                        let turns = show.t / sp.period * std::f32::consts::TAU / WINDOW;
                        let (cx, cy, tilt) = (x + sp.cx * k, top + sp.cy * k, sp.tilt.to_radians());
                        let p1 = turns.fract();
                        let p2 = (turns + 0.5).fract();
                        let w2 = 1.0 - (2.0 * p2 - 1.0).abs();
                        s.sprite_xf(sb, src, dst, mat_disk(cx, cy, sp.ratio, tilt, -(p1 - 0.5) * WINDOW), 1.0);
                        s.sprite_xf(sb, src, dst, mat_disk(cx, cy, sp.ratio, tilt, -(p2 - 0.5) * WINDOW), w2);
                    } else {
                        s.sprite(sb, src, dst, false, 1.0);
                    }
                }
            }
            // Işıklar: her grup kendi temposunda söner ve yanar
            if let (Some(lb), true) = (&art.lights, show.enabled) {
                for g in 0..m.lights {
                    let gf = g as f32;
                    let v = 0.5 + 0.5 * (show.t * (1.3 + 0.55 * gf) + gf * 2.1).sin();
                    let op = (v * v * v) * 0.95;
                    if op > 0.02 {
                        let src = Rect::new(seg.x + gf * m.lights_w, seg.y, seg.w, seg.h);
                        s.sprite(lb, src, Rect::new(x, top, sw, sh), false, op);
                    }
                }
            }
            s.pop_clip();
            show.placed.push((n, x, sw, x0, x1));
            cursors[slot].1 = if dir > 0.0 { x + sw } else { x };
            covered[si] = Some(match covered[si] {
                Some((c0, c1)) => (c0.min(x), c1.max(x + sw)),
                None => (x, x + sw),
            });
        }
    }

    // 3) Kaleler ve süsler
    let Some(parts) = &art.parts else { return Some(walk_y) };
    for (si, &(a, b)) in spans.iter().enumerate() {
        let (x0, x1) = (a, b);
        let pk = k * 0.8;
        let mut lo = x0 + 16.0;
        let mut hi = x1 - 24.0;
        if let (Some(gl), Some(gr)) = (m.extra.get("goall"), m.extra.get("goalr")) {
            let (gw, gh) = (gl.w * pk, gl.h * pk);
            if x1 - x0 < 4.0 * gw {
                continue; // iki kale sığmaz
            }
            s.sprite(parts, Rect::new(gl.x, gl.y, gl.w, gl.h), Rect::new(x0 + 4.0, walk_y + 2.0 - gh, gw, gh), false, 1.0);
            s.sprite(parts, Rect::new(gr.x, gr.y, gr.w, gr.h), Rect::new(x1 - 4.0 - gr.w * pk, walk_y + 2.0 - gr.h * pk, gr.w * pk, gr.h * pk), false, 1.0);
            lo = x0 + gw + 30.0;
            hi = x1 - gr.w * pk - 30.0;
            show.goal = (gw, gh);
        }
        // Süsler benzersiz parçaların üstüne binmesin
        if let Some((c0, c1)) = covered[si] {
            if c0 - lo > hi - c1 {
                hi = hi.min(c0 - 10.0);
            } else {
                lo = lo.max(c1 + 10.0);
            }
        }
        if m.props.is_empty() || hi - lo < 30.0 {
            continue;
        }
        let mut rng = Rng((seed as u32 ^ (si as u32 + 1).wrapping_mul(2654435761)) | 1);
        let mut px = lo + rng.next(50) as f32;
        while px < hi {
            let p = &m.props[rng.next(m.props.len() as u32) as usize];
            // Zemin bandının üstü saydam: orada uçan süs havada asılı kalırdı
            if p.fly && segmented {
                px += 40.0;
                continue;
            }
            let (pw, ph) = (p.w * pk, p.h * pk);
            if px + pw > hi {
                break;
            }
            let y = if p.fly { top + sh * (0.05 + 0.15 * rng.f()) } else { walk_y + 2.0 - ph };
            s.sprite(parts, Rect::new(p.x, p.y, p.w, p.h), Rect::new(px, y, pw, ph), rng.next(2) == 0 && p.fly, 1.0);
            px += pw + 90.0 + rng.next(180) as f32;
        }
    }

    if let Some((ShowKind::Ambient(theme), bmp, am)) = &art.actors {
        show.kind = Some(ShowKind::Ambient(*theme));
        show.spans = spans;
        show.tick_ambient(*theme, am, sh);
        show.draw_ambient(s, bmp, am, *theme, top, sh, walk_y, h);
    } else if let Some((kind, bmp, am)) = &art.actors {
        show.kind = Some(*kind);
        show.spans = spans;
        let ka = sh / 46.0 / am.scale;
        show.advance(ka);
        show.draw(s, bmp, am, h, walk_y, ka);
    }
    Some(walk_y)
}

// ---------------------------------------------------------------------------------------- sahne

#[derive(Clone)]
struct Actor {
    x: f32,
    dir: f32,
    anim: &'static str,
    t0: f32,
    /// Uzaylı türü: 0 yürüyen, 1 uçan daire, 2 sürüngen; futbol: rol
    kind: u8,
    dead: Option<f32>,
    team_blue: bool,
}

impl Actor {
    fn new(x: f32, dir: f32, anim: &'static str, t: f32) -> Actor {
        Actor { x, dir, anim, t0: t, kind: 0, dead: None, team_blue: false }
    }
    fn set(&mut self, anim: &'static str, t: f32) {
        if self.anim != anim {
            self.anim = anim;
            self.t0 = t;
        }
    }
}

struct Fx {
    x: f32,
    y: f32,
    anim: &'static str,
    t0: f32,
}

pub struct Show {
    pub enabled: bool,
    kind: Option<ShowKind>,
    spans: Vec<(f32, f32)>,
    active: bool,
    span: (f32, f32),
    t: f32,
    last: Instant,
    wait_until: Instant,
    rng: Rng,
    phase: u8,
    phase_t: f32,
    hero: Actor,
    foes: Vec<Actor>,
    bolts: Vec<(f32, f32)>,
    fx: Vec<Fx>,
    spawn_left: u32,
    next_spawn: f32,
    cooldown: f32,
    // Futbol
    keeper: Actor,
    ball_x: f32,
    ball_vx: f32,
    ball_air: Option<(f32, f32)>,
    ball_dist: f32,
    goal: (f32, f32),
    // Ortam
    amb: Vec<Amb>,
    amb_next: f32,
    /// Açılışta sahne bir kerede dolduruldu mu
    amb_filled: bool,
    /// Bu karede çizilen benzersiz parçalar: (sıra, x, genişlik, alan x0, alan x1)
    placed: Vec<(usize, f32, f32, f32, f32)>,
    ship: Option<Ship>,
    ship_next: f32,
}

const FPS: f32 = 10.0;

impl Show {
    pub fn new(enabled: bool, seed: u32) -> Show {
        let now = Instant::now();
        Show {
            enabled,
            kind: None,
            spans: Vec::new(),
            active: false,
            span: (0.0, 0.0),
            t: 0.0,
            last: now,
            wait_until: now + Duration::from_secs(6),
            rng: Rng(seed | 1),
            phase: 0,
            phase_t: 0.0,
            hero: Actor::new(0.0, 1.0, "idle", 0.0),
            foes: Vec::new(),
            bolts: Vec::new(),
            fx: Vec::new(),
            spawn_left: 0,
            next_spawn: 0.0,
            cooldown: 0.0,
            keeper: Actor::new(0.0, -1.0, "gk_idle", 0.0),
            ball_x: 0.0,
            ball_vx: 0.0,
            ball_air: None,
            ball_dist: 0.0,
            goal: (40.0, 30.0),
            amb: Vec::new(),
            amb_next: 0.8,
            amb_filled: false,
            placed: Vec::new(),
            ship: None,
            ship_next: 4.0,
        }
    }

    /// Bir sonraki karede ne zaman çizilmeli (ms); sahne yoksa None.
    pub fn timer_ms(&self) -> Option<u32> {
        if !self.enabled || self.kind.is_none() || self.spans.is_empty() {
            return None;
        }
        if self.active {
            return Some(50);
        }
        if matches!(self.kind, Some(ShowKind::Ambient(_))) {
            return Some(100);
        }
        Some((self.wait_until.saturating_duration_since(Instant::now()).as_millis() as u32).clamp(50, 30_000))
    }

    fn end(&mut self) {
        self.active = false;
        self.foes.clear();
        self.bolts.clear();
        self.fx.clear();
        self.wait_until = Instant::now() + Duration::from_secs(25 + self.rng.next(45) as u64);
    }

    fn advance(&mut self, ka: f32) {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.25);
        self.last = now;
        if !self.enabled {
            self.active = false;
            return;
        }
        if !self.active {
            if now < self.wait_until {
                return;
            }
            let Some(&span) = self.spans.iter().filter(|(a, b)| b - a >= 240.0).max_by(|x, y| (x.1 - x.0).total_cmp(&(y.1 - y.0))) else {
                self.wait_until = now + Duration::from_secs(10);
                return;
            };
            self.span = span;
            self.start(ka);
            return;
        }
        self.t += dt;
        match self.kind {
            Some(ShowKind::Space) => self.tick_space(dt, ka),
            Some(ShowKind::Football) => self.tick_football(dt, ka),
            Some(ShowKind::Ambient(_)) | None => self.end(),
        }
    }

    fn start(&mut self, ka: f32) {
        self.active = true;
        self.t = 0.0;
        self.phase = 0;
        self.phase_t = 0.0;
        self.foes.clear();
        self.bolts.clear();
        self.fx.clear();
        let (a, b) = self.span;
        let dir = if self.rng.next(2) == 0 { 1.0 } else { -1.0 };
        let start = if dir > 0.0 { a - 20.0 } else { b + 20.0 };
        self.hero = Actor::new(start, dir, if self.kind == Some(ShowKind::Football) { "red_run" } else { "walk" }, 0.0);
        if self.kind == Some(ShowKind::Football) {
            let blue = self.rng.next(2) == 0;
            self.hero.team_blue = blue;
            self.hero.anim = if blue { "blue_run" } else { "red_run" };
            let mut def = Actor::new(if dir > 0.0 { b - self.goal.0 - 40.0 } else { a + self.goal.0 + 40.0 }, -dir, if blue { "red_run" } else { "blue_run" }, 0.0);
            def.team_blue = !blue;
            def.kind = 1;
            self.foes = vec![def];
            let gx = if dir > 0.0 { b - 4.0 - self.goal.0 * 0.55 } else { a + 4.0 + self.goal.0 * 0.55 };
            self.keeper = Actor::new(gx, -dir, "gk_idle", 0.0);
            self.ball_x = start + dir * 12.0 * ka * 3.0;
            self.ball_vx = 0.0;
            self.ball_air = None;
            self.ball_dist = 0.0;
        }
    }

    // ------------------------------------------------------------------ uzay
    fn tick_space(&mut self, dt: f32, ka: f32) {
        let (a, b) = self.span;
        let len = b - a;
        let t = self.t;
        let sp = 38.0;
        match self.phase {
            // Savaşçı yürüyerek gelir
            0 => {
                let target = if self.hero.dir > 0.0 { a + len * 0.3 } else { b - len * 0.3 };
                self.hero.x += self.hero.dir * sp * dt;
                if (self.hero.dir > 0.0 && self.hero.x >= target) || (self.hero.dir < 0.0 && self.hero.x <= target) {
                    self.phase = 1;
                    self.hero.set("idle", t);
                    self.spawn_left = 3 + self.rng.next(3);
                    self.next_spawn = t + 0.5;
                }
            }
            // Uzaylılar karşıdan gelir, savaşçı ateş eder
            1 => {
                if self.spawn_left > 0 && t >= self.next_spawn {
                    self.spawn_left -= 1;
                    self.next_spawn = t + 1.1 + self.rng.f() * 0.9;
                    let mut f = Actor::new(if self.hero.dir > 0.0 { b + 18.0 } else { a - 18.0 }, -self.hero.dir, "a_walk", t);
                    f.kind = self.rng.next(3) as u8;
                    f.anim = ["a_walk", "b_fly", "c_walk"][f.kind as usize];
                    self.foes.push(f);
                }
                for f in self.foes.iter_mut().filter(|f| f.dead.is_none()) {
                    let v = [24.0, 34.0, 18.0][f.kind as usize];
                    f.x += f.dir * v * dt;
                }
                self.cooldown -= dt;
                let hero_x = self.hero.x;
                let dir = self.hero.dir;
                let target = self.foes.iter().filter(|f| f.dead.is_none() && (f.x - hero_x) * dir > 0.0).map(|f| (f.x - hero_x).abs()).fold(f32::MAX, f32::min);
                if target < len * 0.75 && self.cooldown <= 0.0 {
                    self.cooldown = 0.7 + self.rng.f() * 0.3;
                    self.hero.set("shoot", t);
                    self.hero.t0 = t;
                    self.bolts.push((hero_x + dir * 16.0 * ka * 3.0, dir));
                } else if self.hero.anim == "shoot" && t - self.hero.t0 > 0.4 {
                    self.hero.set("idle", t);
                } else if self.hero.anim == "hit" && t - self.hero.t0 > 0.5 {
                    self.hero.set("idle", t);
                }
                // Lazerler
                let mut hits = Vec::new();
                self.bolts.retain_mut(|(x, d)| {
                    *x += *d * 230.0 * dt;
                    if let Some(i) = self_hit(&self.foes, *x) {
                        hits.push((i, *x));
                        return false;
                    }
                    *x > a - 30.0 && *x < b + 30.0
                });
                for (i, x) in hits {
                    if let Some(f) = self.foes.get_mut(i) {
                        f.dead = Some(t);
                        f.set(["a_die", "b_die", "c_die"][f.kind as usize], t);
                        self.fx.push(Fx { x, y: if f.kind == 1 { -1.0 } else { 0.0 }, anim: "impact", t0: t });
                    }
                }
                // Savaşçıya ulaşan uzaylı patlar
                for f in self.foes.iter_mut().filter(|f| f.dead.is_none()) {
                    if (f.x - hero_x).abs() < 12.0 {
                        f.dead = Some(t);
                        f.set(["a_die", "b_die", "c_die"][f.kind as usize], t);
                        self.fx.push(Fx { x: f.x, y: 0.0, anim: "boom", t0: t });
                        self.hero.set("hit", t);
                    }
                }
                self.foes.retain(|f| f.dead.is_none_or(|d| t - d < 0.6) && f.x > a - 40.0 && f.x < b + 40.0);
                self.fx.retain(|f| t - f.t0 < 0.7);
                if self.spawn_left == 0 && self.foes.is_empty() && self.bolts.is_empty() && t > self.next_spawn {
                    self.phase = 2;
                    self.phase_t = t;
                }
            }
            // Zafer: kısa bir duruş, sonra en yakın kenardan çıkış
            _ => {
                if t - self.phase_t < 0.8 {
                    self.hero.set("idle", t);
                    return;
                }
                let mid = (a + b) / 2.0;
                self.hero.dir = if self.hero.x < mid { -1.0 } else { 1.0 };
                self.hero.set("walk", t);
                self.hero.x += self.hero.dir * sp * 1.2 * dt;
                if self.hero.x < a - 30.0 || self.hero.x > b + 30.0 {
                    self.end();
                }
            }
        }
    }

    // ------------------------------------------------------------------ futbol
    fn tick_football(&mut self, dt: f32, ka: f32) {
        let (a, b) = self.span;
        let t = self.t;
        let dir = self.hero.dir;
        let run = if self.hero.team_blue { "blue_run" } else { "red_run" };
        let goal_line = if dir > 0.0 { b - 4.0 - self.goal.0 * 0.5 } else { a + 4.0 + self.goal.0 * 0.5 };
        match self.phase {
            // Topla ilerleme; savunmacı karşılar ve peşine düşer
            0 => {
                self.hero.x += dir * 46.0 * dt;
                self.ball_x = self.hero.x + dir * 12.0 * ka * 3.0;
                self.ball_dist += 46.0 * dt;
                if let Some(d) = self.foes.first_mut() {
                    let close = (d.x - self.hero.x).abs() < 22.0;
                    if d.dir != dir && (close || (d.x - self.hero.x) * dir < 0.0) {
                        d.dir = dir; // dönüp kovalar
                    }
                    let v = if d.dir == dir { 40.0 } else { 44.0 };
                    d.x += d.dir * v * dt;
                }
                if (goal_line - self.hero.x) * dir < 110.0 {
                    self.phase = 1;
                    self.phase_t = t;
                    self.hero.set(if self.hero.team_blue { "blue_kick" } else { "red_kick" }, t);
                }
            }
            // Şut
            1 => {
                if let Some(d) = self.foes.first_mut() {
                    d.x += d.dir * 30.0 * dt;
                }
                if self.ball_air.is_none() && t - self.phase_t > 0.22 {
                    let flight = ((goal_line - self.ball_x).abs() / 170.0).max(0.3);
                    self.ball_air = Some((t, flight));
                    self.ball_vx = (goal_line - self.ball_x) / flight;
                    self.fx.push(Fx { x: self.ball_x, y: 0.0, anim: "puff", t0: t });
                }
                if let Some((t0, flight)) = self.ball_air {
                    self.ball_x += self.ball_vx * dt;
                    self.ball_dist += self.ball_vx.abs() * dt;
                    // Kaleci top yaklaşınca atlar ama yetişemez
                    if (self.ball_x - self.keeper.x).abs() < 50.0 && self.keeper.anim == "gk_idle" {
                        self.keeper.set("gk_dive", t);
                    }
                    if t - t0 >= flight {
                        self.ball_air = None;
                        self.ball_vx = 0.0;
                        self.ball_x = goal_line + dir * 6.0;
                        self.phase = 2;
                        self.phase_t = t;
                        self.fx.push(Fx { x: goal_line, y: -1.0, anim: "confetti", t0: t });
                        self.hero.set(if self.hero.team_blue { "blue_cheer" } else { "red_cheer" }, t);
                    }
                }
            }
            // Gol sevinci
            2 => {
                if t - self.phase_t > 2.2 {
                    self.phase = 3;
                    self.hero.dir = -dir;
                    self.hero.set(run, t);
                    if let Some(d) = self.foes.first_mut() {
                        d.dir = -dir;
                    }
                }
            }
            // Herkes geri döner
            _ => {
                self.hero.x += self.hero.dir * 50.0 * dt;
                if let Some(d) = self.foes.first_mut() {
                    d.x += d.dir * 46.0 * dt;
                }
                if self.hero.x < a - 30.0 || self.hero.x > b + 30.0 {
                    self.end();
                }
            }
        }
        self.fx.retain(|f| t - f.t0 < 0.9);
    }

    // ------------------------------------------------------------------ çizim
    fn draw(&self, s: &Surface, bmp: &ID2D1Bitmap, am: &ActorMeta, h: f32, walk_y: f32, ka: f32) {
        if !self.active {
            return;
        }
        let (a, b) = self.span;
        let t = self.t;
        let frame = |name: &str, t0: f32, looped: bool, x: f32, bottom: f32, flip: bool| {
            let Some(an) = am.anims.get(name) else { return };
            let n = an.frames.max(1);
            let i = ((t - t0).max(0.0) * FPS) as u32;
            let i = if looped { i % n } else { i.min(n - 1) };
            let (fw, fh) = (an.w * ka, an.h * ka);
            let src = Rect::new(an.x + i as f32 * an.w, an.y, an.w, an.h);
            s.sprite(bmp, src, Rect::new((x - fw / 2.0).round(), (bottom - fh).round(), fw, fh), flip, 1.0);
        };
        s.push_clip(Rect::new(a, 0.0, b - a, h));
        let ground = walk_y + 1.0;
        match self.kind {
            Some(ShowKind::Space) => {
                for f in &self.foes {
                    let y = if f.kind == 1 { ground - 18.0 * ka * 3.0 } else { ground };
                    frame(f.anim, f.t0, f.dead.is_none(), f.x, y, f.dir < 0.0);
                }
                let hero_loop = !matches!(self.hero.anim, "shoot" | "hit");
                frame(self.hero.anim, self.hero.t0, hero_loop, self.hero.x, ground, self.hero.dir < 0.0);
                let gun_y = ground - 11.0 * ka * 3.0;
                for &(x, d) in &self.bolts {
                    frame("laser", 0.0, true, x, gun_y + 4.0 * ka * 3.0, d < 0.0);
                }
                for f in &self.fx {
                    let y = if f.y < 0.0 { ground - 12.0 * ka * 3.0 } else { ground - 2.0 };
                    frame(f.anim, f.t0, false, f.x, y, false);
                }
            }
            Some(ShowKind::Football) => {
                frame(self.keeper.anim, self.keeper.t0, self.keeper.anim == "gk_idle", self.keeper.x, ground, self.keeper.dir < 0.0);
                for d in &self.foes {
                    frame(d.anim, d.t0, true, d.x, ground, d.dir < 0.0);
                }
                let kick = self.hero.anim.ends_with("_kick");
                frame(self.hero.anim, self.hero.t0, !kick, self.hero.x, ground, self.hero.dir < 0.0);
                // Top: şut karesinde top zaten çizimde; diğer anlarda ayrı çiz
                if !(kick && self.ball_air.is_none()) {
                    let lift = match self.ball_air {
                        Some((t0, fl)) => {
                            let u = ((t - t0) / fl).clamp(0.0, 1.0);
                            4.0 * u * (1.0 - u) * 16.0 * ka * 3.0
                        }
                        None => 0.0,
                    };
                    if lift > 0.5 {
                        frame("shadow", 0.0, true, self.ball_x, ground + 1.0, false);
                    }
                    if let Some(an) = am.anims.get("ball") {
                        let i = (self.ball_dist / (4.0 * ka * 3.0)) as u32 % an.frames.max(1);
                        let (fw, fh) = (an.w * ka, an.h * ka);
                        let src = Rect::new(an.x + i as f32 * an.w, an.y, an.w, an.h);
                        s.sprite(bmp, src, Rect::new((self.ball_x - fw / 2.0).round(), (ground - fh - lift).round(), fw, fh), self.hero.dir < 0.0, 1.0);
                    }
                }
                for f in &self.fx {
                    let y = if f.y < 0.0 { ground - self.goal.1 * 0.6 } else { ground };
                    frame(f.anim, f.t0, false, f.x, y, false);
                }
            }
            Some(ShowKind::Ambient(_)) | None => {}
        }
        s.pop_clip();
    }
}

// ---------------------------------------------------------------------------------------- ortam

impl Show {
    /// Ortam karakterlerini ilerletir. Her alanda kalıcı çalışanlar (kepçe, vinç, yazılımcı…)
    /// bulunur; gelip geçenler alanlara genişliklerine göre dengeli dağıtılır.
    fn tick_ambient(&mut self, theme: Theme, am: &ActorMeta, sh: f32) {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.25);
        self.last = now;
        if !self.enabled {
            self.amb.clear();
            return;
        }
        self.t += dt;
        let t = self.t;
        let cast = cast_of(theme);
        for a in &mut self.amb {
            let c = &cast[a.cast];
            match c.how {
                How::Walk | How::Fly(_) => a.x += a.dir * c.speed * dt,
                How::Launch if t - a.t0 > 0.6 => a.rise += (25.0 + 140.0 * (t - a.t0 - 0.6)) * dt,
                _ => {}
            }
        }
        let spans: Vec<(f32, f32)> = self.spans.iter().copied().filter(|(a, b)| b - a >= 60.0).collect();
        self.amb.retain(|a| {
            let c = &cast[a.cast];
            // Çubuk yeniden boyutlandıysa alan değişmiş olabilir
            if !spans.iter().any(|&(x0, x1)| (x0 - a.span.0).abs() < 2.0 && (x1 - a.span.1).abs() < 2.0) {
                return false;
            }
            match c.how {
                How::Walk | How::Fly(_) => a.x > a.span.0 - a.w && a.x < a.span.1 + a.w,
                How::Stay(secs) | How::Sky(_, secs) => t - a.t0 < secs,
                How::Launch => a.rise < sh * 2.5,
            }
        });
        if spans.is_empty() {
            return;
        }
        if theme == Theme::Galaxy {
            self.tick_ship(am, &spans, sh);
        }
        // 1) Kalıcılar: her alana genişliğine göre 1-3 tane; birer birer, aralıklı
        if cast.iter().any(|c| c.resident) {
            for &span in &spans {
                let want = ((span.1 - span.0) / 300.0).ceil().clamp(1.0, 3.0) as usize;
                let have = self.amb.iter().filter(|a| a.span == span && cast[a.cast].resident).count();
                if have < want {
                    let fresh = self.amb.is_empty() || t < 1.0;
                    self.spawn(cast, am, sh, span, true, fresh);
                }
            }
        }
        // 2) Gelip geçenler: alan başına yoğunluk; ilk karede sahne hemen dolar
        let room: f32 = spans.iter().map(|(a, b)| b - a).sum();
        let max = match theme {
            // Balinalar seyrek
            Theme::Galaxy => ((room / 900.0) as usize).clamp(1, 2),
            _ if spots_of(theme).0.is_empty() => ((room / 200.0) as usize).clamp(2, 10),
            _ => ((room / 300.0) as usize).clamp(2, 10),
        };
        let movers = |amb: &Vec<Amb>| amb.iter().filter(|a| !cast[a.cast].resident).count();
        if !self.amb_filled {
            self.amb_filled = true;
            for _ in 0..max * 2 {
                if movers(&self.amb) >= max {
                    break;
                }
                let span = self.emptiest(&spans, cast);
                self.spawn(cast, am, sh, span, false, true);
            }
            self.amb_next = t + 1.0;
            return;
        }
        if t >= self.amb_next && movers(&self.amb) < max {
            self.amb_next = t + 0.7 + self.rng.f() * 1.8;
            let span = self.emptiest(&spans, cast);
            self.spawn(cast, am, sh, span, false, false);
        }
    }

    /// Gelip geçen başına en geniş yeri kalan alan
    fn emptiest(&self, spans: &[(f32, f32)], cast: &[Cast]) -> (f32, f32) {
        *spans
            .iter()
            .max_by(|p, q| {
                let load = |s: &&(f32, f32)| {
                    let n = self.amb.iter().filter(|a| a.span == **s && !cast[a.cast].resident).count() as f32;
                    (s.1 - s.0) / (n + 1.0)
                };
                load(p).total_cmp(&load(q))
            })
            .unwrap_or(&spans[0])
    }

    /// Bir karakter çıkarır. `resident`: kalıcılardan; `anywhere`: hareketliler kenardan değil
    /// alanın içinde bir yerden başlar (sahne açılırken boş görünmesin).
    fn spawn(&mut self, cast: &[Cast], am: &ActorMeta, sh: f32, span: (f32, f32), resident: bool, anywhere: bool) {
        let pool: Vec<usize> = (0..cast.len()).filter(|&i| cast[i].resident == resident).collect();
        let weights: u32 = pool.iter().map(|&i| cast[i].weight).sum();
        if weights == 0 {
            return;
        }
        let mut k = self.rng.next(weights);
        let ci = *pool
            .iter()
            .find(|&&i| {
                if k < cast[i].weight {
                    return true;
                }
                k -= cast[i].weight;
                false
            })
            .unwrap_or(&pool[0]);
        let c = &cast[ci];
        let Some(an) = am.anims.get(c.anim) else { return };
        let fh = c.h * sh;
        let w = an.w / an.h.max(1.0) * fh;
        if w > span.1 - span.0 - 8.0 {
            return;
        }
        let dir = if self.rng.next(2) == 0 { 1.0 } else { -1.0 };
        let inside = |rng: &mut Rng| span.0 + w / 2.0 + 4.0 + rng.f() * (span.1 - span.0 - w - 8.0);
        let x = match c.how {
            How::Walk | How::Fly(_) => {
                // Yoldan geçenler üst üste binmesin (aynı yükseklikte olanlar)
                let fly = matches!(c.how, How::Fly(_));
                let free = |me: &Show, x: f32| {
                    !me.amb.iter().any(|o| matches!(cast[o.cast].how, How::Fly(_)) == fly && matches!(cast[o.cast].how, How::Walk | How::Fly(_)) && (o.x - x).abs() < (o.w + w) / 2.0 + 12.0)
                };
                let mut found = None;
                for _ in 0..(if anywhere { 8 } else { 1 }) {
                    let x = if anywhere {
                        inside(&mut self.rng)
                    } else if dir > 0.0 {
                        span.0 - w / 2.0
                    } else {
                        span.1 + w / 2.0
                    };
                    if free(self, x) {
                        found = Some(x);
                        break;
                    }
                }
                let Some(x) = found else { return };
                x
            }
            _ => {
                // Yerinde duranlar birbirinin üstüne binmesin (gökyüzündekiler ayrı sayılır)
                let sky = matches!(c.how, How::Sky(..));
                let mut found = None;
                for _ in 0..8 {
                    let x = inside(&mut self.rng);
                    let clash = self.amb.iter().any(|o| {
                        let oc = &cast[o.cast];
                        let o_sky = matches!(oc.how, How::Sky(..));
                        !matches!(oc.how, How::Walk | How::Fly(_)) && o_sky == sky && (o.x - x).abs() < (o.w + w) / 2.0 + 10.0
                    });
                    if !clash {
                        found = Some(x);
                        break;
                    }
                }
                let Some(x) = found else { return };
                x
            }
        };
        // Açılışta kalıcılar farklı yaşta başlasın (hepsi aynı anda kaybolmasın)
        let t0 = if resident && anywhere {
            let life = match c.how {
                How::Stay(s) | How::Sky(_, s) => s,
                _ => 0.0,
            };
            self.t - self.rng.f() * life * 0.6
        } else {
            self.t
        };
        let x_start = x - self.rng.f() * w;
        self.amb.push(Amb { cast: ci, x, w, dir, t0, span, rise: 0.0, x_start });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_ambient(&self, s: &Surface, bmp: &ID2D1Bitmap, am: &ActorMeta, theme: Theme, top: f32, sh: f32, walk_y: f32, h: f32) {
        let cast = cast_of(theme);
        let t = self.t;
        if !self.enabled {
            return;
        }
        // Yazılım dünyası: devre zemininde akan veri ışıkları
        if theme == Theme::Developer {
            let gh = h - walk_y;
            for &(x0, x1) in &self.spans {
                let span_w = x1 - x0;
                if span_w < 40.0 {
                    continue;
                }
                s.push_clip(Rect::new(x0, walk_y, span_w, gh));
                for (lane, (yf, speed, col)) in [(0.38, 46.0, Color::rgba(64, 255, 200, 255)), (0.72, -34.0, Color::rgba(120, 255, 90, 255))].iter().enumerate() {
                    let y = walk_y + gh * yf;
                    let gap = 70.0 + lane as f32 * 23.0;
                    let n = (span_w / gap) as i32 + 2;
                    for i in 0..n {
                        let base = i as f32 * gap + (i * 37 % 19) as f32;
                        let x = x0 + (base + t * speed).rem_euclid(span_w + gap) - gap / 2.0;
                        s.fill_circle(x, y, 3.2, col.alpha(0.22));
                        s.fill_round(Rect::new(x - 3.0, y - 1.0, 6.0, 2.0), 1.0, *col);
                    }
                }
                s.pop_clip();
            }
        }
        self.draw_spots(s, bmp, am, theme, top, sh, h);
        if theme == Theme::Galaxy {
            self.draw_meteors(s, top, sh);
            self.draw_ship(s, bmp, am, top, sh, h);
        }
        // Önce gökyüzündekiler, sonra zemindekiler
        let mut order: Vec<&Amb> = self.amb.iter().collect();
        order.sort_by_key(|a| matches!(cast[a.cast].how, How::Walk | How::Stay(_) | How::Launch));
        for a in order {
            let c = &cast[a.cast];
            let Some(an) = am.anims.get(c.anim) else { continue };
            let n = an.frames.max(1);
            let age = t - a.t0;
            let raw = (age.max(0.0) * FPS) as u32;
            let i = match c.how {
                How::Launch => raw.min(n - 1).max(if raw >= n { n - 2 + raw % 2 } else { 0 }),
                _ if c.once => raw.min(n - 1),
                _ if c.stride > 0.0 => (((a.x - a.x_start).abs() / (c.stride * c.h * sh)) * n as f32) as u32 % n,
                _ => raw % n,
            };
            let fh = c.h * sh;
            let fw = a.w;
            // Belirip kaybolma
            let alpha = match c.how {
                How::Stay(secs) | How::Sky(_, secs) => (age / 0.4).min(1.0).min((secs - age) / 0.6).clamp(0.0, 1.0),
                How::Launch => (1.0 - a.rise / (sh * 2.5)).clamp(0.0, 1.0),
                _ => 1.0,
            };
            let bottom = match c.how {
                How::Walk | How::Stay(_) => walk_y + 1.0,
                How::Launch => walk_y + 1.0 - a.rise,
                How::Fly(y) => {
                    // Astronot ve balina hafifçe süzülür
                    let bob = (t * 1.6 + a.t0).sin() * sh * 0.03;
                    (top + sh * y + fh + bob).min(walk_y - 2.0)
                }
                How::Sky(y, _) => (top + sh * y + fh).min(walk_y - 2.0),
            };
            s.push_clip(Rect::new(a.span.0, 0.0, a.span.1 - a.span.0, h));
            // Araçların arkasından toz
            if c.dust {
                let back = a.x - a.dir * fw * 0.46;
                for k in 0..4 {
                    let p = ((t * 1.7 + k as f32 * 0.25 + a.t0) % 1.0).abs();
                    let px = back - a.dir * p * fw * 0.35;
                    let py = bottom - 2.0 - p * fh * 0.25;
                    s.fill_circle(px, py, 1.5 + p * fh * 0.12, Color::rgba(196, 160, 112, 255).alpha(0.45 * (1.0 - p)));
                }
            }
            let flip = (a.dir < 0.0) != c.left;
            let src = Rect::new(an.x + i as f32 * an.w, an.y, an.w, an.h);
            s.sprite(bmp, src, Rect::new((a.x - fw / 2.0).round(), (bottom - fh).round(), fw, fh), flip, alpha);
            s.pop_clip();
        }
    }
}

impl Show {
    /// Sıradaki gemi: en geniş alanda, gökyüzünün bir yerinde hiper uzaydan çıkar
    fn tick_ship(&mut self, am: &ActorMeta, spans: &[(f32, f32)], sh: f32) {
        let t = self.t;
        if let Some(sp) = &self.ship {
            let alive = spans.iter().any(|&(a, b)| (a - sp.span.0).abs() < 2.0 && (b - sp.span.1).abs() < 2.0);
            if alive && t - sp.t0 < ARRIVE + sp.stay + CHARGE + JUMP {
                return;
            }
            self.ship = None;
            self.ship_next = t + 10.0 + self.rng.f() * 25.0;
        }
        if t < self.ship_next {
            return;
        }
        self.ship_next = t + 3.0;
        let kinds: Vec<usize> = (0..SHIPS.len()).filter(|&i| am.anims.contains_key(SHIPS[i].0)).collect();
        if kinds.is_empty() {
            return;
        }
        // Büyük gemi daha seyrek
        let kind = kinds[(self.rng.next(kinds.len() as u32 * 2) as usize).min(kinds.len() * 2 - 1) % kinds.len()];
        let (name, hf, speed) = SHIPS[kind];
        let an = &am.anims[name];
        let w = an.w / an.h.max(1.0) * hf * sh;
        let span = *spans.iter().max_by(|p, q| (p.1 - p.0).total_cmp(&(q.1 - q.0))).unwrap();
        let stay = 14.0 + self.rng.f() * 16.0;
        let travel = speed * stay;
        let room = span.1 - span.0 - w * 2.0 - travel;
        if room < 20.0 {
            return;
        }
        let dir = if self.rng.next(2) == 0 { 1.0 } else { -1.0 };
        let start = span.0 + w + self.rng.f() * room;
        let x = if dir > 0.0 { start } else { start + travel };
        // Gövdenin altı: tepeden taşmasın, kayalara inmesin
        let lo = hf + 0.06;
        let y = lo + self.rng.f() * (0.62 - lo).max(0.0);
        self.ship = Some(Ship { kind, span, x, y, dir, t0: t, stay });
    }

    /// Gemi: hiper uzaydan çıkış (uzayan gövde, ışık çizgileri, parlama), süzülme, motorların
    /// dolması ve ileri doğru uzayıp kaybolma
    #[allow(clippy::too_many_arguments)]
    fn draw_ship(&self, s: &Surface, bmp: &ID2D1Bitmap, am: &ActorMeta, top: f32, sh: f32, h: f32) {
        let Some(sp) = &self.ship else { return };
        let (name, hf, speed) = SHIPS[sp.kind];
        let Some(an) = am.anims.get(name) else { return };
        let age = self.t - sp.t0;
        let fh = hf * sh;
        let fw = an.w / an.h.max(1.0) * fh;
        let cruise = (age - ARRIVE).clamp(0.0, sp.stay);
        let cx = sp.x + sp.dir * speed * cruise;
        let bottom = top + sp.y * sh;
        let cy = bottom - fh / 2.0;
        let nose = cx + sp.dir * fw / 2.0;
        let rear = cx - sp.dir * fw / 2.0;
        let i = ((self.t * 6.0) as u32) % an.frames.max(1);
        let src = Rect::new(an.x + i as f32 * an.w, an.y, an.w, an.h);
        let white = Color::rgba(255, 255, 255, 255);
        let blue = Color::rgba(150, 200, 255, 255);
        let glow = |x: f32, y: f32, r: f32, c: Color| {
            if r > 0.5 {
                s.fill_round_radial(Rect::new(x - r * 1.8, y - r, r * 3.6, r * 2.0), 0.0, x, y, r * 1.8, r, c);
            }
        };
        s.push_clip(Rect::new(sp.span.0, 0.0, sp.span.1 - sp.span.0, h));
        // Gövdeyi [arka, ön] aralığına çizer (yön ne olursa olsun)
        let body = |back: f32, front: f32, alpha: f32| {
            let (l, r) = if back < front { (back, front) } else { (front, back) };
            s.sprite(bmp, src, Rect::new(l, bottom - fh, (r - l).max(1.0), fh), sp.dir < 0.0, alpha);
        };
        // Işık çizgileri: gövde boyunca ince yatay çizgiler; `to` ucunda parlak, `from` ucunda söner
        let streaks = |from: f32, to: f32, alpha: f32| {
            for (k, dy) in [-0.26f32, -0.06, 0.12, 0.3].iter().enumerate() {
                let y = cy + dy * fh;
                let c = if k % 2 == 0 { white } else { blue };
                for i in 0..5 {
                    let (f0, f1) = (i as f32 / 5.0, (i + 1) as f32 / 5.0);
                    let (a0, a1) = (to + (from - to) * f0, to + (from - to) * f1);
                    s.line(a0, y, a1, y, 0.8, c.alpha(alpha * (1.0 - f0) * (0.35 + 0.1 * k as f32)));
                }
            }
        };
        if age < ARRIVE {
            // Çıkış: gövde arkadan öne doğru büzülerek yerine oturur
            let p = age / ARRIVE;
            let stretch = 1.0 + 9.0 * (1.0 - p).powi(3);
            let back = nose - sp.dir * fw * stretch;
            streaks(back - sp.dir * fw * 2.0 * (1.0 - p), nose, (1.0 - p) * 0.9);
            body(back, nose, p.sqrt());
            let fl = (1.0 - p).max(0.0);
            glow(nose, cy, fh * (0.15 + 0.35 * fl), white.alpha(0.7 * fl));
        } else if age < ARRIVE + sp.stay + CHARGE {
            // Gelişten hemen sonra kısa bir parlama
            let after = age - ARRIVE;
            body(rear, nose, 1.0);
            if after < 0.35 {
                let q = 1.0 - after / 0.35;
                glow(nose, cy, fh * 0.4 * q, white.alpha(0.6 * q));
            }
            // Atlamadan önce motorlar dolar
            let charge = ((age - ARRIVE - sp.stay) / CHARGE).clamp(0.0, 1.0);
            if charge > 0.0 {
                glow(rear, cy, fh * (0.1 + 0.2 * charge), blue.alpha(0.3 + 0.5 * charge));
                glow(rear, cy, fh * (0.04 + 0.06 * charge), white.alpha(0.4 + 0.6 * charge));
            }
        } else {
            // Atlayış: gövde öne doğru uzar, ışık çizgilerine dönüşüp kaybolur
            let p = ((age - ARRIVE - sp.stay - CHARGE) / JUMP).clamp(0.0, 1.0);
            let shift = sp.dir * fw * 10.0 * p * p * p;
            let front = nose + sp.dir * fw * 10.0 * p * p + shift;
            body(rear + shift, front, (1.0 - p).max(0.0));
            streaks(rear + shift * 0.3, front + sp.dir * fw * 2.0 * p, (1.0 - p * 0.6) * 0.9);
            if p < 0.4 {
                let q = 1.0 - p / 0.4;
                glow(rear, cy, fh * 0.35 * q, white.alpha(0.7 * q));
            }
        }
        s.pop_clip();
    }

    /// Yıldız kaymaları: arada bir, gökyüzünün üst kısmından çapraz aşağı düşer ve söner
    fn draw_meteors(&self, s: &Surface, top: f32, sh: f32) {
        const SLOT: f32 = 7.0;
        const LIFE: f32 = 0.9;
        let t = self.t;
        let slot = (t / SLOT).floor() as i64;
        for (si, &(x0, x1)) in self.spans.iter().enumerate() {
            if x1 - x0 < 120.0 {
                continue;
            }
            s.push_clip(Rect::new(x0, top, x1 - x0, sh));
            for k in [slot - 1, slot] {
                let mut r = Rng(((k as u32).wrapping_mul(2_654_435_761) ^ (si as u32 + 1).wrapping_mul(40_503)) | 1);
                r.next(7);
                r.next(7);
                if r.f() > 0.45 {
                    continue;
                }
                let start = k as f32 * SLOT + r.f() * (SLOT - LIFE);
                let p = (t - start) / LIFE;
                if !(0.0..1.0).contains(&p) {
                    continue;
                }
                let dir = if r.next(2) == 0 { 1.0 } else { -1.0 };
                let ang = (18.0 + 22.0 * r.f()).to_radians();
                let (vx, vy) = (dir * ang.cos(), ang.sin());
                let sx = x0 + 30.0 + r.f() * (x1 - x0 - 60.0);
                let sy = top + sh * (0.04 + 0.18 * r.f());
                let len = ((top + sh * 0.6 - sy) / vy).min(sh * (1.4 + 1.2 * r.f()));
                // Hızlanıp yavaşlamadan, düz bir çizgide
                let (hx, hy) = (sx + vx * len * p, sy + vy * len * p);
                let tail = len * 0.45 * (p * 3.0).min(1.0);
                let a = (p / 0.12).min(1.0) * ((1.0 - p) / 0.35).min(1.0);
                let white = Color::rgba(255, 255, 255, 255);
                for i in 0..6 {
                    let (f0, f1) = (i as f32 / 6.0, (i + 1) as f32 / 6.0);
                    s.line(hx - vx * tail * f0, hy - vy * tail * f0, hx - vx * tail * f1, hy - vy * tail * f1, 1.4 * (1.0 - f0 * 0.6), white.alpha(a * (1.0 - f0) * 0.85));
                }
                s.fill_circle(hx, hy, 3.0, Color::rgba(170, 210, 255, 255).alpha(a * 0.3));
                s.fill_circle(hx, hy, 1.3, white.alpha(a));
            }
            s.pop_clip();
        }
    }

    /// Panorama parçalarına sabitli makineler, çalışanlar ve ekranlar
    #[allow(clippy::too_many_arguments)]
    fn draw_spots(&self, s: &Surface, bmp: &ID2D1Bitmap, am: &ActorMeta, theme: Theme, top: f32, sh: f32, h: f32) {
        let (spots, screens) = spots_of(theme);
        for &(n, x, sw, c0, c1) in &self.placed {
            let (l, r) = (x.max(c0), (x + sw).min(c1));
            if r - l < 4.0 {
                continue;
            }
            s.push_clip(Rect::new(l, 0.0, r - l, h));
            for (k, sc) in screens.iter().enumerate().filter(|(_, sc)| sc.seg == n) {
                let Some(an) = am.anims.get(sc.anim) else { continue };
                let (i, alpha) = play_frame(sc.play, self.t + k as f32 * 1.7 + x * 0.01, an.frames);
                let [cx0, cy0, cx1, cy1] = sc.crop;
                let src = Rect::new(an.x + (i as f32 + cx0) * an.w, an.y + cy0 * an.h, (cx1 - cx0) * an.w, (cy1 - cy0) * an.h);
                let [u0, v0, u1, v1] = sc.dst;
                s.sprite(bmp, src, Rect::new(x + u0 * sw, top + v0 * sh, (u1 - u0) * sw, (v1 - v0) * sh), false, alpha);
            }
            for (k, sp) in spots.iter().enumerate().filter(|(_, sp)| sp.seg == n) {
                let Some(an) = am.anims.get(sp.anim) else { continue };
                let fh = sp.h * sh;
                let fw = an.w / an.h.max(1.0) * fh;
                // Her biri kendi zamanında: aynı anda aynı hareketi yapmasınlar
                let t = self.t + k as f32 * 1.37 + n as f32 * 0.61;
                let (cx, flip, (i, alpha)) = match sp.path {
                    Path::At(u) => (x + u * sw, sp.flip, play_frame(sp.play, t, an.frames)),
                    Path::Patrol(u0, u1, speed, stride) => {
                        let len = ((u1 - u0) * sw).max(1.0);
                        let d = (t * speed).rem_euclid(2.0 * len);
                        let (pos, back) = if d < len { (d, false) } else { (2.0 * len - d, true) };
                        let i = ((t * speed / (stride * fh)) * an.frames as f32) as u32 % an.frames.max(1);
                        (x + u0 * sw + pos, back != sp.flip, (i, 1.0))
                    }
                };
                if alpha <= 0.01 {
                    continue;
                }
                let bottom = top + sp.v * sh;
                let src = Rect::new(an.x + i as f32 * an.w, an.y, an.w, an.h);
                s.sprite(bmp, src, Rect::new((cx - fw / 2.0).round(), (bottom - fh).round(), fw, fh), flip, alpha);
            }
            s.pop_clip();
        }
    }
}

fn self_hit(foes: &[Actor], x: f32) -> Option<usize> {
    foes.iter().position(|f| f.dead.is_none() && (f.x - x).abs() < 9.0)
}

#[cfg(test)]
mod tests {
    use crate::gfx::{Rect, Surface};
    use std::time::{Duration, Instant};

    /// GDI/USER nesnesi ve tutamaç sayısı (sızıntı ölçümü)
    pub(crate) fn resources() -> (u32, u32, u32) {
        use windows::Win32::System::Threading::{GetCurrentProcess, GetGuiResources, GetProcessHandleCount, GR_GDIOBJECTS, GR_USEROBJECTS};
        unsafe {
            let p = GetCurrentProcess();
            let mut handles = 0u32;
            let _ = GetProcessHandleCount(p, &mut handles);
            (GetGuiResources(p, GR_GDIOBJECTS), GetGuiResources(p, GR_USEROBJECTS), handles)
        }
    }

    /// Her manzara; dar, geniş ve çok geniş ekranlarda, üç ölçekte, farklı panel dizilişleriyle
    /// (ortada çubuk, solda çubuk, tüm genişlik, çok dar boşluklar) uzun süre çizilir: panik
    /// olmamalı, çizim nesneleri ve tutamaçlar birikmemeli.
    #[test]
    #[ignore = "yavaş (~2 dk): cargo test -- --ignored"]
    fn scenes_draw_everywhere_without_leaks() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        let _ = crate::gfx::init();
        let cfg: crate::config::Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let sys = crate::sysinfo::SysInfo::default();
        let media = crate::media::MediaInfo::default();
        let feeds = crate::feeds::Feeds::default();
        let run = |w: f32, scale: f32, hour: u16, frames: usize| {
            let ctx = crate::app::Ctx { cfg: &cfg, pal: cfg.palette(), sys: &sys, media: &media, weather: None, now: crate::util::Time { hour, ..crate::util::now() }, feeds: &feeds };
            let h = 96.0;
            let layouts: [Vec<Rect>; 5] = [
                vec![Rect::new(w * 0.3, 52.0, w * 0.4, 44.0)],
                vec![Rect::new(0.0, 52.0, 300.0, 44.0)],
                vec![Rect::new(0.0, 52.0, w, 44.0)],
                vec![Rect::new(10.0, 52.0, w * 0.45, 44.0), Rect::new(w * 0.45 + 16.0, 52.0, w * 0.55 - 26.0, 44.0)],
                vec![Rect::new(200.0, 20.0, 120.0, 76.0), Rect::new(330.0, 52.0, 120.0, 44.0), Rect::new(w - 400.0, 52.0, 380.0, 44.0)],
            ];
            let s = Surface::new(w, h, scale, "Segoe UI Variable Text").unwrap();
            for (key, _) in super::SCENES {
                let art = super::SceneArt::load(&s, key).unwrap_or_else(|| panic!("{key} yüklenemedi"));
                for (li, panels) in layouts.iter().enumerate() {
                    let mut show = super::Show::new(true, 7 + li as u32);
                    for f in 0..frames {
                        // Zamanı ileri sar: her kare 0,1 sn (bekleme süreleri de geçsin)
                        show.last = Instant::now() - Duration::from_millis(100);
                        show.wait_until = Instant::now();
                        s.begin();
                        super::draw_scene(&s, &art, &mut show, panels, 6.0, w, h, &ctx, (f % 7) as i32);
                        s.end();
                    }
                }
            }
        };
        // Isınma: önbellekler, yazı tipleri dolsun
        run(1280.0, 1.0, 12, 20);
        let before = resources();
        for (w, scale, hour) in [(800.0, 1.0, 12), (1920.0, 1.5, 23), (3840.0, 2.0, 3), (1280.0, 1.25, 8)] {
            run(w, scale, hour, 120);
        }
        run(1280.0, 1.0, 12, 20);
        let after = resources();
        assert!(after.0 <= before.0 + 8, "GDI nesneleri arttı: {before:?} → {after:?}");
        assert!(after.1 <= before.1 + 8, "USER nesneleri arttı: {before:?} → {after:?}");
        assert!(after.2 <= before.2 + 30, "tutamaçlar arttı: {before:?} → {after:?}");
    }

    #[test]
    fn embedded_scenes_parse() {
        for (k, _) in super::SCENES {
            let (_, _, _, _, _, json) = super::files(k).unwrap();
            let m: super::Meta = serde_json::from_str(json).unwrap();
            assert!(!m.props.is_empty() || super::show_of(k).is_some(), "{k}");
            assert!(m.walk > 0.5 && m.walk < 1.0, "{k}");
            if m.mode == "segments" {
                assert!(m.segments.len() >= 2 && m.ground.is_some(), "{k}");
            }
        }
        for (_, _, json) in [super::show_of("moon").unwrap(), super::show_of("stadium").unwrap()] {
            let a: super::ActorMeta = serde_json::from_str(json).unwrap();
            assert!(a.anims.len() >= 13);
        }
        // Ortam sahnelerinin her karakterinin karesi var
        for k in ["galaxy", "developer", "construction"] {
            let (kind, _, json) = super::show_of(k).unwrap();
            let super::ShowKind::Ambient(theme) = kind else { panic!("{k}") };
            let a: super::ActorMeta = serde_json::from_str(json).unwrap();
            for c in super::cast_of(theme) {
                assert!(a.anims.get(c.anim).is_some_and(|an| an.frames >= 4), "{k} {}", c.anim);
            }
            let (spots, screens) = super::spots_of(theme);
            for name in spots.iter().map(|s| s.anim).chain(screens.iter().map(|s| s.anim)) {
                assert!(a.anims.get(name).is_some_and(|an| an.frames >= 4), "{k} {name}");
            }
        }
    }
}
