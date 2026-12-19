use crate::{
    Code, Error,
    engines::EngineFamily,
    epic::http::{Allowed, Http, Request, detached, query},
    files::{self, ProjectDir},
    jobs::Control,
    store::Store,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha1::{Digest as _, Sha1};
use sha2::Sha256;
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Cursor, Read},
    path::{Component, Path, PathBuf},
    process,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use zip::ZipArchive;

pub const GODOT_API: Allowed = Allowed {
    domains: &["godotengine.org"],
    hosts: &[],
};

pub const GODOT_DOWNLOAD: Allowed = Allowed {
    domains: &[
        "godotengine.org",
        "github.com",
        "githubusercontent.com",
        "gitlab.com",
        "codeberg.org",
        "bitbucket.org",
    ],
    hosts: &[],
};

const API_BASE: &str = "https://godotengine.org/asset-library/api";
const ARCHIVE_LIMIT: u64 = 128 << 20;
const ICON_LIMIT: u64 = 4 << 20;
const UNPACKED_LIMIT: u64 = 256 << 20;
const MAX_ARCHIVE_FILES: usize = 10_000;
const ICONS_DIR: &str = "godot-icons";
const DEFAULT_MAX_RESULTS: u32 = 40;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GodotSort {
    #[default]
    Updated,
    Name,
    License,
}

impl GodotSort {
    pub const ALL: [Self; 3] = [Self::Updated, Self::Name, Self::License];

