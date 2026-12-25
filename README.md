<p align="center">
  <img src="assets/taskbaroque_icon.png" width="140" alt="Taskbaroque logosu">
</p>

<h1 align="center">Taskbaroque</h1>

<p align="center">
  Windows 11 için hafif, tamamen özelleştirilebilir bir görev çubuğu.<br>
  Çentik, widget'lar, temalar ve çubuğun kenarında dolaşan bir evcil hayvan.
</p>

<p align="center">
  <a href="https://github.com/ahmetcdincer/taskbaroque/releases/latest"><b>⬇ İndir</b></a> ·
  <a href="README.en.md">English</a>
</p>

<p align="center">
  <img src="docs/images/desktop.png" alt="Taskbaroque masaüstünde">
</p>

---

## Neden Taskbaroque?

- **Hafif.** Rust ile, doğrudan Win32 ve Direct2D kullanılarak yazıldı. Tarayıcı motoru veya arka planda çalışan ağır bir çatı yok. Her şey tek bir `.exe` içinde.
- **Masaüstün bozulmaz.** Windows görev çubuğu yalnızca gizlenir, "otomatik gizle" ayarına dokunulmaz. Simgeler ve pencereler yerinden kaymaz.
- **Çoklu ekran.** Her ekranda ayrı bir çubuk olur. İstersen her çubuk sadece kendi ekranındaki pencereleri gösterir.
- **Güvenli çıkış.** Uygulamadan çıktığında Windows görev çubuğu hemen geri gelir.

## Kurulum

