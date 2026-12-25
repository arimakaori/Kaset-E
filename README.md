# Kaset

Pemutar musik pribadi *local-first* untuk **Desktop (Windows)** dan **Android**. Cari lagu dari YouTube Music maupun YouTube, putar tanpa iklan dengan startup instan, kelola antrean, baca lirik tersinkronisasi, pantau statistik dengar, dan sinkronkan koleksi lintas perangkat secara opsional.

Status: **aktif dikembangkan di `main`**. Desktop (GPUI) dan Android (Jetpack Compose + Media3) sama-sama berjalan sebagai UI native di atas domain Rust bersama (`kaset-core`).

---

## Unduh & Instalasi

Rilis resmi tersedia di halaman [GitHub Releases](https://github.com/Greeezzz/Kaset-E/releases):

- **Windows (x64 Installer):** Unduh `Kaset-Setup-x.y.z-x64.exe` lalu jalankan. Installer memasang aplikasi secara per-user ke `%LocalAppData%\Programs\Kaset` (tanpa perlu izin Administrator) dengan shortcut Start Menu yang bersih.
  - *Catatan Windows SmartScreen:* Karena binary open-source belum memakai sertifikat *code-signing* komersial, Windows Defender SmartScreen dapat menampilkan peringatan saat pertama kali dibuka. Klik **More info → Run anyway** untuk melanjutkan.
- **Windows (x64 Portabel):** Unduh `Kaset-Portable-x.y.z-x64.zip`, ekstrak ke folder mana saja, dan jalankan `kaset-desktop.exe`.
- **Android (arm64-v8a):** Unduh `Kaset-x.y.z-arm64.apk`, buka file APK di perangkat, dan aktifkan izin **Install unknown apps** untuk browser/file manager yang dipakai.
- **Verifikasi Checksum:** Seluruh aset rilis disertai berkas `SHA256SUMS.txt` untuk memverifikasi keutuhan berkas setelah diunduh:
  ```powershell
  Get-FileHash Kaset-Setup-x.y.z-x64.exe -Algorithm SHA256
  ```

---

## Fitur Utama

- **Arsitektur Native Bersama:** Domain inti di `crates/kaset-core` menggerakkan klien desktop native **Rust + GPUI** (`crates/kaset-desktop`) dan klien Android native **Kotlin + Jetpack Compose + Media3/ExoPlayer** (`android-native` lewat UniFFI `crates/kaset-android-ffi`).
- **Streaming Cepat & Sparse Seek:** Buffer *sliding-window* berbasis halaman (~3 menit *read-ahead*) menghasilkan startup putar 1–2 detik, lengkap dengan *instant `sidx` sparse seek* pada stream fMP4 tanpa menunggu seluruh berkas selesai diunduh.
- **Pencarian Indie & Artis Underrated:** Pencarian paralel YouTube Music `Songs + Videos` dengan *smart fallback* ke YouTube reguler dan perankingan relevansi, sehingga lagu rilisan independen / self-upload tetap mudah ditemukan.
- **Sync Playlist "YouTube Liked":** Otorisasi Google OAuth (`youtube.readonly`) sekali klik di Desktop maupun Android untuk menarik daftar lagu yang disukai (`LL`) ke playlist lokal `"YouTube Liked"`, dengan toggle filter kategori Musik opsional serta adopsi playlist otomatis lintas perangkat via Supabase.
- **Antarmuka Tactical / Industrial & Mode Offline:** Sidebar kiri *resizable* dengan persistensi lebar, context menu ringkas + klik kanan baris lagu, editor cover (Auto Mosaik / Custom / Generatif) & bio playlist, riwayat & statistik dengar, serta unduhan offline penuh dengan SQLite lokal.

---

## Struktur Proyek

| Bagian | Isi | Status |
|--------|-----|--------|
| `crates/kaset-core` | Domain Rust: audio proxy, antrean (`QueueManager`), resolver InnerTube + `yt-dlp`, katalog YouTube Music + fallback YouTube, lirik LRCLIB + romanisasi, SQLite (`rusqlite`), cover art, impor playlist & YouTube Liked, prefetch, auth & sync Supabase | **Core bersama** |
| `crates/kaset-desktop` | UI desktop native **Rust + GPUI** (tanpa webview) | **Desktop aktif** |
| `crates/kaset-android-ffi` | Jembatan **UniFFI** → binding Kotlin (`kasetcore/kaset_android_ffi.kt`) | **Android aktif** |
| `android-native` | App **Kotlin + Jetpack Compose + Media3/ExoPlayer** (`app.kaset.mobile`), `KasetMediaService` sebagai foreground service + MediaSession | **Android aktif** |
| `packaging/windows` | Skrip installer **Inno Setup 6** (`kaset.iss`) & ikon Windows | **Packaging aktif** |
| `website/` | Landing page Next.js (proyek Node terpisah) | **Aktif** |
| `supabase/migrations` | Migrasi Postgres + RLS untuk Cloud Sync | **Opsional** |
| `src/`, `src-tauri/` | **Legacy**: Desktop Tauri 2 lama (React + Vite). Diarsipkan di workspace, **bukan target pengembangan baru** | **Deprecated** |

Alur dependensi:

```
kaset-core ──► kaset-desktop        (GPUI, langsung)
kaset-core ──► kaset-android-ffi ──► android-native (UniFFI + JNA → Compose/Media3)
```

---

## Build dari Source

Prasyarat Desktop: Rust stable + C toolchain (Windows: MSVC Build Tools `vcvars64.bat`; Linux: `build-essential` + dev libs X11/Wayland; macOS: Xcode CLT). `yt-dlp` diunduh otomatis sebagai fallback saat pertama dipakai; untuk dev bisa menunjuk binary sendiri lewat `KASET_YTDLP_PATH`.

```bash
cargo run --release -p kaset-desktop    # jalankan aplikasi desktop (GPUI)
cargo check -p kaset-desktop            # cek kompilasi desktop
cargo check -p kaset-android-ffi        # cek kompilasi jembatan UniFFI Android
cargo test -p kaset-core                # unit test core (queue, lirik, impor, sync)
cargo test -p kaset-desktop             # unit test desktop
cargo fmt --all --check
```

Membuat installer Windows secara lokal (membutuhkan [Inno Setup 6](https://jrsoftware.org/isinfo.php)):

```powershell
cargo build --release -p kaset-desktop
iscc /DMyAppVersion=1.0.0 /DMyAppExePath=..\..\target\release\kaset-desktop.exe packaging\windows\kaset.iss
```

Android dan rilis terpadu dibangun di **GitHub Actions**:

```bash
gh workflow run "Build Android Native (arm64)"   # build APK arm64-v8a dari branch aktif
git tag v1.0.0 && git push origin v1.0.0         # picu rilis penuh Windows + Android
```

Workflow aktif di `.github/workflows/`:
- `ci.yml` — format, clippy, unit test (`kaset-core`, `kaset-desktop`), dan audit dependensi.
- `build-android-native.yml` — build `.so` + UniFFI bindings + APK `arm64-v8a`.
- `release-desktop.yml` — pipeline rilis terpadu pada tag `v*` yang membangun installer & portabel Windows (`.exe` + `.zip`), APK Android ter-sign (`arm64`), serta `SHA256SUMS.txt` ke GitHub Releases.

Kalau memakai proyek Supabase sendiri, jalankan `supabase/migrations/*.sql` di SQL Editor lalu sesuaikan kredensial.

---

## Dokumen

- [ARCHITECTURE](docs/ARCHITECTURE.md) — arsitektur aktual (core → GPUI / UniFFI → Compose).
- [PROGRESS](docs/PROGRESS.md) — status terkini & rencana berikutnya.
- [DESIGN-ENDFIELD](docs/DESIGN-ENDFIELD.md) — arah visual (industrial tactical).
- [SETUP](docs/SETUP.md) — prasyarat dev dan jebakan build.
- [SYNC-CONTRACT](docs/SYNC-CONTRACT.md) — kontrak sinkronisasi Supabase.
- Arsip/riwayat: [PRD](docs/PRD.md), [MVP](docs/MVP.md), [FEATURES-V2](docs/FEATURES-V2.md), [REVIEW-V2](docs/REVIEW-V2.md), [RESILIENCE](docs/RESILIENCE.md), [THUMBNAILS](docs/THUMBNAILS.md), [PLAN-PERBAIKAN](docs/PLAN-PERBAIKAN.md).

## Disclaimer

Proyek pribadi/edukasi. Tidak berafiliasi dengan Google, YouTube, atau YouTube Music. Aplikasi tidak menyertakan binary ekstraktor pihak ketiga dan tidak memakai merek/logo YouTube. Pengguna bertanggung jawab penuh atas pemakaiannya, termasuk kepatuhan terhadap ketentuan layanan pihak ketiga.

## Lisensi

MIT — lihat [LICENSE](LICENSE).