    pub const fn as_api(self) -> &'static str {
        match self {
            Self::Updated => "updated",
            Self::Name => "name",
            Self::License => "cost",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GodotQuery {
    pub filter: String,
    pub godot_version: Option<String>,
    pub sort: GodotSort,
    pub page: u32,
    pub max_results: u32,
}

impl Default for GodotQuery {
    fn default() -> Self {
        Self {
            filter: String::new(),
            godot_version: None,
            sort: GodotSort::Updated,
            page: 0,
            max_results: DEFAULT_MAX_RESULTS,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GodotAsset {
    pub id: String,
    pub title: String,
    pub author: String,
    pub category: String,
    pub godot_version: String,
    pub license: String,
    pub version: String,
    pub modify_date: String,
    pub support_level: String,
    pub icon_url: Option<String>,
    pub description: String,
    pub browse_url: Option<String>,
    pub download_url: Option<String>,
    pub download_hash: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GodotSearch {
    pub items: Vec<GodotAsset>,
    pub page: u32,
    pub pages: u32,
    pub total: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GodotInstalled {
    pub project: PathBuf,
    pub addon_dirs: Vec<String>,
    pub files: usize,
    pub size: u64,
}

pub struct GodotLibrary {
    store: Arc<Store>,
    api: String,
    api_http: Http,
    download_http: Http,
}

impl GodotLibrary {
    pub fn new(store: Arc<Store>) -> Self {
        Self {
            store,
            api: API_BASE.into(),
            api_http: Http::new(&GODOT_API, None),
            download_http: Http::new(&GODOT_DOWNLOAD, None),
        }
    }

    pub fn local(store: Arc<Store>, port: u16) -> Self {
        let base = format!("http://127.0.0.1:{port}");
        Self {
            store,
            api: base.clone(),
            api_http: Http::new(&GODOT_API, Some(base.clone())),
            download_http: Http::new(&GODOT_DOWNLOAD, Some(base)),
        }
    }

    pub fn api_http(&self) -> &Http {
        &self.api_http
    }

    pub fn download_http(&self) -> &Http {
        &self.download_http
    }

    pub fn search(&self, params: &GodotQuery, control: &Control) -> Result<GodotSearch, Error> {
        let max_results = params.max_results.clamp(1, 100).to_string();
        let page = params.page.to_string();
        let mut fields: Vec<(&str, &str)> = vec![
            ("type", "addon"),
            ("sort", params.sort.as_api()),
            ("max_results", &max_results),
            ("page", &page),
        ];
        let filter = params.filter.trim();
        if !filter.is_empty() {
            fields.push(("filter", filter));
        }
        let version = params
            .godot_version
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty());
        if let Some(version) = version {
            fields.push(("godot_version", version));
        }
        let url = format!("{}/asset?{}", self.api, query(&fields));
        let reply = self
            .api_http
            .call(&Request::get("godot-search", url), control)?;
        let value = reply.json()?;
        parse_search(&value).ok_or_else(|| reply.unexpected("invalid asset list"))
    }

    pub fn detail(&self, asset_id: &str, control: &Control) -> Result<GodotAsset, Error> {
        validate_asset_id(asset_id)?;
        let url = format!("{}/asset/{asset_id}", self.api);
        let reply = self
            .api_http
            .call(&Request::get("godot-detail", url), control)?;
        let value = reply.json()?;
        parse_asset(&value).ok_or_else(|| reply.unexpected("invalid asset detail"))
    }

    pub fn icon(&self, url: &str) -> Result<PathBuf, Error> {
        self.download_http.allowed(url)?;
        let name = hex(&Sha1::digest(url.as_bytes()));
        let dir = self.store.dir().join(ICONS_DIR);
        let path = dir.join(name);
        if path.is_file() {
            return Ok(path);
        }
        let bytes = self
            .download_http
            .download("godot-icon", url, ICON_LIMIT)
            .map_err(|(_, error)| error)?;
        let failed = |error: io::Error| Error::new(Code::FileWrite, &path, error);
        fs::create_dir_all(&dir).map_err(failed)?;
        files::overwrite(&path, &bytes).map_err(failed)?;
        Ok(path)
    }

    pub fn install_addon(
        &self,
        asset: &GodotAsset,
        project: &Path,
        control: &Control,
    ) -> Result<GodotInstalled, Error> {
        let fetched;
        let full = if asset
            .download_url
            .as_deref()
            .is_some_and(|url| !url.is_empty())
        {
            asset
        } else {
            fetched = self.detail(&asset.id, control)?;
            &fetched
        };
        let url = full
            .download_url
            .as_deref()
            .filter(|url| !url.is_empty())
            .ok_or_else(|| {
                Error::new(
                    Code::DownloadIncomplete,
                    &full.id,
                    "missing download URL for addon",
                )
            })?;
        self.download_http.allowed(url)?;
        let http = self.download_http.clone();
        let target_url = url.to_string();
        let bytes = detached(control, move || {
            http.download("godot-archive", &target_url, ARCHIVE_LIMIT)
                .map_err(|(_, error)| error)
        })?;
        verify_sha256_if_present(&bytes, full.download_hash.as_deref(), url)?;
        install_addon_archive(&bytes, &full.title, &full.id, project, control)
    }
}

pub fn asset_page_url(asset_id: &str) -> String {
    format!("https://godotengine.org/asset-library/asset/{asset_id}")
}

pub fn safe_browse_url(url: &str) -> Option<&str> {
    let trimmed = url.trim();
    trimmed.starts_with("https://").then_some(trimmed)
}

fn validate_asset_id(asset_id: &str) -> Result<(), Error> {
    if !asset_id.is_empty() && asset_id.bytes().all(|byte| byte.is_ascii_digit()) {
        Ok(())
    } else {
        Err(Error::new(
            Code::InvalidName,
            asset_id,
            "Godot asset ID must contain only ASCII digits",
        ))
    }
}

fn verify_sha256_if_present(
    bytes: &[u8],
    expected: Option<&str>,
    source: &str,
) -> Result<(), Error> {
    let Some(expected) = expected.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    if expected.len() == 64 && expected.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        let actual = hex(&Sha256::digest(bytes));
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(Error::new(
                Code::DownloadCorrupt,
                source,
                "SHA-256 digest does not match asset metadata",
            ));
        }
    }
    Ok(())
}

fn parse_search(value: &Value) -> Option<GodotSearch> {
    let result = value.get("result")?.as_array()?;
    let items = result.iter().filter_map(parse_asset).collect();
    Some(GodotSearch {
        items,
        page: value_u32(value.get("page")).unwrap_or(0),
        pages: value_u32(value.get("pages")).unwrap_or(0),
        total: value_u32(value.get("total_items")).unwrap_or(result.len() as u32),
    })
}

fn parse_asset(value: &Value) -> Option<GodotAsset> {
    let id = value_string(value.get("asset_id"))?;
    let title = value_string(value.get("title")).unwrap_or_else(|| id.clone());
    let version = value_string(value.get("version_string"))
        .filter(|s| !s.is_empty())
        .or_else(|| value_string(value.get("version")))
        .unwrap_or_default();
    let icon_url = value_string(value.get("icon_url")).filter(|s| !s.is_empty());
    let browse_url = value_string(value.get("browse_url")).filter(|s| !s.is_empty());
    let download_url = value_string(value.get("download_url")).filter(|s| !s.is_empty());
    let download_hash = value_string(value.get("download_hash")).filter(|s| !s.is_empty());
    Some(GodotAsset {
        id,
        title,
        author: value_string(value.get("author")).unwrap_or_default(),
        category: value_string(value.get("category")).unwrap_or_default(),
        godot_version: value_string(value.get("godot_version")).unwrap_or_default(),
        license: value_string(value.get("cost")).unwrap_or_default(),
        version,
        modify_date: value_string(value.get("modify_date")).unwrap_or_default(),
        support_level: value_string(value.get("support_level")).unwrap_or_default(),
        icon_url,
        description: value_string(value.get("description")).unwrap_or_default(),
        browse_url,
        download_url,
        download_hash,
    })
}

fn value_string(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.clone()),
        Value::Number(num) => Some(num.to_string()),
        _ => None,
    }
}

fn value_u32(value: Option<&Value>) -> Option<u32> {
    match value? {
        Value::Number(num) => num.as_u64().and_then(|v| u32::try_from(v).ok()),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

struct ArchiveEntry {
    index: usize,
    segments: Vec<String>,
    is_dir: bool,
}

struct StageGuard {
    path: PathBuf,
    active: bool,
}

impl StageGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, active: true }
    }

    fn clean(mut self) {
        self.active = false;
        let _ = fs::remove_dir_all(&self.path);
    }
}

impl Drop for StageGuard {
    fn drop(&mut self) {
        if self.active {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

pub fn install_addon_archive(
    archive_bytes: &[u8],
    title: &str,
    asset_id: &str,
    project_path: &Path,
    control: &Control,
) -> Result<GodotInstalled, Error> {
    let project = ProjectDir::open(project_path)?;
    project.require_family(EngineFamily::Godot)?;

    let mut archive = ZipArchive::new(Cursor::new(archive_bytes))
        .map_err(|error| Error::new(Code::DownloadCorrupt, project_path, error))?;
    if archive.len() > MAX_ARCHIVE_FILES {
        return Err(Error::new(
            Code::PackageUnsupported,
            project_path,
            "archive contains too many files",
        ));
    }

    // Pass 1: validate every entry and reject unsafe paths / symlinks / oversized archives.
    let mut entries = Vec::with_capacity(archive.len());
    let mut declared_total: u64 = 0;
    for index in 0..archive.len() {
        control.check()?;
        let entry = archive
            .by_index(index)
            .map_err(|error| Error::new(Code::DownloadCorrupt, project_path, error))?;
        let raw_name = entry
            .name()
            .map_err(|error| Error::new(Code::UnsafePath, project_path, error))?
            .into_owned();
        let is_symlink = entry.is_symlink()
            || entry
                .unix_mode()
                .is_some_and(|mode| (mode & 0o170000) == 0o120000);
        if is_symlink {
            return Err(Error::new(
                Code::UnsafePath,
                &raw_name,
                "archive contains a symbolic link",
            ));
        }
        let is_dir = entry.is_dir() || raw_name.ends_with('/');
        let segments = parse_safe_segments(&raw_name, is_dir)?;
        if segments.is_empty() {
            continue;
        }
        if !is_dir {
            declared_total = declared_total.saturating_add(entry.size());
            if declared_total > UNPACKED_LIMIT {
                return Err(Error::new(
                    Code::PackageUnsupported,
                    project_path,
                    "archive exceeds maximum extracted size",
                ));
            }
        }
        entries.push(ArchiveEntry {
            index,
            segments,
            is_dir,
        });
    }

    // Strip a single common top-level directory (typical GitHub/GitLab archives).
    let strip_root = common_single_root(&entries);
    let stripped: Vec<(usize, Vec<String>, bool)> = entries
        .into_iter()
        .filter_map(|entry| {
            let start = usize::from(strip_root);
            if entry.segments.len() <= start {
                return None;
            }
            Some((entry.index, entry.segments[start..].to_vec(), entry.is_dir))
        })
        .collect();

    let has_addons_tree = stripped.iter().any(|(_, segs, is_dir)| {
        !is_dir && segs.len() >= 2 && segs[0].eq_ignore_ascii_case("addons")
    });
    let has_root_plugin_cfg = stripped
        .iter()
        .any(|(_, segs, is_dir)| !is_dir && segs.len() == 1 && segs[0] == "plugin.cfg");

    let mut mapped: Vec<(usize, PathBuf)> = Vec::new();
    let mut addon_dirs = BTreeSet::new();
    if has_addons_tree {
        for (index, segs, is_dir) in &stripped {
            if *is_dir || segs.len() < 2 || !segs[0].eq_ignore_ascii_case("addons") {
                continue;
            }
            let slug = &segs[1];
            if !files::is_file_name(slug) {
                return Err(Error::new(Code::UnsafePath, slug, "invalid addon folder"));
            }
            let rel: PathBuf = segs[1..].iter().collect();
            addon_dirs.insert(slug.clone());
            mapped.push((*index, rel));
        }
    } else if has_root_plugin_cfg {
        let slug = fallback_slug(title, asset_id)?;
        addon_dirs.insert(slug.clone());
        for (index, segs, is_dir) in &stripped {
            if *is_dir {
                continue;
            }
            let mut rel = PathBuf::from(&slug);
            for part in segs {
                rel.push(part);
            }
            mapped.push((*index, rel));
        }
    } else {
        return Err(Error::new(
            Code::PackageUnsupported,
            project_path,
            "archive has no addons/ directory or plugin.cfg",
        ));
    }

    if mapped.is_empty() {
        return Err(Error::new(
            Code::PackageUnsupported,
            project_path,
            "archive contains no addon files",
        ));
    }

    // Pass 2: validate target paths against symlinks/junctions and extract into a staging folder.
    let addons_root = project.inside("addons")?;
    let mut targets = Vec::with_capacity(mapped.len());
    for (index, rel) in &mapped {
        let target = project.inside(Path::new("addons").join(rel))?;
        targets.push((*index, rel.clone(), target));
    }

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let stage_name = format!(".devhub-stage-{}-{stamp}", process::id());
    let stage_root = addons_root.join(stage_name);
    fs::create_dir_all(&stage_root)
        .map_err(|error| Error::new(Code::FileWrite, &stage_root, error))?;
    let guard = StageGuard::new(stage_root.clone());

    let mut written_total: u64 = 0;
    let total_files = targets.len() as u64;
    let mut staged_pairs = Vec::with_capacity(targets.len());

    for (pos, (index, rel, target)) in targets.into_iter().enumerate() {
        control.check()?;
        control.report(pos as u64, total_files, &target);
        let stage_file = stage_root.join(&rel);
        if let Some(parent) = stage_file.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| Error::new(Code::FileWrite, parent, error))?;
        }
        let mut entry = archive
            .by_index(index)
            .map_err(|error| Error::new(Code::DownloadCorrupt, project_path, error))?;
        let remaining = UNPACKED_LIMIT.saturating_sub(written_total);
        let mut limited = (&mut entry).take(remaining.saturating_add(1));
        let mut out = fs::File::create(&stage_file)
            .map_err(|error| Error::new(Code::FileWrite, &stage_file, error))?;
        let copied = io::copy(&mut limited, &mut out)
            .map_err(|error| Error::new(Code::FileWrite, &stage_file, error))?;
        written_total = written_total.saturating_add(copied);
        if written_total > UNPACKED_LIMIT {
            return Err(Error::new(
                Code::PackageUnsupported,
                project_path,
                "archive exceeds maximum extracted size",
            ));
        }
        out.sync_all()
            .map_err(|error| Error::new(Code::FileWrite, &stage_file, error))?;
        staged_pairs.push((stage_file, target));
    }

    for (stage_file, target) in &staged_pairs {
        control.check()?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| Error::new(Code::FileWrite, parent, error))?;
        }
        if let Err(rename_err) = files::replace(stage_file, target) {
            let bytes = fs::read(stage_file)
                .map_err(|error| Error::new(Code::FileRead, stage_file, error))?;
            files::overwrite(target, &bytes).map_err(|error| {
                Error::new(Code::FileWrite, target, format!("{rename_err}; {error}"))
            })?;
        }
    }

