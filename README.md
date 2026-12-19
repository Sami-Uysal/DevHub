# DevHub

**EN** | [TR](README_TR.md) | [中文](README_ZH.md)

An open-source, multi-engine desktop manager for **Unreal Engine**, **Unity**, and **Godot** projects. It discovers your projects and installed editors, launches each project with the matching engine, and provides day-to-day maintenance tools in a single fast native window.

> DevHub is a fork of [UnrealHub](https://github.com/Sami-Uysal/UnrealHub), expanded from an Unreal-only manager into a unified hub for Unreal Engine, Unity, and Godot.

Built in Rust with `eframe`/`egui` (no Electron or bundled browser). The app collects no usage telemetry.

## Features

- **Multi-Engine Projects.** Scans your chosen folders recursively for Unreal (`.uproject`), Unity (project folders with `ProjectSettings/ProjectVersion.txt`), and Godot (`project.godot`) projects. Displays them grouped by engine family swimlanes or filtered via top engine tabs, with tags, favorites, notes, size tracking, cache cleanup, cloning, ZIP backup, and recycle-bin deletion.
- **Engines.** Automatically detects Unreal Engine installs (Epic Games Launcher & source builds), Unity editors (Unity Hub & standard locations), and Godot binaries/app bundles. Supports custom search folders and engine family filtering.
- **Notes & Task Board.** Every project includes personal notes and a drag-and-drop Kanban task board.
- **Git & LFS.** Shows commit history, branches, and working tree changes. Supports one-click commits and initializing repositories with engine-specific `.gitignore` and Git LFS `.gitattributes` templates for Unreal, Unity, and Godot. Requires Git to be installed.
- **Configuration, Plugins, Packages & Addons.**
  - **Unreal:** Edit INI config files (such as `DefaultEngine.ini`) and project plugins without opening the editor.
  - **Unity:** Inspect `Packages/manifest.json` and embedded packages directly from the inspector.
  - **Godot:** Browse and toggle project `addons/` directly.
- **Multi-Engine Marketplace.**
  - **Unreal Engine:** Epic/Fab library listing, download queue, Vault cache, and conflict-safe installation with backups. *(Uses unofficial Epic endpoints and may change if Epic updates them.)*
  - **Godot:** Search and browse the official Godot Asset Library API, filter by Godot version, verify optional SHA-256 digests, and safely extract archives into a project's `addons/` folder with path-traversal, symlink, and ZIP-bomb protection.
  - **Unity:** Scan a local `.unitypackage` Vault folder, inspect package metadata and asset contents with safety checks, and launch import into a chosen Unity project via `-importPackage`.
- **CLI.** Includes headless inspection commands:
  ```text
  dev-hub scan engines|projects [--data-dir DIR]
  dev-hub project info|size|stats|plugins|packages|addons|configs|git|log PROJECT
  dev-hub engine plugins DIR
  ```

## Installation

Supports 64-bit Windows 10/11, Linux (x86_64), and macOS. Release assets on [Releases](https://github.com/Sami-Uysal/DevHub/releases):

- **Windows:** `DevHub-Setup-<version>.exe` (per-user installer with in-app updates, no admin rights required) or `DevHub-Portable-<version>.exe` (single-file portable executable).
- **Linux:** `dev-hub_<version>_amd64.deb` or `DevHub-<version>.AppImage`.
- **macOS:** `DevHub-<version>-<arch>.dmg` or `DevHub-<version>-<arch>-mac.zip`.

Binaries are not code-signed, so your OS may ask for confirmation on first launch. Verify downloads using `SHA256SUMS.txt`.

Data is stored in `%APPDATA%\dev-hub` (Windows), `~/.config/dev-hub` (Linux), or `~/Library/Application Support/dev-hub` (macOS). On first launch, if an existing `unreal-hub` data directory is present and the `dev-hub` directory does not yet exist, DevHub safely copies JSON data files (excluding `epic_token.json` and `scan-cache.json`) without modifying the original `unreal-hub` folder.

## Development

Requires Rust `1.100.1`. On Windows, Visual Studio C++ build tools are also required.

```sh
cargo run --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Packaging scripts live in `packaging/`:

- **Windows (PowerShell 7):** `pwsh packaging/build.ps1`
- **Linux:** `bash packaging/build-linux.sh`
- **macOS:** `bash packaging/build-macos.sh`

## Translations

Adding a language requires no code changes—just drop a JSON file into `locales/`. See [docs/TRANSLATING.md](docs/TRANSLATING.md). Currently supports English (`en`), Turkish (`tr`), and Simplified Chinese (`zh-CN`, originally contributed to UnrealHub by GoldenDragons).

## License

[MIT](LICENSE). Every Windows release includes `THIRD-PARTY-LICENSES.txt` covering bundled libraries, fonts, and icons.
