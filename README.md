# FrameMD

<p align="center">
  <strong>Oyunların neden takıldığını tahmin etme — tek ekranda net gör.</strong><br/>
  <strong>Stop guessing why your games stutter — see the real reason in seconds.</strong>
</p>

<p align="center">
  <a href="#-türkçe--framemd-nedir"><strong>🇹🇷 Türkçe Anlatım</strong></a> ·
  <a href="#-english--what-is-framemd"><strong>🇬🇧 English Guide</strong></a> ·
  <a href="#-ekran-görüntüleri--screenshots"><strong>📸 Ekran Görüntüleri</strong></a> ·
  <a href="#-geliştiriciler-için--build-from-source"><strong>🛠️ Geliştiriciler İçin</strong></a>
</p>

<p align="center">
  <a href="https://github.com/SahinBatu04/framemd/actions/workflows/ci.yml"><img src="https://github.com/SahinBatu04/framemd/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue.svg" alt="License" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%2F%2011%20x64-0078D6.svg" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/version-v0.2.1-f59e0b.svg" alt="v0.2.1" />
  <a href="docs/DIAGNOSTIC_RULES.md"><img src="https://img.shields.io/badge/rules-17%20deterministic-2ea043.svg" alt="17 Diagnostic Rules" /></a>
  <img src="https://img.shields.io/badge/injection-Zero%20Hooks%20%2F%20Read--Only-16a34a.svg" alt="Zero Injection" />
</p>

---

## 📸 Ekran Görüntüleri / Screenshots

<table>
  <tr>
    <td align="center"><strong>Koyu Mod (Pit Duvarı Kehribarı) · Dark Mode</strong></td>
    <td align="center"><strong>Açık Mod (İskandinav Arduvaz) · Light Mode</strong></td>
  </tr>
  <tr>
    <td><img src="docs/assets/dashboard-dark.png" alt="FrameMD Dark Mode Live Dashboard" /></td>
    <td><img src="docs/assets/dashboard-light.png" alt="FrameMD Light Mode Live Dashboard" /></td>
  </tr>
</table>

---

## 🇹🇷 Türkçe — FrameMD Nedir?

Oyun oynarken anlık donma, FPS düşüşü veya takılma yaşadığında genelde aklına aynı soru gelir:
> *"Sorun ekran kartımda mı, işlemcim çok mu ısınıyor, VRAM mi doldu, yoksa sorun tamamen Wi-Fi / internette mi?"*