    guard.clean();
    Ok(GodotInstalled {
        project: project.path,
        addon_dirs: addon_dirs.into_iter().collect(),
        files: staged_pairs.len(),
        size: written_total,
    })
}

fn parse_safe_segments(raw: &str, is_dir: bool) -> Result<Vec<String>, Error> {
    let refuse = |detail: &str| Error::new(Code::UnsafePath, raw, detail);
    if raw.is_empty() || raw.contains('\0') || raw.contains('\\') || raw.starts_with('/') {
        return Err(refuse("unsafe archive entry path"));
    }
    let trimmed = if is_dir {
        raw.strip_suffix('/').unwrap_or(raw)
    } else {
        raw
    };
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    // Reject Windows drive prefixes like "C:" or "C:/...".
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(refuse("archive entry has a drive prefix"));
    }
    let mut segments = Vec::new();
    for part in trimmed.split('/') {
        if part.is_empty() || part == "." || part == ".." || !files::is_file_name(part) {
            return Err(refuse("invalid or traversing archive entry path"));
        }
        segments.push(part.to_string());
    }
    // Double-check with std::path::Component for extra assurance.
    let joined: PathBuf = segments.iter().collect();
    if !joined
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
    {
        return Err(refuse("archive entry is not a relative normal path"));
    }
    Ok(segments)
}

