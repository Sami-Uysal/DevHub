use super::{EngineAdapter, EngineCapabilities, EngineFamily, GitTemplate, folder_name};
use crate::{
    Code, Error,
    detect::{Engine, Read, Reporter, Version},
    files::{self, ProjectDir, TextFile, Tree},
    ini::{Ini, Line},
    jobs::Control,
    launch, paths,
    plugins::{Plugin, PluginSource},
    projects::Stats,
    text,
    uproject::PluginReference,
};
use serde::Serialize;
use std::{
    collections::HashSet,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const IGNORE: &str = "\
.godot/
.import/
export.cfg
export_presets.cfg
*.translation
.mono/
data_*/
mono_crash.*.json
.vs/
";

const LARGE_ASSETS: &str = "\
*.scn filter=lfs diff=lfs merge=lfs -text
*.res filter=lfs diff=lfs merge=lfs -text
*.glb filter=lfs diff=lfs merge=lfs -text
*.fbx filter=lfs diff=lfs merge=lfs -text
*.blend filter=lfs diff=lfs merge=lfs -text
*.png filter=lfs diff=lfs merge=lfs -text
*.jpg filter=lfs diff=lfs merge=lfs -text
*.tga filter=lfs diff=lfs merge=lfs -text
*.psd filter=lfs diff=lfs merge=lfs -text
*.webp filter=lfs diff=lfs merge=lfs -text
*.exr filter=lfs diff=lfs merge=lfs -text
*.hdr filter=lfs diff=lfs merge=lfs -text
*.wav filter=lfs diff=lfs merge=lfs -text
*.ogg filter=lfs diff=lfs merge=lfs -text
*.mp3 filter=lfs diff=lfs merge=lfs -text
*.mp4 filter=lfs diff=lfs merge=lfs -text
";

const MODE_FLAGS: [&str; 10] = [
    "-e",
    "--editor",
    "-p",
    "--project-manager",
    "--headless",
    "-s",
    "--script",
    "--export-release",
    "--export-debug",
    "--export-pack",
];

const NON_BINARY_EXTS: [&str; 32] = [
    "pck", "godot", "cfg", "ini", "tres", "tscn", "gd", "cs", "json", "txt", "md", "png", "svg",
    "ico", "dll", "so", "dylib", "pdb", "zip", "tar", "gz", "xz", "dmg", "msi", "deb", "rpm",
    "bak", "tmp", "sh", "bat", "cmd", "log",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GodotAddon {
    pub id: String,
    pub name: String,
    pub description: String,
    pub author: String,
    pub version: String,
    pub script: String,
    pub enabled: bool,
    pub path: PathBuf,
}

pub struct GodotAdapter;
pub static GODOT: GodotAdapter = GodotAdapter;

impl EngineAdapter for GodotAdapter {
    fn family(&self) -> EngineFamily {
        EngineFamily::Godot
    }

    fn capabilities(&self) -> EngineCapabilities {
        EngineCapabilities {
            plugins: true,
            config_editor: false,
            switch_engine: false,
            launch_profiles: true,
            logs_folder: true,
            clean_cache: true,
            stats: true,
            git_lfs: true,
        }
    }

    fn cache_folders(&self) -> &'static [&'static str] {
        &[".godot", ".import"]
    }

    fn generated_folders(&self) -> &'static [&'static str] {
        &[".godot", ".import", ".mono", ".git", ".vs"]
    }

    fn git_template(&self) -> GitTemplate {
        GitTemplate {
            gitignore: IGNORE,
            gitattributes: LARGE_ASSETS,
        }
    }

    fn default_name(&self, project: &ProjectDir) -> String {
        text::read(&project.file)
            .ok()
            .and_then(|content| project_name(&content))
            .unwrap_or_else(|| folder_name(project))
    }

    fn read_version(&self, project: &ProjectDir) -> Option<String> {
        godot_version(&text::read(&project.file).ok()?)
    }

    fn auto_thumbnail(&self, project: &ProjectDir) -> Option<PathBuf> {
        if let Ok(content) = text::read(&project.file)
            && let Some(icon) = application_value(&content, "config/icon")
        {
            let relative = icon
                .strip_prefix("res://")
                .unwrap_or(&icon)
                .trim_start_matches(['/', '\\']);
            if is_supported_image(Path::new(relative))
                && let Ok(candidate) = project.inside(relative)
                && candidate.is_file()
            {
                return Some(candidate);
            }
        }
        ["icon.png", "icon.webp"]
            .into_iter()
            .filter_map(|name| project.inside(name).ok())
            .find(|path| path.is_file())
    }

    fn logs_folder(&self, project: &ProjectDir) -> PathBuf {
        let name = self.default_name(project);
        if let Some(base) = user_data_dir() {
            let logs = base.join("app_userdata").join(&name).join("logs");
            if logs.is_dir() {
                return logs;
            }
        }
        let local = project.dir.join("logs");
        if local.is_dir() {
            local
        } else {
            project.dir.clone()
        }
    }

    fn project_stats(&self, project: &ProjectDir, control: &Control) -> Result<Stats, Error> {
        let mut stats = Stats::default();
        for file in Tree::read(&project.dir, self.generated_folders(), control)?.files {
            let extension = file.path.extension().unwrap_or_default().to_string_lossy();
            match &*extension.to_lowercase() {
                "tscn" | "scn" => stats.scenes += 1,
                "gd" | "cs" | "gdshader" | "shader" => stats.scripts += 1,
                "cpp" | "cc" | "cxx" => stats.cpp += 1,
                "h" | "hpp" => stats.headers += 1,
                "tres" | "res" | "png" | "jpg" | "jpeg" | "webp" | "svg" | "tga" | "bmp"
                | "exr" | "hdr" | "glb" | "gltf" | "fbx" | "obj" | "dae" | "blend" | "wav"
                | "ogg" | "mp3" | "ttf" | "otf" | "woff" | "woff2" => stats.assets += 1,
                _ => {}
            }
        }
        Ok(stats)
    }

    fn editor_command(
        &self,
        editor: &Path,
        project: Option<&ProjectDir>,
        arguments: &[String],
    ) -> Command {
        let mut command = Command::new(editor);
        let has_mode = arguments
            .iter()
            .any(|arg| MODE_FLAGS.contains(&arg.as_str()));
        match project {
            Some(project) => {
                if !has_mode {
                    command.arg("-e");
                }
                if !arguments.iter().any(|arg| arg == "--path") {
                    command.arg("--path").arg(&project.dir);
                }
                for argument in arguments {
                    launch::add_argument(&mut command, argument);
                }
                command.current_dir(&project.dir);
            }
            None => {
                if arguments.is_empty() || !has_mode {
                    command.arg("-p");
                }
                for argument in arguments {
                    launch::add_argument(&mut command, argument);
                }
                if let Some(folder) = editor.parent() {
                    command.current_dir(folder);
                }
            }
        }
        command
    }
}

