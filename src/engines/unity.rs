use super::{EngineAdapter, EngineCapabilities, EngineFamily, GitTemplate, folder_name};
use crate::{
    Code, Error,
    detect::{Engine, Read, Reporter, Version},
    files::{ProjectDir, Tree},
    jobs::Control,
    launch,
    plugins::{Plugin, PluginSource},
    projects::Stats,
    text,
    uproject::PluginReference,
};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    process::Command,
};

const IGNORE: &str = "\
/[Ll]ibrary/
/[Tt]emp/
/[Oo]bj/
/[Bb]uild/
/[Bb]uilds/
/[Ll]ogs/
/[Uu]ser[Ss]ettings/
/[Mm]emoryCaptures/
/[Rr]ecordings/
.vs/
.gradle/
ExportedObj/
.consulo/
*.csproj
*.unityproj
*.sln
*.suo
*.tmp
*.user
*.userprefs
*.pidb
*.booproj
*.svd
*.pdb
*.mdb
*.opendb
*.VC.db
*.pidb.meta
*.pdb.meta
*.mdb.meta
sysinfo.txt
*.apk
*.aab
*.unitypackage
*.app
crashlytics-build.properties
";

const LARGE_ASSETS: &str = "\
*.cubemap filter=lfs diff=lfs merge=lfs -text
*.unitypackage filter=lfs diff=lfs merge=lfs -text
*.fbx filter=lfs diff=lfs merge=lfs -text
*.obj filter=lfs diff=lfs merge=lfs -text
*.blend filter=lfs diff=lfs merge=lfs -text
*.dae filter=lfs diff=lfs merge=lfs -text
*.png filter=lfs diff=lfs merge=lfs -text
*.jpg filter=lfs diff=lfs merge=lfs -text
*.jpeg filter=lfs diff=lfs merge=lfs -text
*.tga filter=lfs diff=lfs merge=lfs -text
*.psd filter=lfs diff=lfs merge=lfs -text
*.tif filter=lfs diff=lfs merge=lfs -text
*.tiff filter=lfs diff=lfs merge=lfs -text
*.exr filter=lfs diff=lfs merge=lfs -text
*.hdr filter=lfs diff=lfs merge=lfs -text
*.wav filter=lfs diff=lfs merge=lfs -text
*.ogg filter=lfs diff=lfs merge=lfs -text
*.mp3 filter=lfs diff=lfs merge=lfs -text
*.aif filter=lfs diff=lfs merge=lfs -text
*.mp4 filter=lfs diff=lfs merge=lfs -text
*.mov filter=lfs diff=lfs merge=lfs -text
*.ttf filter=lfs diff=lfs merge=lfs -text
*.otf filter=lfs diff=lfs merge=lfs -text
";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum UnityPackageSource {
    Registry,
    File,
    Git,
    BuiltIn,
    Embedded,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnityPackage {
    pub name: String,
    pub version: String,
    pub display_name: String,
    pub description: String,
    pub author: String,
    pub source: UnityPackageSource,
    pub path: Option<PathBuf>,
}

pub struct UnityAdapter;
pub static UNITY: UnityAdapter = UnityAdapter;

impl EngineAdapter for UnityAdapter {
    fn family(&self) -> EngineFamily {
        EngineFamily::Unity
    }

    fn capabilities(&self) -> EngineCapabilities {
        EngineCapabilities {
            plugins: false,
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
        &["Library", "Temp"]
    }

    fn generated_folders(&self) -> &'static [&'static str] {
        &[
            "library",
            "temp",
            "obj",
            "logs",
            "usersettings",
            "builds",
            ".git",
            ".vs",
        ]
    }

    fn git_template(&self) -> GitTemplate {
        GitTemplate {
            gitignore: IGNORE,
            gitattributes: LARGE_ASSETS,
        }
    }

    fn default_name(&self, project: &ProjectDir) -> String {
        folder_name(project)
    }

    fn read_version(&self, project: &ProjectDir) -> Option<String> {
        unity_version(&text::read(&project.file).ok()?)
    }

    fn auto_thumbnail(&self, _: &ProjectDir) -> Option<PathBuf> {
        None
    }

    fn logs_folder(&self, project: &ProjectDir) -> PathBuf {
        let logs = project.dir.join("Logs");
        if logs.is_dir() {
            logs
        } else {
            project.dir.clone()
        }
    }