fn common_single_root(entries: &[ArchiveEntry]) -> bool {
    let Some(first) = entries
        .iter()
        .find(|entry| !entry.is_dir)
        .or_else(|| entries.first())
    else {
        return false;
    };
    let root = &first.segments[0];
    if root.eq_ignore_ascii_case("addons") {
        return false;
    }
    if entries
        .iter()
        .all(|entry| entry.segments.len() == 1 && !entry.is_dir)
    {
        return false;
    }
    entries
        .iter()
        .all(|entry| entry.segments.len() > 1 && entry.segments[0] == *root)
        || (entries.iter().all(|entry| entry.segments[0] == *root)
            && entries.iter().any(|entry| entry.segments.len() > 1))
}

fn fallback_slug(title: &str, asset_id: &str) -> Result<String, Error> {
    let mut slug = String::new();
    let mut prev_sep = false;
    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if matches!(ch, ' ' | '-' | '_') && !slug.is_empty() && !prev_sep {
            slug.push('_');
            prev_sep = true;
        }
    }
    let slug = slug.trim_matches('_').to_string();
    let candidate = if slug.is_empty() {
        let id_clean: String = asset_id
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect();
        if id_clean.is_empty() {
            "addon".into()
        } else {
            format!("addon_{id_clean}")
        }
    } else {
        slug
    };
    if files::is_file_name(&candidate) {
        Ok(candidate)
    } else {
        Ok(format!("addon_{candidate}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_only_godot_and_code_host_addresses() {
        let api = Http::new(&GODOT_API, None);
        assert!(
            api.allowed("https://godotengine.org/asset-library/api/asset")
                .is_ok()
        );
        assert!(
            api.allowed("http://godotengine.org/asset-library/api/asset")
                .is_err()
        );
        assert!(api.allowed("https://evil.example/asset").is_err());

        let dl = Http::new(&GODOT_DOWNLOAD, None);
        for ok in [
            "https://godotengine.org/asset-library/api/asset/1",
            "https://github.com/user/repo/archive/main.zip",
            "https://codeload.github.com/user/repo/zip/main",
            "https://raw.githubusercontent.com/user/repo/main/icon.png",
            "https://gitlab.com/user/repo/-/archive/main/repo.zip",
            "https://codeberg.org/user/repo/archive/main.zip",
            "https://bitbucket.org/user/repo/get/main.zip",
        ] {
            assert!(dl.allowed(ok).is_ok(), "{ok}");
        }
        for bad in [
            "http://github.com/user/repo/archive/main.zip",
            "https://evil-github.com/a.zip",
            "https://127.0.0.1/a.zip",
            "file:///tmp/a.zip",
        ] {
            assert_eq!(
                dl.allowed(bad).unwrap_err().code,
                Code::HostRefused,
                "{bad}"
            );
        }
    }

    #[test]
    fn validates_safe_archive_segments() {
        assert_eq!(
            parse_safe_segments("repo/addons/my_addon/plugin.cfg", false).unwrap(),
            vec!["repo", "addons", "my_addon", "plugin.cfg"]
        );
        for bad in [
            "../escape.txt",
            "addons/../../escape.txt",
            "/etc/passwd",
            "C:/evil.txt",
            "addons\\evil.txt",
            "addons/./plugin.cfg",
            "addons/con/plugin.cfg",
            "",
        ] {
            assert_eq!(
                parse_safe_segments(bad, false).unwrap_err().code,
                Code::UnsafePath,
                "{bad}"
            );
        }
    }
}
