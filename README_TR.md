# DevHub

[EN](README.md) | **TR** | [中文](README_ZH.md)

**Unreal Engine**, **Unity** ve **Godot** projelerinizi ve motor sürümlerinizi tek pencereden yöneten, açık kaynaklı çoklu motor masaüstü yöneticisi. Projelerinizi ve kurulu editörleri bulur, doğru motorla başlatır ve günlük bakım işlemlerini hızlı ve yerel bir arayüzle sunar.

> DevHub, [UnrealHub](https://github.com/Sami-Uysal/UnrealHub) projesinin bir forkudur; yalnızca Unreal odaklı yapıdan Unreal Engine, Unity ve Godot'u kapsayan birleşik bir merkeze genişletilmiştir.

Rust ve `eframe`/`egui` ile geliştirilmiştir (Electron veya gömülü tarayıcı içermez). Uygulama kullanım verisi toplamaz.

## Özellikler

- **Çoklu Motor Projeler.** Seçtiğiniz klasörleri Unreal (`.uproject`), Unity (`ProjectSettings/ProjectVersion.txt` içeren klasörler) ve Godot (`project.godot`) projeleri için özyinelemeli tarar. Üst motor sekmeleri ve motor kulvarlarıyla (swimlanes) gösterir; etiket, favori, not, boyut ölçümü, önbellek temizleme, kopyalama, ZIP yedeği ve geri dönüşüm kutusuna gönderme sunar.
- **Motorlar.** Epic Games Launcher ve kaynak koddan derlenen Unreal sürümlerini, Unity Hub ve standart konumlardaki Unity editörlerini, Godot ikililerini/uygulama paketlerini otomatik algılar.
- **Notlar ve Görev Panosu.** Her projenin kendi not alanı ve sürükle-bırak Kanban görev panosu vardır.
- **Git ve LFS.** Commit geçmişini, dalları ve değişen dosyaları gösterir. Tek düğmeyle commit alır; Unreal, Unity ve Godot'a özel `.gitignore` ve Git LFS `.gitattributes` şablonlarıyla depo oluşturur. Git kurulu olmalıdır.
- **Yapılandırma, Eklentiler, Paketler ve Addon'lar.**
  - **Unreal:** Editörü açmadan `DefaultEngine.ini` gibi yapılandırma dosyalarını ve eklentileri düzenler.
  - **Unity:** `Packages/manifest.json` ve gömülü paketleri doğrudan inceler.
  - **Godot:** Proje içindeki `addons/` klasörünü listeler ve yönetir.
- **Çoklu Motor Mağaza.**
  - **Unreal Engine:** Epic/Fab kütüphanesi, indirme kuyruğu, Vault önbelleği ve yedeklemeli/çakışma kontrollü kurulum. *(Resmi olmayan Epic uçlarını kullanır; Epic değişiklik yaparsa etkilenebilir.)*
  - **Godot:** Resmi Godot Asset Library API üzerinden arama/filtreleme, opsiyonel SHA-256 doğrulama ve path-traversal, symlink ve ZIP bombası korumalı `addons/` kurulumu.
  - **Unity:** Yerel `.unitypackage` Vault klasörünü tarama, paket içeriğini/güvenliğini inceleme ve seçilen Unity projesine `-importPackage` ile içe aktarma.
- **CLI.** Komut satırından hızlı inceleme:
  ```text
  dev-hub scan engines|projects [--data-dir DIR]
  dev-hub project info|size|stats|plugins|packages|addons|configs|git|log PROJECT
  dev-hub engine plugins DIR
  ```

## Kurulum

Windows 10/11 (64 bit), Linux (x86_64) ve macOS desteklenir. [Releases](https://github.com/Sami-Uysal/DevHub/releases) sayfasındaki dosyalar:

- **Windows:** `DevHub-Setup-<sürüm>.exe` (yönetici izni istemeden kullanıcıya kurar, uygulama içi güncelleme alır) veya `DevHub-Portable-<sürüm>.exe` (kurulumsuz tek dosya).
- **Linux:** `dev-hub_<sürüm>_amd64.deb` veya `DevHub-<sürüm>.AppImage`.
- **macOS:** `DevHub-<sürüm>-<arch>.dmg` veya `DevHub-<sürüm>-<arch>-mac.zip`.

Uygulamalar imzalı değildir; işletim sisteminiz ilk açılışta onay isteyebilir. İndirilen dosyaları `SHA256SUMS.txt` ile doğrulayabilirsiniz.

Veriler Windows'ta `%APPDATA%\dev-hub`, Linux'ta `~/.config/dev-hub`, macOS'ta `~/Library/Application Support/dev-hub` klasöründe tutulur. İlk açılışta `dev-hub` henüz yoksa ve eski `unreal-hub` klasörü varsa, JSON verileri (`epic_token.json` ve `scan-cache.json` hariç) orijinal `unreal-hub` klasörüne dokunulmadan güvenle kopyalanır.

## Geliştirme

Rust `1.100.1` gerekir (Windows'ta Visual Studio C++ derleme araçları ile).

```sh
cargo run --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Paketleme betikleri `packaging/` klasöründedir:

- **Windows (PowerShell 7):** `pwsh packaging/build.ps1`
- **Linux:** `bash packaging/build-linux.sh`
- **macOS:** `bash packaging/build-macos.sh`

## Çeviri

Yeni dil için kod yazmak gerekmez; `locales/` klasörüne JSON dosyası eklemek yeterlidir: [docs/TRANSLATING.md](docs/TRANSLATING.md). İngilizce (`en`), Türkçe (`tr`) ve Basitleştirilmiş Çince (`zh-CN`, UnrealHub'da GoldenDragons tarafından katkı sunulmuştur) desteklenir.

## Lisans

[MIT](LICENSE). Her Windows sürümünde kullanılan kütüphane, yazı tipi ve simgelerin lisansları `THIRD-PARTY-LICENSES.txt` dosyasındadır.
