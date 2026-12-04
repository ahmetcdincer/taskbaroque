"""ChatGPT'nin ürettiği magenta zeminli sayfaları uygulamanın kullandığı varlıklara çevirir.

    python tools/assets.py pets      # assets/generated/pets/*.png  -> assets/pets/pixel/*.png + .json
    python tools/assets.py scenes    # assets/generated/scenes/*.png -> assets/scenes/<ad>/...
    python tools/assets.py actors    # assets/generated/actors/*.png -> assets/actors/<ad>.png + .json
    python tools/assets.py preview   # kontrol için önizlemeler: tools/preview/

Yalnızca Pillow ve numpy gerekir.
"""

import json
import sys
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
GEN = ROOT / "assets" / "generated"


# --------------------------------------------------------------------------- zemin silme

def key_magenta(img: Image.Image) -> Image.Image:
    """Magenta (#FF00FF) zemini saydam yapar; kenarlardaki pembe sızmayı temizler."""
    a = np.asarray(img.convert("RGB")).astype(np.float32)
    r, g, b = a[..., 0], a[..., 1], a[..., 2]
    # "Magentalık": kırmızı ve mavi yüksek, yeşil düşük
    m = np.minimum(r, b) - g
    alpha = np.clip((150.0 - m) / 70.0, 0.0, 1.0)  # m>=150 tamamen zemin, m<=80 tamamen nesne
    # Sızmayı geri al: yarı saydam piksellerde magenta katkısını çıkar
    with np.errstate(divide="ignore", invalid="ignore"):
        k = np.where(alpha > 0, 1.0 / np.maximum(alpha, 1e-3), 0.0)
    rr = np.clip(255.0 - (255.0 - r) * k, 0, 255)
    bb = np.clip(255.0 - (255.0 - b) * k, 0, 255)
    gg = np.clip(g * k, 0, 255)
    semi = (alpha > 0) & (alpha < 1)
    r2 = np.where(semi, rr, r)
    g2 = np.where(semi, gg, g)
    b2 = np.where(semi, bb, b)
    # Kalan pembe sızıntı: yeşil çok düşük ve kırmızı/mavi dengeliyse soldur
    out = np.dstack([r2, g2, b2, alpha * 255.0]).astype(np.uint8)
    out[alpha <= 0.02] = 0
    return Image.fromarray(out, "RGBA")


def alpha_mask(img: Image.Image, thr: int = 40) -> np.ndarray:
    return np.asarray(img)[..., 3] > thr


# --------------------------------------------------------------------------- bölütleme

def runs(profile: np.ndarray, min_gap: int, min_len: int = 3):
    """1B profilde dolu aralıklar; `min_gap`'ten kısa boşluklar birleştirilir."""
    on = profile > 0
    segs = []
    i, n = 0, len(on)
    while i < n:
        if on[i]:
            j = i
            while j < n and on[j]:
                j += 1
            segs.append([i, j])
            i = j
        else:
            i += 1
    merged = []
    for s in segs:
        if merged and s[0] - merged[-1][1] < min_gap:
            merged[-1][1] = s[1]
        else:
            merged.append(s)
    return [s for s in merged if s[1] - s[0] >= min_len]


def fit_count(segs, want):
    """Aralık sayısını `want`a indirir: en dar boşlukları birleştirerek."""
    segs = [list(s) for s in segs]
    while len(segs) > want:
        gaps = [segs[i + 1][0] - segs[i][1] for i in range(len(segs) - 1)]
        i = int(np.argmin(gaps))
        segs[i][1] = segs[i + 1][1]
        del segs[i + 1]
    return segs


def row_bands(mask: np.ndarray, want: int, min_gap: int = 6):
    prof = mask.sum(axis=1)
    bands = runs(prof, min_gap, min_len=8)
    if len(bands) > want:
        bands = fit_count(bands, want)
    while 0 < len(bands) < want:
        # Bitişik satırlar: en yüksek bandı ortasına yakın en boş satırından böl
        i = max(range(len(bands)), key=lambda k: bands[k][1] - bands[k][0])
        a, b = bands[i]
        lo, hi = a + (b - a) // 4, b - (b - a) // 4
        cut = lo + int(np.argmin(prof[lo:hi]))
        bands[i:i + 1] = [[a, cut], [cut, b]]
    return bands