**FrameMD**, bilgisayarını yormadan (**%1'den az CPU**, **~70 MB RAM**) arka planda çalışan, karmaşık grafiklerle kafanı karıştırmadan sana **sade ve net çözümler sunan** ücretsiz ve açık kaynaklı bir Windows oyun performans doktorudur.

İster sadece *"Oynum akıcı mı, neyi değiştirirsem düzelir?"* diye bakan günlük bir oyuncu ol (**Basit Mod**), ister kare süresi (frame-time), GPU meşguliyeti ve ping eğrilerini milisaniye milisaniye incelemek isteyen bir teknoloji meraklısı (**Detaylı Mod**) — tek tıkla ikisi arasında geçiş yapabilirsin.

### ✨ Neler Yapabilirsin?

- **🖥️ Canlı Bilgisayar Durumu (Ana Sayfa):** Uygulamayı açtığın an işlemci ve ekran kartı sıcaklığını/kullanımını (**NVIDIA, AMD ve Intel** destekli), VRAM doluluğunu, RAM/disk durumunu, **ev modemi + dış internet pingini (Jitter & Paket Kaybı)** ve sistem çalışma süresini canlı izle.
- **📡 FPS mi, Ev Wi-Fi'ı mı, İnternet (ISP) mi?:** FrameMD aynı anda hem evindeki modeme hem dış sunucuya (varsayılan `1.1.1.1`) saniyede bir küçük bir pasif ping atar. Böylece oyundaki takılmanın bilgisayarından mı, evdeki Wi-Fi'dan mı, yoksa internet sağlayıcından mı kaynaklandığını net olarak ayırır.
- **⚑ Oyun İçi `Alt+F11` "Şu An Takıldı!" Tuşu:** Oyunun ortasında takılma hissettiğin an Alt+Tab yapmadan **`Alt+F11`**'e bas. Yumuşak bir onay sesiyle o anı işaretler; maç bittiğinde rapor grafiğinin üstünde bayrak koyup o saniyede *FPS'in mi düştüğünü yoksa pingin mi fırladığını* tek cümleyle söyler.
- **🎛️ Hangi Grafik Ayarı FPS'i Öldürüyor? (15 Oyun + Evrensel Rehber):** *Oyunlarım* sekmesinde **LoL, TFT, VALORANT, CS2, Dying Light: The Beast / DL2, Cyberpunk 2077, GTA V, RDR2, Fortnite, Apex Legends, PUBG, The Witcher 3, Elden Ring, Call of Duty / Warzone, Minecraft** ve diğer tüm oyunlar için her ayarın **CPU / GPU / VRAM yükünü**, görsel kaybını ve tahmini FPS kazancını gör. Üstelik son oyunundaki darboğaza göre seni uyarır (*örneğin işlemci darboğazındaysan sadece ekran kartını etkileyen ayarı kısmanın işe yaramayacağını söyler*).
- **⚖️ Önce / Sonra (A/B) Karşılaştırma & Kişisel Rozet:** Bir ayarı değiştirmeden önce ve sonra iki ölçüm al; tek tıkla **Son 2 Oturumu Karşılaştır** diyerek gerçek FPS, %1 Low ve sıcaklık farkını üst üste grafikle gör ve o ayarın kartına **"Senin PC'nde Ölçüldü"** rozetini kaydet.
- **🖼️ Tek Tıkla Güvenli Paylaşım (PNG Kart & HTML Rapor):** Kullanıcı adını, bilgisayar adını veya kişisel dosya yollarını **asla içermeyen** şık bir `1200×675` özet görseli veya internetsiz açılan HTML rapor kaydet.
- **🎨 10 Yüksek Kontrastlı Renk Paleti & Koyu / Açık Mod:** Üst çubuktaki `☀ / ☾` tuşuyla tek tıkta Koyu/Açık tema değiştir; Ayarlar'dan 10 okunaklı renk paletinden dilediğini seç (grafikler dahil anında uyum sağlar).

### ⚡ 30 Saniyede Başla

1. [Releases](../../releases) sayfasından **`FrameMD.exe`** dosyasını indir (kurulum gerektirmez, tek dosyadır).
2. `FrameMD.exe`'yi aç — bilgisayarının canlı sağlığını anında gör.
3. Oyuna gir ve:
   - **`Alt+F10`** → Canlı performans kaydını başlat / bitir.
   - **`Alt+F11`** → Oyun içinde takılma hissettiğin anı işaretle.
4. Maç bitince **Oturum Raporu** sekmesinde `0–100` Akıcılık Puanını ve *"Neden Olur / Ne Yapabilirsin?"* önerilerini gör.

### 🛡️ Hile Koruma (Anti-Cheat) ve Gizlilik Yaklaşımımız

FrameMD **oyunların içine asla müdahale etmeyecek** şekilde tasarlandı:
- Oyun belleğini okumaz veya yazmaz (`ReadProcessMemory` / `WriteProcessMemory` **yok**).
- Oyunların içine DLL enjekte etmez, ekran üstü katman (overlay) veya klavye kancası (`SetWindowsHookEx`) **kurmaz**.
- Riskli veya imzasız çekirdek sürücüsü (`WinRing0.sys`, `RTCore64.sys`) **yüklemez**.
- Yalnızca Windows'un kendi salt-okunur performans sayaçlarını (`PDH`, `DXGI`, `iphlpapi.dll`), resmi ekran kartı arayüzlerini ve SHA-256 doğrulamalı **Intel PresentMon v2.6.0** ETW aracını kullanır.

> **Dürüst Not:** Hiçbir üçüncü parti yazılım, hile koruma üreticileri (Riot Vanguard, Easy Anti-Cheat, BattlEye, FACEIT vb.) adına resmi "ban garantisi" veremez; çünkü anti-cheat politikaları zamanla değişebilir. FrameMD'nin sıfır enjeksiyonlu mimarisi ve bağımsız denetim komutları için [docs/ANTICHEAT.md](docs/ANTICHEAT.md) dosyasına göz atabilir, arka plan izleyicisini dilediğin an Ayarlar'dan kapatabilirsin.

---

## 🇬🇧 English — What is FrameMD?

Whenever a game freezes, stutters, or drops frames, every PC gamer asks the same question:
> *"Is it my GPU, is my CPU overheating, did I run out of VRAM, or is my Wi-Fi / internet lagging?"*

**FrameMD** is a free, open-source, passive Windows game performance doctor (**< 1% CPU**, **~70 MB RAM**) that turns raw hardware, frame-time, and network telemetry into **plain-English answers and actionable fixes** — with zero confusing jargon unless you want it.

Start in **Simple Mode** for a friendly `0–100` Smoothness Score and clear next steps, or toggle **Detailed Mode** in one click for millisecond frame-time oscilloscopes, GPU busy timing, and ping overlays.

### ✨ Highlights

- **🖥️ Live PC Health Dashboard:** See live CPU & GPU load/temps (**NVIDIA, AMD & Intel GPUs**), VRAM usage, RAM & disk activity, **dual-target ping (Home Router + External Host, Jitter & Packet Loss)**, FrameMD's own resource footprint, and system uptime the moment you open the app.
- **📡 Separate FPS Drops vs. Home Wi-Fi vs. Internet (ISP) Lag:** Passive user-mode Win32 ICMP probes (`iphlpapi.dll`, 1 Hz, 32 bytes, zero elevation) monitor both your auto-discovered home router and an external target (default `1.1.1.1`) so FrameMD tells you clearly whether a hitch was hardware, your local Wi-Fi, or your ISP.
- **⚑ In-Game `Alt+F11` "Stutter Right Now!" Bookmark:** Feel a hitch mid-match? Tap **`Alt+F11`** (optional gentle confirmation beep, zero Alt+Tab). FrameMD inspects the `±1.5 s` window around each mark, pins clickable flags directly on your report chart, and tells you whether it was **FPS/Hardware**, **Wi-Fi/Router**, **ISP/Internet**, or **Both**.
- **🎛️ Graphics Settings Impact Guide (15 Popular Games + Universal 12-Setting Guide):** Inside *My Games*, check CPU / GPU / VRAM load, visual quality trade-offs, and realistic FPS gain ranges for **LoL, TFT, VALORANT, CS2, Dying Light: The Beast / DL2, Cyberpunk 2077, GTA V, RDR2, Fortnite, Apex Legends, PUBG, The Witcher 3, Elden Ring, Call of Duty / Warzone, Minecraft**, plus a 12-setting universal guide for every other game. Recommendations automatically adapt to your last session's real bottleneck (GPU-bound vs. CPU-bound vs. VRAM-limited).
- **⚖️ Before / After (A/B) Session Comparison & Personal PC Badge:** Tweak a setting, record a quick follow-up session, and click **Compare Last 2 Sessions** for side-by-side FPS / 1% Low / thermal deltas, a normalized `0% → 100%` FPS overlay chart, and a persistent *"Measured on Your PC"* badge on that setting.
- **🖼️ One-Click PII-Free Sharing (PNG Card & Offline HTML Report):** Export a clean `1200×675` summary card or self-contained HTML+SVG report — zero Windows usernames, hostnames, or personal folder paths ever leave your PC.
- **🎨 Dark / Light Mode & 10 High-Contrast Palettes:** Toggle Dark/Light mode in one click (`☀ / ☾`) and pick from 10 WCAG 2.2 AA `oklch()` palettes in Settings — every Canvas chart adapts live.

### ⚡ 30-Second Quick Start

1. Download **`FrameMD.exe`** and **`SHA256SUMS.txt`** from [GitHub Releases](../../releases) (portable single-file executable, no installer).
2. Optional checksum check in PowerShell:
   ```powershell
   (Get-FileHash .\FrameMD.exe -Algorithm SHA256).Hash.ToLower()
   ```
3. Launch `FrameMD.exe`, jump into your game, and use:
   - **`Alt+F10`** — Start / stop live performance recording.
   - **`Alt+F11`** — Drop a stutter bookmark the instant you feel a hitch.
4. Open **Session Report** after playing to see your `0–100` score, bottleneck profile, and step-by-step fixes.

### 🛡️ Anti-Cheat & Privacy Stance

FrameMD is built strictly around **read-only, zero-injection Windows APIs**:
- **Never** calls `ReadProcessMemory`, `WriteProcessMemory`, `VirtualAllocEx`, `CreateRemoteThread`, or `SetWindowsHookEx`.
- **Never** injects DLLs, swapchain hooks, in-game overlays, or unsigned/vulnerable kernel drivers (`WinRing0.sys`, `RTCore64.sys`).
- Uses standard OS telemetry (`PDH`, `NtQuerySystemInformation`, `DXGI`, `D3DKMTQueryAdapterInfo`, user-mode `iphlpapi.dll`, dynamic official `nvml.dll`, and SHA-256 verified **Intel PresentMon v2.6.0** ETW).
- **Honest Disclosure:** No third-party app can offer an official anti-cheat whitelist guarantee (Riot Vanguard, EAC, BattlEye, FACEIT, etc. can change heuristics anytime). Static PE import checks prove only what FrameMD does *not* import. See [docs/ANTICHEAT.md](docs/ANTICHEAT.md) and toggle the background watcher anytime in Settings.

> [!NOTE]
> **Correlation ≠ Causation:** FrameMD highlights hardware, process, or network anomalies that *co-occurred* with frame-time spikes alongside deterministic OS checks; it does not claim formal causal proof for every hitch. See [docs/DIAGNOSTIC_RULES.md](docs/DIAGNOSTIC_RULES.md) and [docs/VALIDATION.md](docs/VALIDATION.md).

---

## 🛠️ Geliştiriciler İçin / Build from Source

### Gereksinimler / Prerequisites (Windows 10 / 11 x64)
- **Rust stable** (`x86_64-pc-windows-msvc` önerilir; MSYS2 UCRT64 `x86_64-pc-windows-gnu` de desteklenir)
- **Node.js 22 LTS** & `npm`
- **Microsoft Edge WebView2 Runtime** (Windows 11'de hazır gelir)

### Derleme ve Test / Build & Verification
```powershell
# 1. Svelte 5 arayüzünü derle / Build Svelte 5 frontend
cd app
npm ci
npm run check
npm run build
cd ..

# 2. Rust format, linter ve 64 birim/entegrasyon testini çalıştır
cargo fmt --all -- --check
cargo clippy --workspace --exclude framemd-launcher --all-targets -- -D warnings
cargo test --workspace --exclude framemd-launcher

# 3. (İsteğe bağlı) Taşınabilir tek-dosya FrameMD.exe derle (Intel PresentMon v2.6.0 gerektirir)
New-Item -ItemType Directory -Force -Path sidecar | Out-Null
Invoke-WebRequest "https://github.com/GameTechDev/PresentMon/releases/download/v2.6.0/PresentMon-2.6.0-x64.exe" -OutFile "sidecar/PresentMon-2.6.0-x64.exe"
.\scripts\build_release.ps1 -SkipFrontend
```

### 📚 Teknik Dokümantasyon / Documentation
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — Mimari, IPC güvenliği ve PresentMon politikası / Architecture & IPC security
- [docs/DIAGNOSTIC_RULES.md](docs/DIAGNOSTIC_RULES.md) — Otomatik senkronlu 17 teşhis kuralı / 17 deterministic rules spec
- [docs/ANTICHEAT.md](docs/ANTICHEAT.md) — Pasif telemetri sınırları & PE IAT denetimi / Anti-cheat boundaries
- [docs/VALIDATION.md](docs/VALIDATION.md) — Doğrulama deneyleri ve karışıklık matrisi / Validation suite
- [docs/BENCHMARK_COMPARISON.md](docs/BENCHMARK_COMPARISON.md) — PresentMon çapraz doğrulama & araç kıyaslaması
- [docs/TESTING_GUIDE.md](docs/TESTING_GUIDE.md) — Çoklu PC test protokolü / Multi-PC testing guide
- [CHANGELOG.md](CHANGELOG.md) · [CONTRIBUTING.md](CONTRIBUTING.md) · [SECURITY.md](SECURITY.md)

### Lisans / License
Apache License 2.0 — Copyright 2026 FrameMD Contributors. See [LICENSE](LICENSE).