pub(crate) fn godot_version(text: &str) -> Option<String> {
    let mut config = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some(features) = line.strip_prefix("config/features=") {
            let found = features.split('"').skip(1).step_by(2).find(|part| {
                part.split('.')
                    .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            });
            if let Some(version) = found {
                return Some(version.to_string());
            }
        }
        if let Some(value) = line.strip_prefix("config_version=") {
            config = value.trim().parse::<u32>().ok();
        }
    }
    match config? {
        5 => Some("4".into()),
        3 | 4 => Some("3".into()),
        _ => None,
    }
}

pub fn project_name(text: &str) -> Option<String> {
    application_value(text, "config/name").filter(|name| !name.is_empty())
}

fn application_value(text: &str, key: &str) -> Option<String> {
    let ini = Ini::parse(text);
    let raw = ini.get("application", key)?;
    Some(unquote_godot(raw))
}

fn unquote_godot(raw: &str) -> String {
    let trimmed = raw.trim();
    let Some(inner) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        return trimmed.to_string();
    };
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => break,
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| matches!(&*ext.to_ascii_lowercase(), "png" | "jpg" | "jpeg" | "webp"))
}

fn user_data_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        paths::variable("APPDATA").map(|dir| dir.join("Godot"))
    } else if cfg!(target_os = "macos") {
        paths::app_support().map(|dir| dir.join("Godot"))
    } else {
        paths::variable("XDG_DATA_HOME")
            .or_else(|| paths::variable("HOME").map(|home| home.join(".local/share")))
            .map(|dir| dir.join("godot"))
    }
}