def frames_in_band(mask: np.ndarray, band, want: int, min_gap: int = 10, pitch: int = 0):
    sub = mask[band[0]:band[1]]
    prof = sub.sum(axis=0)
    segs = runs(prof, min_gap, min_len=4)
    if len(segs) > want:
        segs = fit_count(segs, want)
    if len(segs) < want and pitch:
        # Kareler birbirine değiyor (kuyruk vb.): ızgara çizgisine yakın en boş sütundan kes
        x_end = segs[-1][1] if segs else mask.shape[1]
        cuts = [segs[0][0] if segs else 0]
        for k in range(1, want):
            t = int(k * pitch)
            lo, hi = max(t - pitch // 4, cuts[-1] + 4), min(t + pitch // 4, x_end - 4)
            cuts.append(lo + int(np.argmin(prof[lo:hi])) if hi > lo else t)
        cuts.append(x_end)
        segs = [[cuts[i], cuts[i + 1]] for i in range(want)]
    while 0 < len(segs) < want and not pitch:
        # Düzensiz dizilim: en geniş parçayı, ortasına yakın en boş sütunundan böl
        i = max(range(len(segs)), key=lambda k: segs[k][1] - segs[k][0])
        a, b = segs[i]
        lo, hi = a + (b - a) // 5, b - (b - a) // 5
        cut = lo + int(np.argmin(prof[lo:hi]))
        segs[i:i + 1] = [[a, cut], [cut, b]]
    out = []
    for x0, x1 in segs:
        cols = sub[:, x0:x1]
        ys = np.where(cols.any(axis=1))[0]
        out.append((x0, band[0] + ys[0], x1, band[0] + ys[-1] + 1))
    return out


# --------------------------------------------------------------------------- ölçekleme

def resize_rgba(img: Image.Image, w: int, h: int) -> Image.Image:
    """Ön-çarpımlı alfa ile küçült (kenarlarda koyu hale olmasın)."""
    return img.convert("RGBa").resize((max(1, w), max(1, h)), Image.LANCZOS).convert("RGBA")


# --------------------------------------------------------------------------- petler

PET_ROWS = [("idle", 4), ("walk", 8), ("run", 6), ("sleep", 4), ("jump", 4), ("happy", 4), ("dangle", 4), ("special", 6)]
CELL = 96
BASE = 6  # hücre altından ayak hizasına piksel


def build_pet(src: Path, dst_png: Path, dst_json: Path):
    img = key_magenta(Image.open(src))
    mask = alpha_mask(img)
    bands = row_bands(mask, len(PET_ROWS))
    if len(bands) != len(PET_ROWS):
        raise SystemExit(f"{src.name}: {len(bands)} satır bulundu, {len(PET_ROWS)} bekleniyordu")
    rows = []
    for (name, n), band in zip(PET_ROWS, bands):
        fr = frames_in_band(mask, band, n, pitch=img.width // 8)
        if len(fr) < n:
            print(f"  ! {src.name} {name}: {len(fr)}/{n} kare")
        rows.append((name, band, fr))
    # Ortak ölçek: en geniş / en uzun kare hücreye sığsın (zemin çizgisi satırın altı)
    maxw = max(f[2] - f[0] for _, _, fr in rows for f in fr)
    maxh = max(band[1] - f[1] for _, band, fr in rows for f in fr)
    s = min((CELL - 6) / maxw, (CELL - BASE - 4) / maxh)
    sheet = Image.new("RGBA", (CELL * 8, CELL * 8), (0, 0, 0, 0))
    anims = {}
    for r, (name, band, fr) in enumerate(rows):
        anims[name] = {"row": r, "frames": len(fr)}
        for c, (x0, y0, x1, y1) in enumerate(fr):
            crop = img.crop((x0, y0, x1, y1))
            w, h = round((x1 - x0) * s), round((y1 - y0) * s)
            crop = resize_rgba(crop, w, h)
            # Zemin: satırın en alt noktası; kare o çizgiye göre yerinde kalır (zıplama yüksekliği korunur)
            lift = round((band[1] - y1) * s)
            px = c * CELL + (CELL - w) // 2
            py = r * CELL + CELL - BASE - lift - h
            sheet.alpha_composite(crop, (px, max(r * CELL, py)))
    dst_png.parent.mkdir(parents=True, exist_ok=True)
    sheet.save(dst_png, optimize=True)
    meta = {"cell": CELL, "base": BASE, "anims": anims, "stand": {"anim": "walk", "frame": 0}}
    dst_json.write_text(json.dumps(meta, indent=1), encoding="utf-8")
    print(f"  {src.name}: ölçek {s:.3f}, kareler " + " ".join(f"{n}={a['frames']}" for n, a in anims.items()))


def pets():
    out = ROOT / "assets" / "pets" / "pixel"
    names = {
        "fox_pixel": "fox", "chameleon_pixel": "chameleon", "firefly_pixel": "firefly",
        "hedgehog_pixel": "hedgehog", "puppy_pixel": "puppy",
        "cat_orange": "cat_orange", "cat_black": "cat_black", "cat_grey": "cat_grey", "wolfdog": "wolfdog",
        "rubber_duck": "duck", "parrot": "parrot",
    }
    for src, name in names.items():
        p = GEN / "pets" / f"{src}.png"
        if p.exists():
            build_pet(p, out / f"{name}.png", out / f"{name}.json")


# --------------------------------------------------------------------------- manzaralar

SCENE_H = 112  # kaydedilen şerit yüksekliği (px); çubuk yanında ~42 DIP, %200 ölçekte de keskin

# Her sayfanın düzeni biraz farklı: hangi bantlar şerit, hangi bant parçalar; uçlar, uçanlar,
# yürüme çizgisi (gündüz şeridinde, kaynak görsel y'si). Parça sırası soldan sağa.
SCENES = {
    # mode "segments": şerit doğal sınırlarından benzersiz parçalara bölünür (cuts, kaynak x) ve her
    # parça ekranda bir kez görünür; geri kalan yer yalnızca zemin bandıyla (ground_y'den aşağısı) dolar.
    # mode "tile": şerit döşenir (tekrarın doğal olduğu manzaralar, ör. stadyum tribünü).
    "mountains": dict(strips=2, caps=(0, 7), fly=[6], walk_y=322, ground_y=300, cuts=[430, 830, 1250], pano_ground=0.85, pano_walk=0.93,
                      names=["capl", "pine", "rock", "bush", "sign", "deer", "eagle", "capr"]),
    "istanbul": dict(strips=2, caps=(0, 7), fly=[5], walk_y=378, ground_y=300, cuts=[330, 640, 900, 1190], pano_ground=0.74, pano_walk=0.95,
                     names=["capl", "simit", "cat", "tea", "lamp", "seagull", "tram", "capr"]),
    "antalya": dict(strips=2, caps=(0, 1), fly=[], walk_y=392, ground_y=338, cuts=[380, 720, 1090], pano_ground=0.78, pano_walk=0.95,
                    names=["capl", "capr", "palm", "umbrella", "orange", "turtle", "seagull", "lighthouse"]),
    "winter_cozy": dict(strips=1, caps=(0, 1), fly=[], walk_y=405, ground_y=362, cuts=[560, 1000], pano_ground=0.80, pano_walk=0.93,
                        erase=dict(rows=[1, 2, 3, 4], x=(1195, 1295), y=(0, 95)),
                        names=["capl", "capr", "snowman", "lamp", "tree", "sled", "mailbox", "lantern"]),
    "moon": dict(strips=1, caps=(0, 1), fly=[], walk_y=405, ground_y=340, cuts=[570, 1000], pano_ground=0.70, pano_walk=0.88,
                 names=["capl", "capr", "lander", "flag", "rover", "astronaut", "rock", "dish"]),
    "space": dict(strips=1, caps=None, fly=[2, 3, 6], walk_y=386, ground_y=380, cuts=[600, 1100], pano_ground=0.80, pano_walk=0.93,
                  names=["capl", "capr", "satellite", "asteroid", "buoy", "rocket", "ufo"], skip=["capl", "capr"]),
    # Yalnızca panorama sayfası olanlar (süs bandı yok): canlılığı ortam karakterleri verir
    # spin: panoramadaki gök cisimleri kendi düzlemlerinde yavaşça döner (kaynak piksel ölçüleri).
    # c merkez, r düzlemdeki yarıçap, ratio basıklık, tilt eğim (derece), period tur süresi (sn),
    # hole: önde sabit kalan küre (x, y, yarıçap)
    "galaxy": dict(pano_only="animated_galaxy", pano_ground=0.78, pano_walk=0.92, spin=[
        dict(row=0, c=(848, 76), r=250, ratio=0.32, tilt=-8, period=140),
        dict(row=1, c=(797, 284), r=400, ratio=0.20, tilt=-9, period=100),
        dict(row=2, c=(792, 490), r=450, ratio=0.085, tilt=-1, period=22, hole=(797, 478, 92)),
        # Gezegen kendi ekseninde döner; önünden geçen halka şeridi (band: üst kenar, alt kenar) sabit
        dict(row=3, sphere=True, c=(851.5, 716), r=150, band=((700, 727), (1003, 678), (700, 755), (1003, 718)),
             floor=768, period=120, span=96, frames=48),
    ]),
    # Boş (insansız, makinesiz) panoramalar: makineler ve insanlar scene.rs'de yerlerine oturtulur
    "developer": dict(pano_only="developer_world_empty", pano_ground=0.80, pano_walk=0.93, lights=260),
    "construction": dict(pano_only="construction_site_empty", pano_ground=0.76, pano_walk=0.90),
    "stadium": dict(strips=2, caps=(2, 3), fly=[], walk_y=332, mode="tile",
                    names=["goall", "goalr", "capl", "capr", "corner", "bench", "scoreboard", "light"], skip=["goall", "goalr"]),
}


def bands_all(mask: np.ndarray, min_gap: int = 6):
    return runs(mask.sum(axis=1), min_gap, min_len=8)


def bbox(mask: np.ndarray, y0: int, y1: int):
    sub = mask[y0:y1]
    ys = np.where(sub.any(axis=1))[0]
    xs = np.where(sub.any(axis=0))[0]
    return xs[0], y0 + ys[0], xs[-1] + 1, y0 + ys[-1] + 1


def pack(items, pad=2, vertical=False):
    """Görselleri tek satırlık (ya da tek sütunluk) bir atlasa dizer; [(x, y, w, h)] döndürür."""
    if vertical:
        w = max(i.width for i in items) + pad * 2
        h = sum(i.height for i in items) + pad * (len(items) + 1)
    else:
        w = sum(i.width for i in items) + pad * (len(items) + 1)
        h = max(i.height for i in items) + pad * 2
    atlas = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    out, pos = [], pad
    for i in items:
        xy = (pad, pos) if vertical else (pos, pad)
        atlas.alpha_composite(i, xy)
        out.append({"x": xy[0], "y": xy[1], "w": i.width, "h": i.height})
        pos += (i.height if vertical else i.width) + pad
    return atlas, out


PANO_ROWS = 5


def build_pano(name: str, cfg: dict, out: Path, meta: dict) -> bool:
    """Yeni biçim: <ad>_pano.png (+ _pano_night.png) — 5 satır, her biri farklı, uzun bir manzara
    parçası. Satırlar benzersiz parçalar olur; zemin bandı ilk satırın altından alınır."""
    base = cfg.get("pano_only", f"{name}_pano")
    day = GEN / "scenes" / f"{base}.png"
    if not day.exists():
        return False
    night = GEN / "scenes" / f"{base}_night.png"
    fade = round(SCENE_H * 0.22)
    gfrac = cfg.get("pano_ground", 0.74)
    for label, path in [("day", day), ("night", night)]:
        if not path.exists():
            continue
        img = key_magenta(Image.open(path))
        mask = alpha_mask(img)
        bands = row_bands(mask, PANO_ROWS)
        er = cfg.get("erase") if label == "day" else None
        if er and len(bands) == PANO_ROWS:
            a = np.asarray(img).astype(np.float32).copy()
            x0, x1 = er["x"]
            for r in er["rows"]:
                top = bands[r][0]
                y0, y1 = top + er["y"][0], min(bands[r][1], top + er["y"][1])
                left, right = a[y0:y1, x0 - 1], a[y0:y1, x1]
                t = np.linspace(0.0, 1.0, x1 - x0)[None, :, None]
                a[y0:y1, x0:x1] = left[:, None, :] * (1 - t) + right[:, None, :] * t
            img = Image.fromarray(a.clip(0, 255).astype(np.uint8), "RGBA")
        if len(bands) != PANO_ROWS:
            raise SystemExit(f"{path.name}: {len(bands)} satır bulundu, {PANO_ROWS} bekleniyordu")
        rows, geo = [], []
        for b in bands:
            x0, y0, x1, y1 = bbox(mask, *b)
            crop = img.crop((x0 + 2, y0 + 2, x1 - 2, y1 - 2))
            rows.append(resize_rgba(crop, round(crop.width * SCENE_H / crop.height), SCENE_H))
            geo.append((x0 + 2, y0 + 2, rows[-1].width / crop.width, SCENE_H / crop.height))
        if cfg.get("spin") and label == "day":
            spins(rows, geo, cfg["spin"], out, meta)
        gy = round(SCENE_H * gfrac)
        ground = fade_edges(rows[0].crop((0, gy, rows[0].width, SCENE_H)), 0, 0, top=max(4, round((SCENE_H - gy) * 0.35)))
        ground.save(out / f"ground_{label}.png", optimize=True)
        # İki takım: soldan yumuşayan (çubuğun sağına dizilenler) ve sağdan yumuşayan (soluna dizilenler).
        # Her birleşimde yalnızca üstteki parçanın kenarı saydamlaşır, alttaki tam opak kalır:
        # böylece geçiş kusursuz olur, arada soluk şerit kalmaz.
        items = [fade_edges(r, fade, 0) for r in rows] + [fade_edges(r, 0, fade) for r in rows]
        atlas, rects = pack(items, vertical=True)
        atlas.save(out / f"segs_{label}.png", optimize=True)
        if cfg.get("lights") and label == "day":
            lights_of(atlas, cfg["lights"]).save(out / "lights.png", optimize=True)
            meta["lights"] = LIGHT_GROUPS
            meta["lights_w"] = atlas.width
        meta.update(ground={"w": ground.width, "h": ground.height}, segments=rects[:PANO_ROWS], segments_r=rects[PANO_ROWS:], fade=fade, w=rows[0].width)
    meta["night"] = night.exists()
    meta["pano"] = True
    return True


def bilinear(a: np.ndarray, x: np.ndarray, y: np.ndarray) -> np.ndarray:
    h, w = a.shape[:2]
    x = np.clip(x, 0, w - 1.001)
    y = np.clip(y, 0, h - 1.001)
    x0, y0 = np.floor(x).astype(int), np.floor(y).astype(int)
    fx, fy = (x - x0)[..., None], (y - y0)[..., None]
    return (a[y0, x0] * (1 - fx) * (1 - fy) + a[y0, x0 + 1] * fx * (1 - fy)
            + a[y0 + 1, x0] * (1 - fx) * fy + a[y0 + 1, x0 + 1] * fx * fy)


def sphere_frames(a: np.ndarray, sp: dict, gx, gy, sx, sy):
    """Dönen gezegen kareleri. Yüzey ön yarımküreden (±70°) düz bir haritaya açılır, haritanın
    kenarları birbirine yumuşakça bağlanıp `span` derecelik döngü olur; her karede bu harita küreye
    biraz kaymış olarak geri sarılır. Halka şeridi ve aşağıdaki kayalar kareye girmez (sabit kalır).
    Orijinal ışık/gölge (kenar kararması) korunur, yalnızca desen akar."""
    from PIL import ImageFilter
    H, W = a.shape[:2]
    cx, cy, r = (sp["c"][0] - gx) * sx, (sp["c"][1] - gy) * sy, sp["r"] * sy
    floor = (sp["floor"] - gy) * sy
    (tx0, ty0), (tx1, ty1), (bx0, by0), (bx1, by1) = [((x - gx) * sx, (y - gy) * sy) for x, y in sp["band"]]
    yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
    dx, dy = xx - cx, yy - cy
    d = np.sqrt(dx * dx + dy * dy)
    top_line = ty0 + (xx - tx0) * (ty1 - ty0) / (tx1 - tx0)
    bot_line = by0 + (xx - bx0) * (by1 - by0) / (bx1 - bx0)
    band = (yy > top_line - 1) & (yy < bot_line + 1)
    inside = (d < r - 0.5) & (yy < floor)
    valid = inside & ~band & (a[..., 3] > 250)
    # Açılmış harita: satır başına enlem sabit; sütun = boylam
    res = r * np.pi / 180.0
    span, ov = sp["span"], 14.0
    tw = int(round((span + ov) * res))
    lam = np.radians(-(span + ov) / 2 + np.arange(tw) / res)
    y0, y1 = max(0, int(cy - r)), min(H, int(floor) + 1)
    T = np.zeros((y1 - y0, tw, 4), np.float32)
    ok = np.zeros((y1 - y0, tw), bool)
    for y in range(y0, y1):
        w = np.sqrt(max(r * r - (y - cy) ** 2, 0.0))
        if w < 2:
            continue
        xs = np.clip(np.round(cx + w * np.sin(lam)).astype(int), 0, W - 1)
        T[y - y0] = a[y, xs]
        ok[y - y0] = valid[y, xs]
    # Halkanın kapattığı yerler: aynı boylamda üst ve alt satırlardan dikey ara değer, sonra
    # yalnızca bu dolgu yatayda yumuşatılır (sütun sütun çizgi kalmasın; yumuşak bir bulut kuşağı olur)
    rows_idx = np.arange(y1 - y0)
    for u in range(tw):
        m = ok[:, u]
        if m.sum() >= 2 and not m.all():
            for c in range(4):
                T[~m, u, c] = np.interp(rows_idx[~m], rows_idx[m], T[m, u, c])
    kern = np.exp(-0.5 * (np.arange(-24, 25) / 8.0) ** 2)
    kern /= kern.sum()
    for c in range(4):
        sm = np.stack([np.convolve(np.pad(row, 24, mode="wrap"), kern, mode="valid") for row in T[..., c]])
        T[..., c] = np.where(ok, T[..., c], sm)
    # Işığı düzle: soldan aydınlık, sağdan karanlık kenarlar döngüde birleşince dikiş olmasın.
    # Gölge çıktıda orijinalden yeniden verilir.
    L = T[..., 0] * 0.3 + T[..., 1] * 0.55 + T[..., 2] * 0.15 + 1.0
    kern = np.exp(-0.5 * (np.arange(-40, 41) / 14.0) ** 2)
    kern /= kern.sum()
    Lb = np.stack([np.convolve(np.pad(row, 40, mode="edge"), kern, mode="valid") for row in L])
    T[..., :3] *= (L.mean(axis=1, keepdims=True) / Lb)[..., None]
    # Döngü: son `ov` derece ilkiyle harmanlanır
    n = int(round(span * res))
    o = tw - n
    P = T[:, :n].copy()
    k = (np.arange(o) / max(o, 1))[None, :, None]
    P[:, :o] = T[:, n:n + o] * (1 - k) + T[:, :o] * k
    # Kare bölgesi
    ys, xs_ = np.nonzero(inside)
    fx0, fx1, fy0, fy1 = xs_.min(), xs_.max() + 1, ys.min(), ys.max() + 1
    sub = (slice(fy0, fy1), slice(fx0, fx1))
    sdx, sdy = dx[sub], dy[sub]
    w_row = np.sqrt(np.maximum(r * r - sdy * sdy, 1e-3))
    lam_px = np.degrees(np.arcsin(np.clip(sdx / w_row, -1, 1)))
    keep = (inside & ~band)[sub]
    edge = np.clip(r - d[sub], 0, 1) * np.clip(floor - yy[sub], 0, 1)
    orig = a[sub]

    def lum(img):
        return img[..., 0] * 0.3 + img[..., 1] * 0.55 + img[..., 2] * 0.15

    def blur(x):
        im = Image.fromarray(np.clip(x, 0, 255).astype(np.uint8), "L").filter(ImageFilter.GaussianBlur(14))
        return np.asarray(im).astype(np.float32) + 1.0

    shade_o = blur(lum(orig))
    frames = []
    for f in range(sp["frames"]):
        theta = f * span / sp["frames"]
        u = ((lam_px + span / 2 + theta) % span) * res
        ui = np.floor(u).astype(int)
        fu = (u - ui)[..., None]
        rowi = np.clip(yy[sub].astype(int) - y0, 0, y1 - y0 - 1)
        c = P[rowi, ui % n] * (1 - fu) + P[rowi, (ui + 1) % n] * fu
        gain = np.clip(shade_o / blur(lum(c)), 0.6, 1.6)[..., None]
        rgb = np.clip(c[..., :3] * gain, 0, 255)
        al = (keep * edge * 255.0)
        fr = np.dstack([rgb, al]).astype(np.uint8)
        frames.append(Image.fromarray(fr, "RGBA"))
    return frames, (fx0, fy0, cx, cy)


def spins(rows, geo, specs, out: Path, meta: dict):
    """Dönen katmanlar: her gök cismi için kendi düzleminde daire (ekranda elips) biçiminde, kenarı
    yumuşak bir kesit. Düzlemde dairesel olduğundan döndürülünce maske yerinde kalır, yalnızca
    içerik döner. Kara delik gibi önde duran küre ayrı, sabit bir katman olarak üstte çizilir."""
    layers, info = [], []
    for sp in specs:
        row = sp["row"]
        gx, gy, sx, sy = geo[row]
        if sp.get("sphere"):
            frames, (fx0, fy0, cx, cy) = sphere_frames(np.asarray(rows[row]).astype(np.float32), sp, gx, gy, sx, sy)
            cols = 8
            fw, fh = frames[0].size
            sheet = Image.new("RGBA", (fw * cols, fh * ((len(frames) + cols - 1) // cols)), (0, 0, 0, 0))
            for i, fr in enumerate(frames):
                sheet.paste(fr, ((i % cols) * fw, (i // cols) * fh))
            layers.append(sheet)
            info.append(dict(seg=row, ox=int(fx0), oy=int(fy0), cx=cx, cy=cy, ratio=1.0, tilt=0.0, period=sp["period"],
                             frames=len(frames), cols=cols, fw=fw, fh=fh, span=sp["span"]))
            continue
        a = np.asarray(rows[row].convert("RGBa")).astype(np.float32)  # ön-çarpımlı
        cx, cy = (sp["c"][0] - gx) * sx, (sp["c"][1] - gy) * sy
        R = sp["r"] * sx
        ratio, t = sp["ratio"], np.radians(sp["tilt"])
        ex = R * np.sqrt(np.cos(t) ** 2 + (ratio * np.sin(t)) ** 2)
        ey = R * np.sqrt(np.sin(t) ** 2 + (ratio * np.cos(t)) ** 2)
        H, W = a.shape[:2]
        x0, x1 = max(0, int(cx - ex) - 1), min(W, int(cx + ex) + 2)
        y0, y1 = max(0, int(cy - ey) - 1), min(H, int(cy + ey) + 2)
        yy, xx = np.mgrid[y0:y1, x0:x1].astype(np.float32)
        dx, dy = xx - cx, yy - cy
        # ekran -> düzlem
        px = dx * np.cos(-t) - dy * np.sin(-t)
        py = (dx * np.sin(-t) + dy * np.cos(-t)) / ratio
        r = np.sqrt(px * px + py * py)
        m = np.clip((R - r) / (R * 0.45), 0, 1)
        m = m * m * (3 - 2 * m)
        layer = bilinear(a, xx, yy)
        if "hole" in sp:
            # Küre diskin önünü ve arkasını kapatıyor; dönünce oradaki kara leke diskte dolaşırdı.
            # Her yarıçapta halka, yalnızca o halkanın görünen (sağ ve sol) yayından örneklenir.
            hr = sp["hole"][2] * sx * 1.15
            rr = np.maximum(r, 1e-3)
            phi = np.arctan2(py, px)
            right = np.abs(phi) <= np.pi / 2
            phi_p = np.where(right, phi, np.arctan2(-py, -px))  # [-90°, 90°]
            vis = np.arccos(np.clip(hr / rr, 0, 1))
            phi_s = phi_p * vis / (np.pi / 2) + np.where(right, 0.0, np.pi)
            qx, qy = rr * np.cos(phi_s), rr * np.sin(phi_s) * ratio
            sx2 = qx * np.cos(t) - qy * np.sin(t) + cx
            sy2 = qx * np.sin(t) + qy * np.cos(t) + cy
            layer = bilinear(a, sx2, sy2)
        layer = layer * m[..., None]
        img = Image.fromarray(layer.clip(0, 255).astype(np.uint8), "RGBa").convert("RGBA")
        layers.append(img)
        info.append(dict(seg=row, ox=x0, oy=y0, cx=cx, cy=cy, ratio=ratio, tilt=sp["tilt"], period=sp["period"]))
        if "hole" in sp:
            hx, hy, hr = sp["hole"]
            hcx, hcy, hrr = (hx - gx) * sx, (hy - gy) * sy, hr * sy
            hx0, hx1 = max(0, int(hcx - hrr) - 1), min(W, int(hcx + hrr) + 2)
            hy0, hy1 = max(0, int(hcy - hrr) - 1), min(H, int(hcy + hrr) + 2)
            yy, xx = np.mgrid[hy0:hy1, hx0:hx1].astype(np.float32)
            d = np.sqrt((xx - hcx) ** 2 + (yy - hcy) ** 2)
            hm = np.clip((hrr - d) / (hrr * 0.12), 0, 1)
            sub = a[hy0:hy1, hx0:hx1] * hm[..., None]
            layers.append(Image.fromarray(sub.clip(0, 255).astype(np.uint8), "RGBa").convert("RGBA"))
            info.append(dict(seg=row, ox=hx0, oy=hy0, cx=hcx, cy=hcy, ratio=1.0, tilt=0.0, period=0.0))
    atlas, rects = pack(layers, vertical=True)
    atlas.save(out / "spin.png", optimize=True)
    meta["spin"] = [dict(**i, **r) for i, r in zip(info, rects)]


LIGHT_GROUPS = 4


def components(mask: np.ndarray):
    """4-komşulu bağlı bölgeler: (etiket dizisi, bölge sayısı). Yalnızca numpy."""
    h, w = mask.shape
    lab = np.zeros((h, w), np.int32)
    n = 0
    ys, xs = np.nonzero(mask)
    for y0, x0 in zip(ys, xs):
        if lab[y0, x0]:
            continue
        n += 1
        stack = [(y0, x0)]
        lab[y0, x0] = n
        while stack:
            y, x = stack.pop()
            for yy, xx in ((y - 1, x), (y + 1, x), (y, x - 1), (y, x + 1)):
                if 0 <= yy < h and 0 <= xx < w and mask[yy, xx] and not lab[yy, xx]:
                    lab[yy, xx] = n
                    stack.append((yy, xx))
    return lab, n


def lights_of(atlas: Image.Image, max_area: int) -> Image.Image:
    """Parlak neon / yıldız pikselleri: yanıp sönme katmanı. Atlasla aynı düzende LIGHT_GROUPS
    kopya yan yana; her kopyada rastgele bir grup ışık, ışığın KARARTILMIŞ rengiyle durur.
    Çalışırken bu katman değişen saydamlıkla üstüne çizilince ışıklar söner/yanar."""
    a = np.asarray(atlas).astype(np.float32)
    r, g, b, al = a[..., 0], a[..., 1], a[..., 2], a[..., 3]
    mx = np.maximum(np.maximum(r, g), b)
    mn = np.minimum(np.minimum(r, g), b)
    sat = (mx - mn) / np.maximum(mx, 1.0)
    bright = (al > 200) & (mx > 190) & ((sat > 0.40) | (mn > 210))
    lab, n = components(bright)
    area = np.bincount(lab.ravel(), minlength=n + 1)
    rng = np.random.default_rng(7)
    group = rng.integers(0, LIGHT_GROUPS, n + 1)
    keep = (area <= max_area) & (area >= 2)
    keep[0] = False
    h, w = bright.shape
    out = np.zeros((h, w * LIGHT_GROUPS, 4), np.uint8)
    dim = a.copy()
    dim[..., :3] *= 0.28
    for k in range(LIGHT_GROUPS):
        m = keep[lab] & (group[lab] == k)
        sub = out[:, k * w:(k + 1) * w]
        sub[m] = dim[m].clip(0, 255).astype(np.uint8)
    return Image.fromarray(out, "RGBA")


def fade_edges(img: Image.Image, left: int, right: int, top: int = 0) -> Image.Image:
    """Kenarlara saydamlık rampası uygular (yanyana/zemine yumuşak geçiş için)."""
    a = np.asarray(img).astype(np.float32)
    w, h = img.width, img.height
    ramp = np.ones(w, np.float32)
    if left:
        ramp[:left] = np.linspace(0.0, 1.0, left, endpoint=False) ** 1.5
    if right:
        ramp[w - right:] = np.linspace(1.0, 0.0, right) ** 1.5
    col = np.ones(h, np.float32)
    if top:
        col[:top] = np.linspace(0.0, 1.0, top, endpoint=False)
    a[..., 3] *= ramp[None, :] * col[:, None]
    return Image.fromarray(a.clip(0, 255).astype(np.uint8), "RGBA")


def build_pano_only(name: str, cfg: dict):
    out = ROOT / "assets" / "scenes" / name
    if out.exists():
        for f in out.iterdir():
            f.unlink()
    out.mkdir(parents=True, exist_ok=True)
    meta = {"mode": "segments", "h": SCENE_H, "night": False}
    build_pano(name, cfg, out, meta)
    # Süs yok: boş atlas
    Image.new("RGBA", (1, 1), (0, 0, 0, 0)).save(out / "parts.png")
    meta.update(walk=cfg.get("pano_walk", 0.9), caps=[], props=[], extra={})
    (out / "scene.json").write_text(json.dumps(meta, indent=1), encoding="utf-8")
    print(f"  {name}: panorama, {len(meta['segments'])} parça, yürüme {meta['walk']:.2f}")


def build_scene(name: str, cfg: dict):
    if "pano_only" in cfg:
        return build_pano_only(name, cfg)
    src = GEN / "scenes" / f"{name}.png"
    img = key_magenta(Image.open(src))
    mask = alpha_mask(img)
    bands = bands_all(mask)
    W = img.width
    wide = [b for b in bands if (lambda bb: bb[2] - bb[0] > 0.8 * W and bb[3] - bb[1] > 180)(bbox(mask, *b))]
    if len(wide) < cfg["strips"]:
        raise SystemExit(f"{name}: {len(wide)} şerit bulundu, {cfg['strips']} bekleniyordu")
    strips = []
    for b in wide[: cfg["strips"]]:
        x0, y0, x1, y1 = bbox(mask, *b)
        # Kenardaki 2 pikseli at: magenta sızması orada kalır
        strips.append((x0 + 2, y0 + 2, x1 - 2, y1 - 2))
    day = strips[0]
    s = SCENE_H / (day[3] - day[1])
    out = ROOT / "assets" / "scenes" / name
    if out.exists():
        for f in out.iterdir():
            f.unlink()
    out.mkdir(parents=True, exist_ok=True)
    mode = cfg.get("mode", "segments")
    variants = list(zip(["day", "night"], strips))
    meta = {"mode": mode, "h": SCENE_H, "night": len(strips) > 1}

    if mode != "tile" and build_pano(name, cfg, out, meta):
        pass
    elif mode == "tile":
        for label, (x0, y0, x1, y1) in variants:
            crop = img.crop((x0, y0, x1, y1))
            resize_rgba(crop, round((x1 - x0) * s), SCENE_H).save(out / f"{label}.png", optimize=True)
        meta["w"] = round((day[2] - day[0]) * s)
    else:
        # Gece şeridi gündüzle aynı düzende ama konumu biraz kayık olabilir: kesimleri orana göre taşı
        rel = [(c - day[0]) / (day[2] - day[0]) for c in cfg["cuts"]]
        fade = round(SCENE_H * 0.22)
        for label, (x0, y0, x1, y1) in variants:
            sw = x1 - x0
            full = resize_rgba(img.crop((x0, y0, x1, y1)), round(sw * s), SCENE_H)
            # Zemin bandı: ground_y'den aşağısı, üstü yumuşakça saydamlaşır; tüm genişlik döşenir
            gy = round((cfg["ground_y"] - day[1]) * s)
            ground = fade_edges(full.crop((0, gy, full.width, SCENE_H)), 0, 0, top=max(4, round((SCENE_H - gy) * 0.35)))
            ground.save(out / f"ground_{label}.png", optimize=True)
            meta["ground"] = {"w": ground.width, "h": ground.height}
            # Benzersiz parçalar: iki yanı yumuşak, yanyana bindirilerek dizilir
            xs = [0] + [round(r * full.width) for r in rel] + [full.width]
            segs = []
            for a, b in zip(xs, xs[1:]):
                seg = full.crop((max(0, a - fade // 2), 0, min(full.width, b + fade // 2), SCENE_H))
                segs.append(fade_edges(seg, fade, fade))
            atlas, rects = pack(segs)
            atlas.save(out / f"segs_{label}.png", optimize=True)
            meta["segments"] = rects
            meta["fade"] = fade
        meta["w"] = round((day[2] - day[0]) * s)

    # Parçalar: son bant
    pb = bands[-1]
    fr = frames_in_band(mask, pb, len(cfg["names"]), min_gap=14)
    if len(fr) != len(cfg["names"]):
        raise SystemExit(f"{name}: {len(fr)} parça bulundu, {len(cfg['names'])} bekleniyordu")
    parts = []
    for (x0, y0, x1, y1) in fr:
        crop = img.crop((x0, y0, x1, y1))
        parts.append(resize_rgba(crop, round((x1 - x0) * s), round((y1 - y0) * s)))
    atlas, rects = pack(parts)
    atlas.save(out / "parts.png", optimize=True)
    names = cfg["names"]
    skip = set(cfg.get("skip", []))
    caps_i = cfg["caps"] or ()
    props = [dict(r, name=n, fly=i in cfg["fly"]) for i, (n, r) in enumerate(zip(names, rects)) if i not in caps_i and n not in skip]
    meta.update(
        walk=round((cfg["walk_y"] - day[1]) / (day[3] - day[1]), 4),
        caps=[rects[cfg["caps"][0]], rects[cfg["caps"][1]]] if cfg["caps"] else [],
        props=props,
        extra={n: r for n, r in zip(names, rects) if n in skip},
    )
    if meta.get("pano"):
        meta["walk"] = cfg.get("pano_walk", 0.88)
    (out / "scene.json").write_text(json.dumps(meta, indent=1), encoding="utf-8")
    segs = len(meta.get("segments", []))
    print(f"  {name}: {mode}, gece={meta['night']}, {segs} parça, süs {len(props)}, yürüme {meta['walk']:.2f}")


# --------------------------------------------------------------------------- karakterler (uzay savaşçısı, futbol)

ACTORS = {
    "space_fighter": dict(
        ref_h=78,  # ilk satır (savaşçı) bu yüksekliğe ölçeklenir
        rows=[
            [("idle", 4)], [("walk", 6)], [("shoot", 4), ("hit", 2)], [("laser", 3), ("impact", 4)],
            [("a_walk", 4), ("a_die", 4)], [("b_fly", 4), ("b_die", 4)], [("c_walk", 4), ("c_die", 4)], [("boom", 6)],
        ],
    ),
    "football": dict(
        ref_h=72,
        rows=[
            [("red_run", 6)], [("red_kick", 4), ("red_cheer", 2)], [("blue_run", 6)], [("blue_kick", 4), ("blue_cheer", 2)],
            [("gk_idle", 2), ("gk_dive", 4), ("gk_catch", 2)], [("ref_run", 4), ("ref_whistle", 2)],
            [("ball", 4), ("ball_squash", 2), ("shadow", 1)], [("puff", 4), ("confetti", 4)],
        ],
    ),
    # Ortam karakterleri: kaynak yarı boyuta indirilir; ekrandaki boyu scene.rs belirler
    "galaxy": dict(
        src_scale=0.5,
        sources=[
            ("galaxy_animations", [[("_comet", 4)], [("_ufo", 6)], [("_astronaut", 6)], [("_shooting_star", 4)], [("_pulsar", 4)], [("whale", 8)]]),
            # İsteğe bağlı: yoksa atlanır
            ("space_ships", [[("cruiser", 4)], [("frigate", 4)], [("shuttle", 4)]]),
        ],
    ),
    # Birden çok kaynak tek atlasta birleşir; "_" ile başlayan animasyonlar atlanır
    "developer": dict(
        src_scale=0.5,
        sources=[
            ("developer_world", [[("_typing", 4)], [("_coffee", 4)], [("bug", 6)], [("_rocket", 6)], [("robot", 8)], [("_packet", 6)], [("_check", 4)]]),
            ("developer_workstations", [[("desk_a", 8)], [("desk_b", 8)], [("board", 8)], [("launch", 14)], [("drone", 6)], [("term", 12)]]),
        ],
    ),
    "construction": dict(
        src_scale=0.5,
        sources=[
            ("construction_site", [[("_worker", 8)], [("_hammer", 4)], [("wheelbarrow", 8)], [("_excavator", 6)], [("dump_truck", 4)], [("mixer", 4)], [("_crane", 6)], [("_welder", 4)]]),
            ("construction_machines", [[("excavator", 12)], [("crane", 12)], [("roller", 6)], [("paver", 6)], [("pump", 10)], [("tipper", 8)]]),
            ("construction_workers", [[("walk", 8)], [("shovel", 8)], [("plank", 8)], [("bricks", 8)], [("blueprint", 6)], [("sign", 6)]]),
        ],
    ),
}


def register(crops, lifts, ch):
    """Kareleri yatayda ilk kareye hizalar (alfa örtüşmesi en büyük kayma). Kutu ortasına göre
    hizalanınca uzanan kol, kalkan toz ya da büyüyen yığın gövdeyi kare kare oynatırdı."""
    def alpha(c, lift):
        a = np.zeros((ch, c.width), np.float32)
        al = np.asarray(c)[..., 3].astype(np.float32) / 255.0
        y = max(0, ch - 1 - lift - c.height)
        a[y:y + c.height] = al[: ch - y]
        return a
    base = alpha(crops[0], lifts[0])
    xs = [0]
    for c, lift in zip(crops[1:], lifts[1:]):
        b = alpha(c, lift)
        best, bx = -1.0, 0
        for dx in range(-max(base.shape[1], b.shape[1]) // 2, max(base.shape[1], b.shape[1]) // 2 + 1):
            # b'nin sol kenarı base'e göre dx'te
            a0, a1 = max(0, dx), min(base.shape[1], dx + b.shape[1])
            if a1 <= a0:
                continue
            sc = float((base[:, a0:a1] * b[:, a0 - dx:a1 - dx]).sum())
            if sc > best:
                best, bx = sc, dx
        xs.append(bx)
    return xs


def actor_sources(name: str, cfg: dict):
    return cfg.get("sources") or [(cfg.get("src", name), cfg["rows"])]


def build_actor(name: str, cfg: dict):
    found = []
    for src_name, rows in actor_sources(name, cfg):
        if not (GEN / "actors" / f"{src_name}.png").exists():
            print(f"  {name}: {src_name}.png yok, atlandı")
            continue
        img = key_magenta(Image.open(GEN / "actors" / f"{src_name}.png"))
        mask = alpha_mask(img)
        bands = row_bands(mask, len(rows))
        if len(bands) != len(rows):
            raise SystemExit(f"{name}/{src_name}: {len(bands)} satır, {len(rows)} bekleniyordu")
        for spec, band in zip(rows, bands):
            want = sum(n for _, n in spec)
            fr = frames_in_band(mask, band, want, min_gap=6)
            if len(fr) != want:
                raise SystemExit(f"{name}/{src_name}: satırda {len(fr)}/{want} kare ({spec})")
            found.append((img, spec, band, fr))
    s = cfg["src_scale"] if "src_scale" in cfg else cfg["ref_h"] / max(found[0][2][1] - f[1] for f in found[0][3])
    groups = []  # (ad, [kırpılmış], hücre w, h)
    for img, spec, band, fr in found:
        i = 0
        for anim, n in spec:
            frames = fr[i:i + n]
            i += n
            if anim.startswith("_"):
                continue
            ch = max(round((band[1] - f[1]) * s) for f in frames) + 2
            crops = [resize_rgba(img.crop((x0, y0, x1, y1)), round((x1 - x0) * s), round((y1 - y0) * s)) for (x0, y0, x1, y1) in frames]
            lifts = [round((band[1] - y1) * s) for (_, _, _, y1) in frames]
            if "sources" in cfg:
                xs = register(crops, lifts, ch)
            else:
                xs = [-c.width // 2 for c in crops]
            lo = min(xs)
            cw = max(x - lo + c.width for x, c in zip(xs, crops)) + 2
            cells = []
            for crop, lift, x in zip(crops, lifts, xs):
                cell = Image.new("RGBA", (cw, ch), (0, 0, 0, 0))
                ox = x - lo + 1 if "sources" in cfg else (cw - crop.width) // 2
                cell.alpha_composite(crop, (ox, max(0, ch - 1 - lift - crop.height)))
                cells.append(cell)
            groups.append((anim, cells, cw, ch))
    # Her animasyon atlasta bir satır
    W = max(len(c) * cw for _, c, cw, _ in groups)
    H = sum(ch for *_, ch in groups)
    atlas = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    meta, y = {}, 0
    for anim, cells, cw, ch in groups:
        for k, c in enumerate(cells):
            atlas.alpha_composite(c, (k * cw, y))
        meta[anim] = {"x": 0, "y": y, "w": cw, "h": ch, "frames": len(cells)}
        y += ch
    out = ROOT / "assets" / "actors"
    out.mkdir(parents=True, exist_ok=True)
    atlas.save(out / f"{name}.png", optimize=True)
    (out / f"{name}.json").write_text(json.dumps({"scale": 3, "anims": meta}, indent=1), encoding="utf-8")
    print(f"  {name}: atlas {W}x{H}, " + ", ".join(f"{a}={m['frames']}" for a, m in meta.items()))


def actors():
    only = sys.argv[2:] or None
    for name, cfg in ACTORS.items():
        if only and name not in only:
            continue
        if any((GEN / "actors" / f"{src}.png").exists() for src, _ in actor_sources(name, cfg)):
            build_actor(name, cfg)


def scenes():
    only = sys.argv[2:] or None
    for name, cfg in SCENES.items():
        if only and name not in only:
            continue
        src = cfg.get("pano_only", name)
        if (GEN / "scenes" / f"{src}.png").exists():
            build_scene(name, cfg)


if __name__ == "__main__":
    what = sys.argv[1] if len(sys.argv) > 1 else "pets"
    {"pets": pets, "scenes": scenes, "actors": actors}[what]()