    fn project_stats(&self, project: &ProjectDir, control: &Control) -> Result<Stats, Error> {
        let mut stats = Stats::default();
        let mut roots = Vec::new();
        let assets = project.inside("Assets")?;
        if assets.is_dir() {
            roots.push(assets);
        }
        let packages_dir = project.inside("Packages")?;
        if packages_dir.is_dir() {
            for entry in fs::read_dir(&packages_dir).into_iter().flatten().flatten() {
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    let name = entry.file_name();
                    if let Ok(folder) = project.inside(Path::new("Packages").join(name)) {
                        roots.push(folder);
                    }
                }
            }
        }
        for root in roots {
            for file in Tree::read(&root, &[], control)?.files {
                let extension = file.path.extension().unwrap_or_default().to_string_lossy();
                match &*extension.to_lowercase() {
                    "meta" => {}
                    "unity" => stats.scenes += 1,
                    "cs" | "shader" | "compute" | "hlsl" | "cginc" | "shadergraph"
                    | "shadersubgraph" => stats.scripts += 1,
                    "cpp" | "cc" | "cxx" => stats.cpp += 1,
                    "h" | "hpp" => stats.headers += 1,
                    "prefab" | "asset" | "mat" | "anim" | "controller" | "overridecontroller"
                    | "physicmaterial" | "physicsmaterial2d" | "png" | "jpg" | "jpeg" | "webp"
                    | "tga" | "psd" | "tif" | "tiff" | "exr" | "hdr" | "fbx" | "obj" | "blend"
                    | "dae" | "glb" | "gltf" | "wav" | "ogg" | "mp3" | "aif" | "mp4" | "mov"
                    | "ttf" | "otf" | "uxml" | "uss" => stats.assets += 1,
                    _ => {}
                }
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
        if let Some(project) = project
            && !arguments
                .iter()
                .any(|arg| arg.eq_ignore_ascii_case("-projectPath"))
        {
            command.arg("-projectPath").arg(&project.dir);
        }
        for argument in arguments {
            launch::add_argument(&mut command, argument);
        }
        if let Some(folder) = editor.parent() {
            command.current_dir(folder);
        }
        command
    }
}

pub fn unity_version(text: &str) -> Option<String> {
    text.lines()
        .find_map(|line| line.trim().strip_prefix("m_EditorVersion:"))
        .map(str::trim)
        .filter(|version| !version.is_empty())
        .map(str::to_string)
}

pub fn unity_revision(text: &str) -> Option<String> {
    text.lines()
        .find_map(|line| line.trim().strip_prefix("m_EditorVersionWithRevision:"))
        .map(str::trim)
        .filter(|revision| !revision.is_empty())
        .map(str::to_string)
}

pub fn packages(project: &ProjectDir) -> Result<Vec<UnityPackage>, Error> {
    project.require_family(EngineFamily::Unity)?;
    let mut by_name: HashMap<String, UnityPackage> = HashMap::new();

    let manifest_path = project.inside("Packages/manifest.json")?;
    match text::read(&manifest_path) {
        Ok(content) => {
            let value: Value = serde_json::from_str(&content)
                .map_err(|error| Error::new(Code::SourceCorrupt, &manifest_path, error))?;
            let deps = value
                .get("dependencies")
                .and_then(|deps| deps.as_object())
                .ok_or_else(|| {
                    Error::new(
                        Code::SourceCorrupt,
                        &manifest_path,
                        "dependencies object is missing",
                    )
                })?;
            for (name, target) in deps {
                let target = target.as_str().unwrap_or_default().to_string();
                let source = classify_dependency(name, &target);
                by_name.insert(
                    name.clone(),
                    UnityPackage {
                        name: name.clone(),
                        version: target,
                        display_name: name.clone(),
                        description: String::new(),
                        author: String::new(),
                        source,
                        path: None,
                    },
                );
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(Error::new(Code::SourceRead, &manifest_path, error)),
    }

    let packages_dir = project.inside("Packages")?;
    if packages_dir.is_dir() {
        for entry in fs::read_dir(&packages_dir).into_iter().flatten().flatten() {
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let folder_name = entry.file_name().to_string_lossy().into_owned();
            let rel = Path::new("Packages")
                .join(&folder_name)
                .join("package.json");
            let Ok(pkg_json) = project.inside(&rel) else {
                continue;
            };
            if !pkg_json.is_file() {
                continue;
            }
            let content = match text::read(&pkg_json) {
                Ok(content) => content,
                Err(error) => return Err(Error::new(Code::SourceRead, &pkg_json, error)),
            };
            let meta: Value = serde_json::from_str(&content)
                .map_err(|error| Error::new(Code::SourceCorrupt, &pkg_json, error))?;
            let name = meta["name"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(&folder_name)
                .to_string();
            let display_name = meta["displayName"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(&name)
                .to_string();
            let description = meta["description"].as_str().unwrap_or_default().to_string();
            let version = meta["version"].as_str().unwrap_or_default().to_string();
            let author = match &meta["author"] {
                Value::String(text) => text.clone(),
                Value::Object(obj) => obj
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                _ => String::new(),
            };
            let folder_path = Some(entry.path());
            if let Some(existing) = by_name.get_mut(&name) {
                if !display_name.is_empty() {
                    existing.display_name = display_name;
                }
                if !description.is_empty() {
                    existing.description = description;
                }
                if !author.is_empty() {
                    existing.author = author;
                }
                if existing.version.is_empty() {
                    existing.version = version;
                }
                existing.path = folder_path;
            } else {
                by_name.insert(
                    name.clone(),
                    UnityPackage {
                        name,
                        version,
                        display_name,
                        description,
                        author,
                        source: UnityPackageSource::Embedded,
                        path: folder_path,
                    },
                );
            }
        }
    }

    let mut list: Vec<UnityPackage> = by_name.into_values().collect();
    list.sort_by_cached_key(|pkg| (pkg.name.to_lowercase(), pkg.name.clone()));
    Ok(list)
}

fn classify_dependency(name: &str, target: &str) -> UnityPackageSource {
    if target.starts_with("file:") {
        UnityPackageSource::File
    } else if target.contains(".git")
        || target.starts_with("git+")
        || target.starts_with("https://")
        || target.starts_with("http://")
        || target.starts_with("ssh://")
    {
        UnityPackageSource::Git
    } else if name.starts_with("com.unity.modules.") {
        UnityPackageSource::BuiltIn
    } else {
        UnityPackageSource::Registry
    }
}

pub(crate) fn plugin_references(project: &ProjectDir) -> Result<Vec<PluginReference>, Error> {
    Ok(packages(project)?
        .into_iter()
        .map(|pkg| PluginReference {
            name: pkg.name,
            enabled: true,
        })
        .collect())
}

pub(crate) fn project_plugins(
    project: &ProjectDir,
    reporter: &Reporter<Plugin>,
) -> (Vec<Plugin>, Vec<Error>) {
    match packages(project) {
        Ok(items) => {
            let default_dir = project.dir.join("Packages");
            let plugins = items
                .into_iter()
                .map(|pkg| {
                    let plugin = Plugin {
                        name: pkg.name.clone(),
                        friendly_name: pkg.display_name,
                        description: pkg.description,
                        category: format!("{:?}", pkg.source),
                        version: pkg.version,
                        created_by: pkg.author,
                        enabled_by_default: true,
                        experimental: false,
                        beta: false,
                        can_contain_content: false,
                        modules: Vec::new(),
                        path: pkg.path.unwrap_or_else(|| default_dir.clone()),
                        icon: None,
                        source: PluginSource::Project,
                    };
                    reporter.found(plugin.clone());
                    plugin
                })
                .collect();
            (plugins, Vec::new())
        }
        Err(error) => (Vec::new(), vec![error]),
    }
}

pub fn find_editor(engine: &Path) -> Option<PathBuf> {
    if engine.is_file() {
        let name = engine.file_name()?.to_string_lossy();
        return (name.eq_ignore_ascii_case("Unity.exe") || name == "Unity")
            .then(|| engine.to_path_buf());
    }
    if !engine.is_dir() {
        return None;
    }
    [
        "Editor/Unity.exe",
        "Unity.app/Contents/MacOS/Unity",
        "Contents/MacOS/Unity",
        "Editor/Unity",
        "Unity.exe",
    ]
    .into_iter()
    .map(|rel| engine.join(rel))
    .find(|file| file.is_file())
}

pub(crate) fn inspect_install(
    candidate: &Path,
    version_hint: Option<&str>,
) -> Option<(PathBuf, PathBuf, Version)> {
    let root = normalize_root(candidate);
    let editor = find_editor(&root)?;
    let version = version_hint
        .and_then(parse_unity_version)
        .or_else(|| {
            root.file_name()
                .and_then(|n| parse_unity_version(&n.to_string_lossy()))
        })
        .or_else(|| plist_version(&root.join("Unity.app/Contents/Info.plist")))
        .or_else(|| plist_version(&root.join("Contents/Info.plist")))?;
    Some((root, editor, version))
}

pub(crate) fn detect_dir(dir: &Path) -> Option<(PathBuf, PathBuf, Version)> {
    let is_editor_dir =
        dir.join("Editor/Unity.exe").is_file() || dir.join("Editor/Unity").is_file();
    let is_app_bundle = dir
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
        && dir.join("Contents/MacOS/Unity").is_file();
    let is_versioned_mac_dir = dir.join("Unity.app/Contents/MacOS/Unity").is_file()
        && dir
            .file_name()
            .and_then(|name| parse_unity_version(&name.to_string_lossy()))
            .is_some();
    if !(is_editor_dir || is_app_bundle || is_versioned_mac_dir) {
        return None;
    }
    inspect_install(dir, None)
}

fn normalize_root(candidate: &Path) -> PathBuf {
    if candidate.is_file()
        && let Some(parent) = candidate.parent()
    {
        if parent
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("Editor"))
            && let Some(root) = parent.parent()
        {
            return root.to_path_buf();
        }
        if parent.file_name().is_some_and(|name| name == "MacOS")
            && let Some(contents) = parent.parent()
            && let Some(app) = contents.parent()
        {
            return normalize_app_root(app);
        }
        return parent.to_path_buf();
    }
    if candidate
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
    {
        return normalize_app_root(candidate);
    }
    candidate.to_path_buf()
}

fn normalize_app_root(app: &Path) -> PathBuf {
    if let Some(parent) = app.parent()
        && let Some(name) = parent.file_name()
        && parse_unity_version(&name.to_string_lossy()).is_some()
    {
        return parent.to_path_buf();
    }
    app.to_path_buf()
}

fn parse_unity_version(text: &str) -> Option<Version> {
    let trimmed = text.trim();
    if let Some(version) = Version::parse(trimmed) {
        return Some(version);
    }
    let bytes = trimmed.as_bytes();
    for (index, &byte) in bytes.iter().enumerate() {
        if !byte.is_ascii_digit() {
            continue;
        }
        let valid_start = index == 0 || matches!(bytes[index - 1], b' ' | b'_' | b'-');
        if !valid_start {
            continue;
        }
        if let Some(version) = Version::parse(&trimmed[index..]) {
            return Some(version);
        }
    }
    None
}

fn plist_version(path: &Path) -> Option<Version> {
    let text = text::read(path).ok()?;
    for key in ["CFBundleVersion", "CFBundleShortVersionString"] {
        let needle = format!("<key>{key}</key>");
        if let Some((_, after)) = text.split_once(&needle)
            && let Some((_, rest)) = after.split_once("<string>")
            && let Some((value, _)) = rest.split_once("</string>")
            && let Some(version) = parse_unity_version(value)
        {
            return Some(version);
        }
    }
    None
}

pub(crate) fn read_hub(hub_dir: &Path) -> (Read<(Option<String>, PathBuf)>, Option<PathBuf>) {
    let mut read = Read::default();
    let editors_v1 = hub_dir.join("editors.json");
    if let Some(value) = read_json(&editors_v1, &mut read) {
        match value {
            Value::Object(map) => {
                for (key, entry) in map {
                    let version = entry
                        .get("version")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .or_else(|| (!key.is_empty()).then_some(key));
                    if let Some(path) = extract_location(&entry["location"]) {
                        read.items.push((version, path));
                    }
                }
            }
            _ => read.errors.push(Error::new(
                Code::SourceCorrupt,
                editors_v1,
                "expected an object",
            )),
        }
    }

    let editors_v2 = hub_dir.join("editors-v2.json");
    if let Some(value) = read_json(&editors_v2, &mut read) {
        let list = value
            .get("data")
            .and_then(Value::as_array)
            .or_else(|| value.as_array());
        match list {
            Some(items) => {
                for entry in items {
                    let version = entry
                        .get("version")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    let path = extract_location(&entry["location"])
                        .or_else(|| extract_location(&entry["path"]));
                    if let Some(path) = path {
                        read.items.push((version, path));
                    }
                }
            }
            None => read.errors.push(Error::new(
                Code::SourceCorrupt,
                editors_v2,
                "expected a list",
            )),
        }
    }

    let secondary = read_secondary_install_path(&hub_dir.join("secondaryInstallPath.json"));
    (read, secondary)
}

fn read_secondary_install_path(file: &Path) -> Option<PathBuf> {
    let text = text::read(file).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = serde_json::from_str::<String>(trimmed)
        .unwrap_or_else(|_| trimmed.trim_matches('"').to_string());
    (!path.is_empty()).then(|| PathBuf::from(path))
}

fn extract_location(value: &Value) -> Option<PathBuf> {
    match value {
        Value::String(path) if !path.is_empty() => Some(PathBuf::from(path)),
        Value::Array(items) => items
            .iter()
            .find_map(|item| item.as_str().filter(|s| !s.is_empty()).map(PathBuf::from)),
        _ => None,
    }
}

fn read_json(file: &Path, read: &mut Read<(Option<String>, PathBuf)>) -> Option<Value> {
    let text = match text::read(file) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return None,
        Err(error) => {
            read.errors.push(Error::new(Code::SourceRead, file, error));
            return None;
        }
    };
    read.present = true;
    serde_json::from_str(&text)
        .map_err(|error| {
            read.errors
                .push(Error::new(Code::SourceCorrupt, file, error));
        })
        .ok()
}

pub fn match_engine<'a>(version: &str, engines: &'a [Engine]) -> Option<&'a Engine> {
    let version = version.trim();
    if version.is_empty() || version == "Unknown" {
        return None;
    }
    let candidates: Vec<&Engine> = engines
        .iter()
        .filter(|engine| engine.family == EngineFamily::Unity && engine.editor.is_some())
        .collect();

    if let Some(exact_folder) = candidates
        .iter()
        .copied()
        .filter(|engine| {
            engine
                .path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(version))
        })
        .max_by_key(|engine| engine.version)
    {
        return Some(exact_folder);
    }