fn parse_enabled_entries(text: &str) -> (Vec<String>, bool, bool) {
    let ini = Ini::parse(text);
    let pool_hint = ini
        .get("editor_plugins", "enabled")
        .is_some_and(|value| value.trim_start().starts_with("PoolStringArray"));
    let config_v4_or_less = text.lines().any(|line| {
        line.trim()
            .strip_prefix("config_version=")
            .and_then(|value| value.trim().parse::<u32>().ok())
            .is_some_and(|ver| ver <= 4)
    });
    let mut entries = Vec::new();
    if let Some(raw) = ini.get("editor_plugins", "enabled") {
        for part in raw.split('"').skip(1).step_by(2) {
            if !part.trim().is_empty() {
                entries.push(part.to_string());
            }
        }
    }
    (entries, pool_hint || config_v4_or_less, true)
}

fn addon_slug(entry: &str) -> String {
    let trimmed = entry.trim();
    if let Some(rest) = trimmed.strip_prefix("res://addons/")
        && let Some(slug) = rest.split('/').next()
        && !slug.is_empty()
    {
        return slug.to_string();
    }
    trimmed.to_string()
}

pub fn addons(project: &ProjectDir) -> Result<Vec<GodotAddon>, Error> {
    project.require_family(EngineFamily::Godot)?;
    let text = text::read(&project.file)
        .map_err(|error| Error::new(Code::FileRead, &project.file, error))?;
    let enabled_slugs: HashSet<String> = parse_enabled_entries(&text)
        .0
        .into_iter()
        .map(|entry| addon_slug(&entry).to_lowercase())
        .collect();

    let addons_dir = project.inside("addons")?;
    let entries = match fs::read_dir(&addons_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(Error::new(Code::FileRead, addons_dir, error)),
    };

    let mut result = Vec::new();
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if !kind.is_dir() {
            continue;
        }
        let slug = entry.file_name().to_string_lossy().into_owned();
        if !files::is_file_name(&slug) {
            continue;
        }
        let cfg_rel = Path::new("addons").join(&slug).join("plugin.cfg");
        let Ok(cfg_path) = project.inside(&cfg_rel) else {
            continue;
        };
        if !cfg_path.is_file() {
            continue;
        }
        let Ok(cfg_text) = text::read(&cfg_path) else {
            continue;
        };
        let Ok(meta) = parse_plugin_cfg(&cfg_text, &cfg_path) else {
            continue;
        };
        let enabled = enabled_slugs.contains(&slug.to_lowercase());
        result.push(GodotAddon {
            name: if meta.name.is_empty() {
                slug.clone()
            } else {
                meta.name
            },
            id: slug,
            description: meta.description,
            author: meta.author,
            version: meta.version,
            script: meta.script,
            enabled,
            path: entry.path(),
        });
    }
    result.sort_by_cached_key(|addon| (addon.name.to_lowercase(), addon.id.clone()));
    Ok(result)
}

struct PluginCfg {
    name: String,
    description: String,
    author: String,
    version: String,
    script: String,
}

fn parse_plugin_cfg(text: &str, path: &Path) -> Result<PluginCfg, Error> {
    let ini = Ini::parse(text);
    if ini.sections("plugin").is_empty() {
        return Err(Error::new(
            Code::SourceCorrupt,
            path,
            "missing [plugin] section",
        ));
    }
    let get = |key: &str| {
        ini.get("plugin", key)
            .map(unquote_godot)
            .unwrap_or_default()
    };
    Ok(PluginCfg {
        name: get("name"),
        description: get("description"),
        author: get("author"),
        version: get("version"),
        script: get("script"),
    })
}

pub(crate) fn plugin_references(project: &ProjectDir) -> Result<Vec<PluginReference>, Error> {
    project.require_family(EngineFamily::Godot)?;
    let text = text::read(&project.file)
        .map_err(|error| Error::new(Code::FileRead, &project.file, error))?;
    let mut seen = HashSet::new();
    let refs = parse_enabled_entries(&text)
        .0
        .into_iter()
        .map(|entry| addon_slug(&entry))
        .filter(|slug| !slug.is_empty() && seen.insert(slug.to_lowercase()))
        .map(|name| PluginReference {
            name,
            enabled: true,
        })
        .collect();
    Ok(refs)
}