1. [Releases](https://github.com/ahmetcdincer/taskbaroque/releases/latest) sayfasından `Taskbaroque-Setup-x.y.z.exe` dosyasını indir.
2. Çalıştır. Yönetici izni gerekmez.
3. Kurulumda masaüstü kısayolu ve "Windows ile başlat" seçeneklerini işaretleyebilirsin.

Kaldırmak için **Ayarlar → Uygulamalar** bölümünden Taskbaroque'u seç. Ayarların silinmez; yeniden kurduğunda kaldığın yerden devam edersin.

> **Gereksinimler:** Windows 11, 64 bit.

---

## Özellikler

### Görev çubuğu

- **Yedi hazır düzen:** Görev çubuğu (Windows 11), Windows 10, Yüzen, Modüler, Dock, macOS (üstte menü çubuğu ve altta dock) ve Üst panel. Ayarlar → Görünüm'deki galeriden tek tıkla geçilir.
- **Büyütme.** macOS'teki gibi fare yaklaşınca simge ve komşuları büyür; büyütme oranı ayarlanabilir.
- **Gruplanan pencereler.** Aynı uygulamanın pencereleri tek simgede toplanır. Üzerine gelince canlı önizlemeler açılır; buradan istediğin pencereye geçebilir ya da pencereyi kapatabilirsin.
- **Sürükle ve bırak.** Bir dosyayı simgenin üzerinde tuttuğunda uygulama öne gelir. Birden fazla penceresi varsa önizlemeler açılır.
- **Sabitleme.** Uygulamaları çubuğa sabitleyebilirsin. Windows görev çubuğundaki sabitlemelerin ilk açılışta otomatik olarak alınır.
- **Sıralama.** Simgeleri sürükleyerek yerlerini değiştirebilirsin. Yeni açılan uygulamalar sağa eklenir, senin sıran korunur.
- **Sağ tık menüsü.** Uygulamanın kendi seçenekleri, son kullanılan dosyalar, Görev Yöneticisi, sabitleme ve gizleme bir arada.
- **Dikkat isteyen uygulamalar.** Bildirim gönderen bir uygulamanın simgesi turuncu yanar.
- **Rozetler.** Uygulamaların okunmamış sayısı rozetleri (Discord, Telegram, Outlook…) simgenin köşesinde görünür. Uygulamaya geçince rozet görüldü sayılır. İstemediğin uygulamanın rozetini sağ tık → "Rozeti gösterme" ile kapatabilirsin.
- **İlerleme çubuğu.** İndirmeler, dosya kopyalama ve kurulumlar düğmenin altında ince bir çubukla ilerler; duraklatılınca sarı, hata olunca kırmızı olur.
- **Bildirim alanı.** Tepsi simgeleri ve gizli simgeler paneli. Tek ve çift tıklama Windows'taki gibi çalışır.
- **Sağ blok.** Hava durumu, CPU ve RAM, pil, saat ve sanal masaüstü noktaları.
- **Kendi başlatıcın.** Başlat düğmesi, Windows menüsü yerine Taskbaroque başlatıcısını açabilir: arama, uygulamalar, tüm uygulamalar listesi ve güç düğmeleri. Başlat simgesini kendi görselinle değiştirebilirsin.
- **Klavye kısayolları.** `Win + 1…9` çubuktaki uygulamaları açar, `Alt + Boşluk` başlatıcıyı açar.
- **Tam ekran algılama.** Oyun veya video tam ekrandayken çubuk o ekranda kendini gizler.

### Çentik

Ekranın üstünde duran, üzerine gelince açılan bir panel. Müzik çalarken küçük ses çubukları hareket eder. Sesi değiştirdiğinde bir ses göstergesi, mikrofon veya kamera kullanıldığında bir uyarı belirir. Görünürlük seçenekleri: her zaman, medya çalarken, üzerine gelince ya da kapalı.

Çentik üst kenarda yatay, sol ya da sağ kenarda dikey durabilir. Konum kilidini açıp boş bir yerinden tutarak istediğin yere sürükleyebilirsin. Hangi sekmelerin görüneceğini Ayarlar → Çentik → **Sekmeler**'den seçersin.

| | |
|---|---|
| <img src="docs/images/notch-media.png" alt="Medya sekmesi"> | <img src="docs/images/notch-mixer.png" alt="Ses mikseri"> |
| **Medya:** Çalan şarkı, kapak, kontroller, takvim ve ağ hızı. | **Ses:** Her uygulamanın ses seviyesi ayrı ayrı. |
| <img src="docs/images/notch-quick.png" alt="Hızlı ayarlar"> | <img src="docs/images/notch-timer.png" alt="Zamanlayıcı"> |
| **Hızlı:** Odak modu, koyu tema, ses, mikrofon, Bluetooth, Wi-Fi, ekran alıntısı, renk seçici, yeni masaüstü ve kilitleme. | **Süre:** Hazır süreler ve Pomodoro zamanlayıcısı. |
| <img src="docs/images/notch-agent.png" alt="Agent sekmesi"> | <img src="docs/images/notch-history.png" alt="Bildirim geçmişi"> |
| **Agent:** Claude Code'un o an ne yaptığı, canlı olarak. | **Geçmiş:** Son bildirimler. Tıklayınca ilgili uygulamaya gider. |

**Agent onayları:** Claude Code bir komut ya da dosya değişikliği için izin istediğinde çentik açılır; hangi uygulamadan (Warp, VS Code…) ve hangi projeden geldiğini, ne yapmak istediğini gösterir. Terminale geçmeden **İzin ver** ya da **Reddet** diyebilir, **Terminalde yanıtla** ile kararı terminale bırakabilirsin. Süre dolarsa soru kendiliğinden terminale düşer.

<img src="docs/images/notch-approval.png" width="500" alt="Çentikte agent onayı">

Diğer sekmeler:

- **Ajanda:** Google veya Outlook takvimindeki etkinlikler (ICS bağlantısıyla).
- **GitHub:** Açık PR'lar ve CI durumu (`gh` CLI ile).
- **Pano:** Son kopyaladıkların.
- **Raf:** Dosyaları geçici olarak bırakabileceğin bir alan.
- **Ekran süresi:** Bugün hangi uygulamada ne kadar zaman geçirdiğin. Akşam kısa bir günlük özet gelir.

Bluetooth kulaklık ve fare gibi cihazların pil seviyesi de Hızlı sekmesinde görünür. Pil azaldığında uyarı gelir.

### Widget'lar

<img src="docs/images/widgets.png" width="520" alt="Widget'lar">

- **Saat ve takvim**
- **Hava durumu** (Open-Meteo, API anahtarı gerekmez)
- **Medya:** Kapak resmi ve kontroller.
- **Sistem monitörü:** CPU, RAM, disk, ağ ve 60 saniyelik grafik.
- **Yapışkan not:** İçine tıklayıp yaz, otomatik kaydedilir. Sarı, pembe, yeşil, mavi, mor ya da tema rengi.
- **Yapılacaklar:** Görev ekle, işaretle, düzenle, sil. Tamamlananları tek tıkla temizle.
- **Döviz, altın ve kripto:** Dolar, Euro, gram altın, Bitcoin, Ethereum ve daha fazlası; günlük değişimle. API anahtarı gerekmez.
- **Fotoğraf çerçevesi:** Seçtiğin klasördeki fotoğrafları sırayla gösterir.
- **GitHub:** Açık pull request'lerin ve CI durumları (gh CLI ile).

**Çubuğun yanında widget:** Saat, hava durumu, medya, sistem, piyasalar ve GitHub widget'larını çubukla aynı yükseklikte, çubuğun soluna ya da sağına koyabilirsin; manzara yanından devam eder. Ayarlar → Widget'lar → **Çubuğun solu / sağı**. Tam genişlik görünümünde gösterilmez.

**Kenar paneli:** Fareyi ekranın sağ kenarının ortasına götürüp biraz beklersen (ya da Win+Alt+Sağ) yandan bir panel açılır: saat ve hava, hızlı işlemler, Spotify/medya kontrolleri, favoriler, sistem, GitHub PR'ları, son VS Code projeleri ve hızlı not. Favorilere dosya, klasör ya da program sürükleyebilir, + ile ekleyebilir, çubuktaki ya da başlatıcıdaki bir uygulamaya sağ tıklayıp **Kenar paneline ekle** diyebilirsin. Sağ tık › **Gruba taşı** ile favorileri gruplara ayırırsın. GitHub ve VS Code bölümleri başlıklarına tıklayınca küçülüp büyür. VS Code projesine tıklayınca proje açılır; zaten açıksa o pencere öne gelir. Bölümler Ayarlar → Widget'lar → **Bölümler**'den seçilir.

<img src="docs/images/panel.png" width="400" alt="Kenar paneli">

Widget'ları sürükleyerek taşıyabilir, başka bir ekrana götürebilir ve yerlerine kilitleyebilirsin. Konumları otomatik kaydedilir.

### Evcil hayvan

Çubuğun yanında dolaşan pixel art bir karakter. Yürür, koşar, zıplar, uyur; fareyle tutup taşıyabilir, üzerine gelip sevebilirsin. Ayarlar → Manzara ve pet → **Karakter**'den seç.

<img src="docs/images/pets-walk.gif" alt="Petler yürürken">

**Bukalemun, Ateş böceği, Tilki, Kirpi, Köpek, Turuncu kedi, Siyah kedi, Gri kedi, Kurt köpeği, Lastik ördek** ve **Papağan**. Her birinin kendine özgü bir hareketi var: tilki atılır, kirpi top olup yuvarlanır, kedi gerinir, kurt köpeği uluyor…

<img src="docs/images/pets-special.gif" alt="Petlerin özel hareketleri">

İlk beş pet için klasik çizimler de duruyor: Ayarlar → Manzara ve pet → **Pixel art** kapalı.

### Manzaralar

Çubuğun iki yanı pixel art bir manzara olabilir; pet onun zemininde yürür. Ayarlar → Manzara ve pet → **Manzara**'dan seç. Her manzarada önemli yerler (camiler, Dünya, kulübe…) yalnızca **bir kez** görünür ve çubuğun iki yanına paylaştırılır; hiçbir şey tekrar etmez. Gece 20:00–06:00 arası, gece hâli olan manzaralar kendiliğinden değişir.

Aşağıdaki görsellerde üst satır çubuğun **solu**, alt satır **sağıdır**.

**İstanbul** — vapur, Ayasofya, Sultanahmet, Galata Kulesi, Boğaz Köprüsü

<img src="docs/images/scene-istanbul.png" alt="İstanbul manzarası">

<details><summary>Gece</summary>

<img src="docs/images/scene-istanbul-night.png" alt="İstanbul gece">
</details>

**Antalya** — gulet, Düden Şelalesi, Kaleiçi ve Yivli Minare, Hadrian Kapısı, Konyaaltı

<img src="docs/images/scene-antalya.png" alt="Antalya manzarası">

<details><summary>Gece</summary>

<img src="docs/images/scene-antalya-night.png" alt="Antalya gece">
</details>

**Dağlar** — çam ormanı ve geyikler, karlı zirve ve göl, şelale, kütük kulübe, çayırlar

<img src="docs/images/scene-mountains.png" alt="Dağ manzarası">

<details><summary>Gece</summary>

<img src="docs/images/scene-mountains-night.png" alt="Dağlar gece">
</details>

**Karlı köy** — fenerli orman, ışıklı kulübe, donmuş gölet, köy meydanı, şapel

<img src="docs/images/scene-winter_cozy.png" alt="Karlı köy manzarası">

**Ay** — kraterler, doğan Dünya, ay üssü, iniş aracı ve gezici

<img src="docs/images/scene-moon.png" alt="Ay manzarası">

**Uzay** — bulutsu, halkalı gezegen, uzay istasyonu, asteroit kuşağı, galaksi

<img src="docs/images/scene-space.png" alt="Uzay manzarası">

**Stadyum** — dolu tribünler, iki kale, gece maçında projektörler

<img src="docs/images/scene-stadium.png" alt="Stadyum manzarası">

<details><summary>Gece</summary>

<img src="docs/images/scene-stadium-night.png" alt="Stadyum gece">
</details>

**Yol** — tünelli yol; zaman zaman bir araba geçer, bir tünele girip diğerinden çıkar.

#### Hareketli manzaralar

Bu üç manzara hiç durmaz; her şey yavaş ve sakin hareket eder, ani beliren ya da hızla tekrar eden bir şey yoktur. Karakterleri Ayarlar → Manzara ve pet → **Hareketli karakterler**'den kapatabilirsin.

**Galaksi** — sarmal galaksi, bulutsu ve kara deliğin ışık diski kendi eksenlerinde yavaşça döner; halkalı gezegenin yüzeyi akar. Uzay gemileri hiper uzaydan çıkıp süzülür, sonra yeniden atlar. Arada bir kayan yıldız geçer, uzay balinaları yüzer.

<img src="docs/images/scene-galaxy.gif" alt="Galaksi manzarası">

**Yazılım dünyası** — sunucu odası, ofiste çalışan yazılımcılar, terminalde akan kodlar, yerleşkede kalkışa hazırlanan roket. Robotlar ve böcekler yürür, dronlar uçar.

<img src="docs/images/scene-developer.gif" alt="Yazılım dünyası manzarası">

**İnşaat alanı** — kepçe kazar, vinç yük taşır, silindir ve asfalt makinesi yolu yapar, damperli kamyon boşaltır, beton pompası çalışır. İşçiler kürek sallar, tuğla diker, tahta taşır; kamyonlar ve el arabaları gelip gider.

<img src="docs/images/scene-construction.gif" alt="İnşaat alanı manzarası">

#### Sahneler

Bazı manzaralarda arada bir kısa bir sahne oynar (işlemciyi yormamak için 25–70 saniyede bir):

- **Ay ve Uzay — uzay savaşı:** Bir savaşçı gelir, karşıdan uzaylılar yaklaşır, savaşçı lazerle ateş eder, vurulanlar patlar.

  <img src="docs/images/show-space.gif" alt="Uzay savaşı karakterleri">

- **Stadyum — gol atağı:** Bir oyuncu topu sürer, rakip peşine düşer, kaleci atlar ama yetişemez; gol olunca konfeti patlar.

  <img src="docs/images/show-football.gif" alt="Futbol karakterleri">

Sahneleri Ayarlar → Manzara ve pet'teki **Uzay savaşı / Futbol maçı** seçeneğinden kapatabilirsin.

### Temalar

16 hazır tema: Gece mavisi, Aydınlık, Aurora, Buzlu cam, Neon, Orman, Fırçalı metal, Retro piksel, Pastel, Minimal, Gün batımı, Siyah (AMOLED) ve siyahtan geçişli dört koyu tema: Obsidyen, Gece yarısı, Mürdüm ve Kor. Vurgu, çubuk ve yazı rengini kendin seçebilir ya da vurgu rengini duvar kağıdından aldırabilirsin.

### Bildirimler

Taskbaroque, terminalde ve kod editöründe çalışan araçlardan bildirim alıp çentikte gösterebilir. Bildirime tıkladığında ilgili pencere öne gelir.

**Claude Code:** Taskbaroque açılırken Claude Code hook'larını `%USERPROFILE%\.claude\settings.json` dosyasına kendisi ekler. Önce dosyanın yedeğini alır, başka araçların hook'larına dokunmaz. Çentik çalışan, onay bekleyen ve biten oturumları gösterir; terminali (Warp dahil) öne getirmek için oturuma tıkla. Claude Code ayarları oturum açılırken okuduğundan, açık oturumları bir kez yeniden başlat.

**Sesler:** Ayarlar → **Bildirimler**'den ses türünü seç: Melodi, Yumuşak, Zil, Retro (8-bit), Windows sesleri ya da kendi `.wav` dosyan. Ses seviyesini ayarla; görev bitince, onay beklerken ve hata olunca çalıp çalmayacağını ayrı ayrı seç.

Elle eklemek istersen hook'lar şöyle görünür (`<kullanıcı>` yerine kendi kullanıcı adını yaz):

```json
{
  "hooks": {
    "UserPromptSubmit":   [{ "hooks": [{ "type": "command", "command": "\"C:/Users/<kullanıcı>/AppData/Local/Programs/Taskbaroque/taskbaroque.exe\" --hook", "timeout": 10 }] }],
    "PreToolUse":         [{ "hooks": [{ "type": "command", "command": "\"C:/Users/<kullanıcı>/AppData/Local/Programs/Taskbaroque/taskbaroque.exe\" --hook", "timeout": 10 }] }],
    "PostToolUse":        [{ "hooks": [{ "type": "command", "command": "\"C:/Users/<kullanıcı>/AppData/Local/Programs/Taskbaroque/taskbaroque.exe\" --hook", "timeout": 10 }] }],
    "PostToolUseFailure": [{ "hooks": [{ "type": "command", "command": "\"C:/Users/<kullanıcı>/AppData/Local/Programs/Taskbaroque/taskbaroque.exe\" --hook", "timeout": 10 }] }],
    "PermissionRequest":  [{ "hooks": [{ "type": "command", "command": "\"C:/Users/<kullanıcı>/AppData/Local/Programs/Taskbaroque/taskbaroque.exe\" --hook", "timeout": 10 }] }],
    "Notification":       [{ "hooks": [{ "type": "command", "command": "\"C:/Users/<kullanıcı>/AppData/Local/Programs/Taskbaroque/taskbaroque.exe\" --hook", "timeout": 10 }] }],
    "Stop":               [{ "hooks": [{ "type": "command", "command": "\"C:/Users/<kullanıcı>/AppData/Local/Programs/Taskbaroque/taskbaroque.exe\" --hook", "timeout": 10 }] }],
    "StopFailure":        [{ "hooks": [{ "type": "command", "command": "\"C:/Users/<kullanıcı>/AppData/Local/Programs/Taskbaroque/taskbaroque.exe\" --hook", "timeout": 10 }] }],
    "SessionEnd":         [{ "hooks": [{ "type": "command", "command": "\"C:/Users/<kullanıcı>/AppData/Local/Programs/Taskbaroque/taskbaroque.exe\" --hook", "timeout": 10 }] }]
  }
}
```

Uygulamayı güncellediğinde veya başka bir klasöre kurduğunda bu yollar otomatik olarak düzeltilir. Kaldırdığında hook'lar da temizlenir.

**Kendi komutların:** Herhangi bir betikten bildirim gönderebilirsin:

```powershell
taskbaroque.exe --notify "Derleme bitti" --title "Warp" --sound
```

---

## Ayarlar

Ayarlar penceresini açmak için çubuğa sağ tıklayıp **Ayarlar**'ı seç. Her şey buradan değiştirilebilir ve değişiklikler anında uygulanır. Ayarlar konularına göre gruplanmıştır; bir ayara bağlı seçenekler yalnızca o ayar açıkken görünür.

| | |
|---|---|
| <img src="docs/images/settings-appearance.png" alt="Görünüm ayarları"> | <img src="docs/images/settings-taskbar.png" alt="Görev çubuğu ayarları"> |
| <img src="docs/images/settings-notch.png" alt="Çentik ayarları"> | <img src="docs/images/settings-scenery.png" alt="Manzara ve pet ayarları"> |
| <img src="docs/images/settings-widgets.png" alt="Widget ayarları"> | <img src="docs/images/settings-notifications.png" alt="Bildirim ayarları"> |
| <img src="docs/images/settings-general.png" alt="Genel ayarlar"> | |

Gelişmiş ayarlar `%APPDATA%\Taskbaroque\config.toml` dosyasında durur. Dosyayı kaydettiğin anda değişiklikler uygulanır. `[themes.isim]` bölümüyle kendi temanı da tanımlayabilirsin.

Arayüz Türkçe ve İngilizce dillerini destekler.

---

## Sorun giderme

- **Windows görev çubuğu geri gelmedi:** Uygulama zorla kapatıldıysa `taskbaroque.exe --restore` komutunu çalıştır.
- **Bir tepsi simgesi açılmıyor:** Bazı uygulamalar yalnızca çift tıklamayla açılır; simgeye çift tıkla.
- **Ayar dosyası bozuldu:** Taskbaroque son sorunsuz ayarlarınla (`config.last-good.toml`) açılır ve seni uyarır; `config.toml`'u düzeltince değişiklikler hemen uygulanır.
- **Bir hata bildirmek istiyorum:** `%APPDATA%\Taskbaroque\crash.log` dosyasını hata kaydına ekle; program içindeki hatalar buraya tarihleriyle yazılır.

## Kaynaktan derleme

```powershell
cargo build --release
target\release\taskbaroque.exe
```

Simgenin exe'ye gömülmesi için `windres` (MinGW) gerekir. Kurulum dosyası [Inno Setup 6](https://jrsoftware.org/isinfo.php) ile oluşturulur:

```powershell
ISCC.exe installer\taskbaroque.iss
```

`main` dalına yapılan her push, GitHub Actions üzerinden otomatik olarak yeni bir sürüm yayınlar.

## Lisans

[LICENSE](LICENSE) dosyasına bak.