    let parsed = Version::parse(version)?;
    let parts = version.split('.').count();
    if parts >= 3 {
        return candidates
            .into_iter()
            .filter(|engine| engine.version == parsed)
            .max_by_key(|engine| engine.version);
    }
    candidates
        .into_iter()
        .filter(|engine| {
            engine.version.major == parsed.major && engine.version.minor == parsed.minor
        })
        .max_by_key(|engine| engine.version)
}

pub(crate) fn recent_projects(hub_dir: &Path) -> Read<PathBuf> {
    let mut read = Read::default();
    let file = hub_dir.join("projects-v1.json");
    let text = match text::read(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return read,
        Err(error) => {
            read.errors.push(Error::new(Code::SourceRead, file, error));
            return read;
        }
    };
    read.present = true;
    let value: Value = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(error) => {
            read.errors
                .push(Error::new(Code::SourceCorrupt, file, error));
            return read;
        }
    };
    let mut seen = HashSet::new();
    let mut push = |path: &str| {
        if !path.is_empty() && seen.insert(path.to_string()) {
            read.items.push(PathBuf::from(path));
        }
    };
    match value.get("data") {
        Some(Value::Object(map)) => {
            for (key, entry) in map {
                let path = entry
                    .get("path")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(key);
                push(path);
            }
        }
        Some(Value::Array(items)) => {
            for entry in items {
                if let Some(path) = entry.get("path").and_then(Value::as_str) {
                    push(path);
                }
            }
        }
        _ => {}
    }
    read
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_unity_version_and_revision() {
        let text =
            "m_EditorVersion: 2022.3.10f1\nm_EditorVersionWithRevision: 2022.3.10f1 (abc123)\n";
        assert_eq!(unity_version(text).as_deref(), Some("2022.3.10f1"));
        assert_eq!(
            unity_revision(text).as_deref(),
            Some("2022.3.10f1 (abc123)")
        );
        assert_eq!(unity_version("other"), None);
    }

    #[test]
    fn parses_unity_6_and_legacy_versions() {
        assert_eq!(
            parse_unity_version("6000.0.23f1"),
            Some(Version {
                major: 6000,
                minor: 0,
                patch: 23
            })
        );
        assert_eq!(
            parse_unity_version("Unity 2022.3.10f1"),
            Some(Version {
                major: 2022,
                minor: 3,
                patch: 10
            })
        );
    }
}