pub(crate) fn project_plugins(
    project: &ProjectDir,
    reporter: &Reporter<Plugin>,
) -> (Vec<Plugin>, Vec<Error>) {
    let mut plugins = Vec::new();
    let mut errors = Vec::new();
    let addons_dir = match project.inside("addons") {
        Ok(dir) => dir,
        Err(error) => {
            errors.push(error);
            return (plugins, errors);
        }
    };
    let entries = match fs::read_dir(&addons_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return (plugins, errors),
        Err(error) => {
            errors.push(Error::new(Code::ScanDirectory, addons_dir, error));
            return (plugins, errors);
        }
    };
    reporter.progress(1, &addons_dir);
    for entry in entries.flatten() {
        if reporter.cancel.is_cancelled() {
            break;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if !kind.is_dir() {
            continue;
        }
        let slug = entry.file_name().to_string_lossy().into_owned();
        if slug.starts_with('.') || !files::is_file_name(&slug) {
            continue;
        }
        let cfg_rel = Path::new("addons").join(&slug).join("plugin.cfg");
        let cfg_path = match project.inside(&cfg_rel) {
            Ok(path) => path,
            Err(error) => {
                errors.push(error);
                continue;
            }
        };
        if !cfg_path.is_file() {
            continue;
        }
        let cfg_text = match text::read(&cfg_path) {
            Ok(text) => text,
            Err(error) => {
                errors.push(Error::new(Code::SourceRead, &cfg_path, error));
                continue;
            }
        };
        match parse_plugin_cfg(&cfg_text, &cfg_path) {
            Ok(meta) => {
                let addon_dir = entry.path();
                let icon = ["icon.png", "icon.webp"]
                    .into_iter()
                    .map(|name| addon_dir.join(name))
                    .find(|file| file.is_file());
                let plugin = Plugin {
                    friendly_name: if meta.name.is_empty() {
                        slug.clone()
                    } else {
                        meta.name
                    },
                    description: meta.description,
                    category: String::new(),
                    version: meta.version,
                    created_by: meta.author,
                    enabled_by_default: false,
                    experimental: false,
                    beta: false,
                    can_contain_content: false,
                    modules: if meta.script.is_empty() {
                        Vec::new()
                    } else {
                        vec![meta.script]
                    },
                    path: addon_dir,
                    icon,
                    name: slug,
                    source: PluginSource::Project,
                };
                reporter.found(plugin.clone());
                plugins.push(plugin);
            }
            Err(error) => errors.push(error),
        }
    }
    plugins.sort_by_cached_key(|plugin| (plugin.friendly_name.to_lowercase(), plugin.path.clone()));
    (plugins, errors)
}

pub(crate) fn set_plugin(
    project: &ProjectDir,
    name: &str,
    enabled: Option<bool>,
) -> Result<(), Error> {
    project.require_family(EngineFamily::Godot)?;
    let slug = addon_slug(name.trim());
    if slug.is_empty() || !files::is_file_name(&slug) {
        return Err(Error::new(Code::InvalidName, name, "not an addon name"));
    }
    let (mut file, text) = TextFile::open(project.file.clone())?;
    let mut ini = Ini::parse(&text);
    let (mut items, use_pool, _) = parse_enabled_entries(&text);
    match enabled {
        Some(true) => {
            if !items
                .iter()
                .any(|item| addon_slug(item).eq_ignore_ascii_case(&slug))
            {
                items.push(format!("res://addons/{slug}/plugin.cfg"));
            }
        }
        Some(false) | None => {
            items.retain(|item| !addon_slug(item).eq_ignore_ascii_case(&slug));
        }
    }
    let kind = if use_pool {
        "PoolStringArray"
    } else {
        "PackedStringArray"
    };
    let quoted: Vec<String> = items
        .into_iter()
        .map(|item| format!("\"{item}\""))
        .collect();
    let value = format!("{kind}({})", quoted.join(", "));
    ini.set("editor_plugins", "enabled", &value)?;
    file.save(&ini.text())
}

pub fn is_godot_binary_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if !lower.starts_with("godot") || lower.contains("console") {
        return false;
    }
    let ext = Path::new(&lower)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default();
    !NON_BINARY_EXTS.contains(&ext)
}

