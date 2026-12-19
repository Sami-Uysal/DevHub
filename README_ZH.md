# DevHub

[EN](README.md) | [TR](README_TR.md) | **中文**

一个开源的多引擎桌面应用，在一个窗口中统一管理 **Unreal Engine**、**Unity** 和 **Godot** 项目及引擎版本。自动发现项目和已安装的编辑器，使用正确的引擎启动项目，并提供日常维护工具。

> DevHub 是 [UnrealHub](https://github.com/Sami-Uysal/UnrealHub) 的分支（fork），从仅支持虚幻引擎扩展为统一支持 Unreal Engine、Unity 和 Godot 的多引擎管理器。

使用 Rust 和 `eframe`/`egui` 构建（不包含 Electron 或内置浏览器），不收集任何使用数据。

## 功能

- **多引擎项目**：递归扫描所选文件夹中的 Unreal（`.uproject`）、Unity（包含 `ProjectSettings/ProjectVersion.txt` 的项目目录）和 Godot（`project.godot`）项目。支持按引擎家族泳道分组和顶部标签筛选，提供标签、收藏、笔记、大小统计、缓存清理、克隆、ZIP 备份和移至回收站。
- **引擎管理**：自动检测 Unreal Engine（Epic Games Launcher 与源码构建）、Unity（Unity Hub 与标准路径）和 Godot 安装。
- **笔记与任务板**：每个项目都有独立笔记和可拖放的看板任务板。
- **Git 与 LFS**：显示提交历史、分支与更改，支持一键提交以及使用适配 Unreal / Unity / Godot 的 `.gitignore` 与 Git LFS `.gitattributes` 模板初始化仓库（需安装 Git）。
- **配置、插件与包管理**：
  - **Unreal**：无需启动编辑器即可编辑 `DefaultEngine.ini` 等配置文件和插件。
  - **Unity**：直接查看 `Packages/manifest.json` 和内嵌包。
  - **Godot**：管理项目 `addons/` 目录。
- **多引擎商城**：
  - **Unreal Engine**：列出 Epic/Fab 资源库、下载队列、本地缓存（Vault）以及带备份的安全安装。*（使用 Epic 非官方接口，接口变更可能导致失效。）*
  - **Godot**：通过官方 Godot Asset Library API 搜索与筛选，支持可选 SHA-256 校验，并在防路径穿越、符号链接和 ZIP 炸弹的前提下安全安装到项目 `addons/`。
  - **Unity**：扫描本地 `.unitypackage` 缓存目录，检查包内容与路径安全性，并通过 `-importPackage` 导入到指定 Unity 项目。
- **CLI**：
  ```text
  dev-hub scan engines|projects [--data-dir DIR]
  dev-hub project info|size|stats|plugins|packages|addons|configs|git|log PROJECT
  dev-hub engine plugins DIR
  ```

## 安装

支持 64 位 Windows 10/11、Linux (x86_64) 和 macOS。[Releases](https://github.com/Sami-Uysal/DevHub/releases) 提供以下文件：

- **Windows**：`DevHub-Setup-<版本>.exe`（仅当前用户安装，无需管理员权限，支持应用内更新）或 `DevHub-Portable-<版本>.exe`（免安装便携版）。
- **Linux**：`dev-hub_<版本>_amd64.deb` 或 `DevHub-<版本>.AppImage`。
- **macOS**：`DevHub-<版本>-<arch>.dmg` 或 `DevHub-<版本>-<arch>-mac.zip`。

程序未签名，首次打开时系统可能会提示确认。可使用 `SHA256SUMS.txt` 校验下载文件。

数据保存在 `%APPDATA%\dev-hub`（Windows）、`~/.config/dev-hub`（Linux）或 `~/Library/Application Support/dev-hub`（macOS）。首次启动时，若 `dev-hub` 尚不存在且检测到旧的 `unreal-hub` 目录，会安全复制 JSON 数据（跳过 `epic_token.json` 与 `scan-cache.json`），不会改动原目录。

## 开发

需要 Rust `1.100.1`（Windows 还需 Visual Studio C++ 构建工具）。

```sh
cargo run --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

打包脚本位于 `packaging/`：

- **Windows (PowerShell 7)**：`pwsh packaging/build.ps1`
- **Linux**：`bash packaging/build-linux.sh`
- **macOS**：`bash packaging/build-macos.sh`

## 翻译

新增语言无需修改代码，只需在 `locales/` 中添加 JSON 文件，详见 [docs/TRANSLATING.md](docs/TRANSLATING.md)。简体中文翻译最初由 GoldenDragons 为 UnrealHub 贡献。

## 许可证

[MIT](LICENSE)。每个 Windows 发布版均附带 `THIRD-PARTY-LICENSES.txt`，列出所用库、字体和图标的许可证。