pub fn find_editor(engine: &Path) -> Option<PathBuf> {
    if engine.is_file() {
        let name = engine.file_name()?.to_string_lossy();
        return is_godot_binary_name(&name).then(|| engine.to_path_buf());
    }
    if engine
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
    {
        return ["Contents/MacOS/Godot", "Contents/MacOS/Godot_mono"]
            .into_iter()
            .map(|rel| engine.join(rel))
            .find(|file| file.is_file());
    }
    if !engine.is_dir() {
        return None;
    }
    let mut apps = Vec::new();
    let mut bins = Vec::new();
    for entry in fs::read_dir(engine).into_iter().flatten().flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if kind.is_dir()
            && name.to_ascii_lowercase().starts_with("godot")
            && name.to_ascii_lowercase().ends_with(".app")
        {
            if let Some(editor) = find_editor(&path) {
                apps.push(editor);
            }
        } else if kind.is_file() && is_godot_binary_name(&name) {
            bins.push(path);
        }
    }
    bins.sort();
    apps.sort();
    bins.into_iter().chain(apps).next()
}

pub(crate) fn detect_bundle(dir: &Path) -> Option<(PathBuf, PathBuf, Version)> {
    let ext = dir.extension()?.to_string_lossy();
    let name = dir.file_name()?.to_string_lossy();
    if !ext.eq_ignore_ascii_case("app") || !name.to_ascii_lowercase().starts_with("godot") {
        return None;
    }
    let editor = find_editor(dir)?;
    let version = plist_version(&dir.join("Contents/Info.plist"))
        .or_else(|| parse_version_from_text(&name))
        .or_else(|| dir.parent().and_then(path_version))?;
    Some((dir.to_path_buf(), editor, version))
}

pub(crate) fn detect_in_dir(dir: &Path, probe_binary: bool) -> Vec<(PathBuf, PathBuf, Version)> {
    if let Some(found) = detect_bundle(dir) {
        return vec![found];
    }
    let entries: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().collect();
    let has_sharp = entries.iter().any(|entry| {
        entry.file_type().is_ok_and(|kind| kind.is_dir())
            && entry.file_name().eq_ignore_ascii_case("GodotSharp")
    });
    let mut binaries = Vec::new();
    let mut bundles = Vec::new();
    for entry in &entries {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if kind.is_file() && is_godot_binary_name(&name) {
            binaries.push(path);
        } else if kind.is_dir()
            && let Some(found) = detect_bundle(&path)
        {
            bundles.push(found);
        }
    }
    binaries.sort();
    if has_sharp {
        if let Some(editor) = binaries.into_iter().next() {
            let version = path_version(&editor)
                .or_else(|| path_version(dir))
                .or_else(|| probe_binary.then(|| probe_version(&editor)).flatten());
            if let Some(version) = version {
                return vec![(dir.to_path_buf(), editor, version)];
            }
        }
        return Vec::new();
    }
    let mut found = bundles;
    for binary in binaries {
        let version = path_version(&binary)
            .or_else(|| dir.file_name().and_then(|_| path_version(dir)))
            .or_else(|| probe_binary.then(|| probe_version(&binary)).flatten());
        if let Some(version) = version {
            found.push((binary.clone(), binary, version));
        }
    }
    found
}

pub(crate) fn detect_file(file: &Path, probe_binary: bool) -> Option<(PathBuf, PathBuf, Version)> {
    if !file.is_file() {
        return None;
    }
    let name = file.file_name()?.to_string_lossy();
    if !is_godot_binary_name(&name) {
        return None;
    }
    let version = path_version(file)
        .or_else(|| file.parent().and_then(path_version))
        .or_else(|| probe_binary.then(|| probe_version(file)).flatten())?;
    Some((file.to_path_buf(), file.to_path_buf(), version))
}

fn path_version(path: &Path) -> Option<Version> {
    let name = path.file_name()?.to_string_lossy();
    parse_version_from_text(&name)
}

pub(crate) fn parse_version_from_text(text: &str) -> Option<Version> {
    let bytes = text.as_bytes();
    for (index, &byte) in bytes.iter().enumerate() {
        if !byte.is_ascii_digit() {
            continue;
        }
        let valid_start = index == 0
            || matches!(
                bytes[index - 1],
                b'v' | b'V' | b'_' | b'-' | b' ' | b'/' | b'\\'
            );
        if !valid_start {
            continue;
        }
        if let Some(version) = Version::parse(&text[index..])
            && (2..=9).contains(&version.major)
        {
            return Some(version);
        }
    }
    None
}

fn plist_version(path: &Path) -> Option<Version> {
    let text = text::read(path).ok()?;
    for key in ["CFBundleShortVersionString", "CFBundleVersion"] {
        let needle = format!("<key>{key}</key>");
        if let Some((_, after)) = text.split_once(&needle)
            && let Some((_, rest)) = after.split_once("<string>")
            && let Some((value, _)) = rest.split_once("</string>")
            && let Some(version) = parse_version_from_text(value.trim())
        {
            return Some(version);
        }
    }
    None
}

fn probe_version(binary: &Path) -> Option<Version> {
    if fs::metadata(binary).ok()?.len() == 0 {
        return None;
    }
    let mut command = Command::new(binary);
    command.arg("--version").stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_version_from_text(stdout.trim())
}

pub fn match_engine<'a>(version: &str, engines: &'a [Engine]) -> Option<&'a Engine> {
    let version = version.trim();
    if version.is_empty() || version == "Unknown" {
        return None;
    }
    let candidates: Vec<&Engine> = engines
        .iter()
        .filter(|engine| engine.family == EngineFamily::Godot && engine.editor.is_some())
        .collect();
    if let Ok(major) = version.parse::<u32>() {
        return candidates
            .into_iter()
            .filter(|engine| engine.version.major == major)
            .max_by_key(|engine| engine.version);
    }
    let parsed = Version::parse(version)?;
    let parts = version.split('.').count();
    if parts >= 3
        && let Some(exact) = candidates
            .iter()
            .copied()
            .filter(|engine| engine.version == parsed)
            .max_by_key(|engine| engine.version)
    {
        return Some(exact);
    }
    candidates
        .into_iter()
        .filter(|engine| {
            engine.version.major == parsed.major && engine.version.minor == parsed.minor
        })
        .max_by_key(|engine| engine.version)
}

pub(crate) fn recent_projects(settings_dir: &Path) -> Read<PathBuf> {
    let mut read = Read::default();
    let file = settings_dir.join("projects.cfg");
    let text = match text::read(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return read,
        Err(error) => {
            read.errors.push(Error::new(Code::SourceRead, file, error));
            return read;
        }
    };
    read.present = true;
    for line in Ini::parse(&text).lines() {
        if let Line::Section { name } = line
            && !name.trim().is_empty()
        {
            read.items.push(PathBuf::from(name.trim()));
        }
    }
    read
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_godot_names_versions_and_binaries() {
        let godot4 = "[application]\nconfig/name=\"My \\\"Godot\\\" Game\"\nconfig/features=PackedStringArray(\"4.3\", \"Forward Plus\")\n";
        assert_eq!(project_name(godot4).as_deref(), Some("My \"Godot\" Game"));
        assert_eq!(godot_version(godot4).as_deref(), Some("4.3"));
        let godot3 = "config_version=4\n[application]\nconfig/features=PoolStringArray(\"3.5\")\n";
        assert_eq!(godot_version(godot3).as_deref(), Some("3.5"));

        assert!(is_godot_binary_name("Godot_v4.3-stable_win64.exe"));
        assert!(is_godot_binary_name("Godot_v3.5.3-stable_x11.64"));
        assert!(is_godot_binary_name("godot4"));
        assert!(!is_godot_binary_name("Godot_v4.3-stable_win64_console.exe"));
        assert!(!is_godot_binary_name("Godot_v4.3-stable_win64.pck"));

        assert_eq!(
            parse_version_from_text("Godot_v4.3-stable_win64.exe"),
            Some(Version {
                major: 4,
                minor: 3,
                patch: 0
            })
        );
        assert_eq!(
            parse_version_from_text("Godot_v3.5.3-stable_x11.64"),
            Some(Version {
                major: 3,
                minor: 5,
                patch: 3
            })
        );
    }
}
