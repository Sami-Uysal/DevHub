use crate::{
    Code, Error,
    detect::{Engine, Locations},
    engines::{self, EngineFamily},
    files::{self, ProjectDir},
    jobs::Control,
    launch, paths,
    store::{Store, VAULT},
};
use flate2::read::GzDecoder;
use serde::Serialize;
use std::{
    fs,
    io::{self, BufReader, ErrorKind, Read},
    path::{Component, Path, PathBuf},
    process::Command,
    time::UNIX_EPOCH,
};

const MAX_SCAN_DEPTH: usize = 6;
const MAX_TAR_ENTRIES: usize = 50_000;
const MAX_PATHNAME_BYTES: usize = 4096;
const MAX_HEADER_BYTES: usize = 64 * 1024;
const SAMPLE_LIMIT: usize = 16;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnityVaultPackage {
    pub path: PathBuf,
    pub name: String,
    pub category: String,
    pub size: u64,
    pub modified: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnityPackageMeta {
    pub asset_count: usize,
    pub sample_assets: Vec<String>,
    pub root_folder: Option<String>,
    pub unsafe_paths: Vec<String>,
}

pub fn default_vault_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        paths::variable("APPDATA").map(|dir| dir.join("Unity").join("Asset Store-5.x"))
    } else if cfg!(target_os = "macos") {
        paths::variable("HOME").map(|home| home.join("Library/Unity/Asset Store-5.x"))
    } else {
        paths::variable("XDG_DATA_HOME")
            .or_else(|| paths::variable("HOME").map(|home| home.join(".local/share")))
            .map(|dir| dir.join("unity3d").join("Asset Store-5.x"))
    }
}

pub fn vault_dir(store: &Store) -> Result<Option<PathBuf>, Error> {
    let config = store.read(&VAULT)?;
    Ok(config
        .unity_vault_dir
        .filter(|dir| !dir.trim().is_empty())
        .map(PathBuf::from)
        .or_else(default_vault_dir))
}

pub fn set_vault_dir(store: &Store, dir: &Path) -> Result<(), Error> {
    let value = paths::absolute(dir).to_string_lossy().into_owned();
    store
        .update(&VAULT, |config| {
            config.unity_vault_dir = Some(value);
        })
        .map(drop)
}

pub fn is_unitypackage(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("unitypackage"))
}

pub fn scan_vault(root: &Path, control: &Control) -> Result<Vec<UnityVaultPackage>, Error> {
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    let mut pending = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = pending.pop() {
        control.check()?;
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(Error::new(Code::ScanDirectory, &dir, error)),
        };
        for entry in entries.flatten() {
            control.check()?;
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            let path = entry.path();
            if kind.is_dir() {
                if depth < MAX_SCAN_DEPTH {
                    pending.push((path, depth + 1));
                }
            } else if kind.is_file() && is_unitypackage(&path) {
                let Ok(metadata) = entry.metadata() else {
                    continue;
                };
                let name = path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let category = path
                    .parent()
                    .and_then(|parent| parent.strip_prefix(root).ok())
                    .map(|rel| {
                        rel.components()
                            .filter_map(|c| match c {
                                Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
                                _ => None,
                            })
                            .collect::<Vec<_>>()
                            .join("/")
                    })
                    .unwrap_or_default();
                let modified = metadata
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0.0, |d| d.as_millis() as f64);
                items.push(UnityVaultPackage {
                    path,
                    name,
                    category,
                    size: metadata.len(),
                    modified,
                });
            }
        }
    }
    items.sort_by_cached_key(|item| (item.name.to_lowercase(), item.path.clone()));
    Ok(items)
}

pub fn inspect_package(path: &Path, control: &Control) -> Result<UnityPackageMeta, Error> {
    if !is_unitypackage(path) {
        return Err(Error::new(
            Code::InvalidName,
            path,
            "not a .unitypackage file",
        ));
    }
    let meta =
        fs::symlink_metadata(path).map_err(|error| Error::new(Code::FileRead, path, error))?;
    if !meta.is_file() {
        return Err(Error::new(
            Code::UnsafePath,
            path,
            "package is not a regular file",
        ));
    }
    let file = fs::File::open(path).map_err(|error| Error::new(Code::FileRead, path, error))?;
    let mut reader = GzDecoder::new(BufReader::new(file));

    let corrupt = |detail: &str| Error::new(Code::FileCorrupt, path, detail);
    let mut header = [0u8; 512];
    let mut seen_headers = 0usize;
    let mut long_name: Option<String> = None;
    let mut pax_path: Option<String> = None;
    let mut asset_count = 0usize;
    let mut sample_assets = Vec::new();
    let mut unsafe_paths = Vec::new();
    let mut root_folder: Option<String> = None;
    let mut root_consistent = true;

    loop {
        control.check()?;
        let read = read_full_or_eof(&mut reader, &mut header)
            .map_err(|_| corrupt("corrupt gzip stream"))?;
        if read == 0 {
            break;
        }
        if read < 512 {
            return Err(corrupt("truncated tar header"));
        }
        if header.iter().all(|&b| b == 0) {
            break;
        }
        if !valid_tar_checksum(&header) {
            return Err(corrupt("invalid tar header checksum"));
        }
        seen_headers += 1;
        if seen_headers > MAX_TAR_ENTRIES {
            return Err(Error::new(
                Code::PackageUnsupported,
                path,
                "package contains too many entries",
            ));
        }

        let size = parse_tar_size(&header[124..136]).ok_or_else(|| corrupt("invalid tar size"))?;
        let typeflag = header[156];
        let raw_name = if let Some(name) = pax_path.take() {
            name
        } else if let Some(name) = long_name.take() {
            name
        } else {
            tar_entry_name(&header)
        };
        let padding = (512 - (size % 512)) % 512;

        if typeflag == b'L' {
            let data = read_bounded(&mut reader, size, MAX_HEADER_BYTES)
                .map_err(|_| corrupt("invalid GNU long name"))?;
            skip_bytes(&mut reader, padding).map_err(|_| corrupt("truncated tar padding"))?;
            let text = String::from_utf8_lossy(&data);
            long_name = Some(text.trim_end_matches('\0').to_string());
            continue;
        }
        if typeflag == b'x' {
            let data = read_bounded(&mut reader, size, MAX_HEADER_BYTES)
                .map_err(|_| corrupt("invalid PAX header"))?;
            skip_bytes(&mut reader, padding).map_err(|_| corrupt("truncated tar padding"))?;
            pax_path = parse_pax_path(&data);
            continue;
        }

        let is_pathname = (typeflag == 0 || typeflag == b'0')
            && (raw_name == "pathname" || raw_name.ends_with("/pathname"));
        if is_pathname {
            let data = read_bounded(&mut reader, size, MAX_PATHNAME_BYTES)
                .map_err(|_| corrupt("invalid pathname entry"))?;
            skip_bytes(&mut reader, padding).map_err(|_| corrupt("truncated tar padding"))?;
            let content = String::from_utf8_lossy(&data);
            let asset_path = content.lines().next().unwrap_or_default().trim();
            if asset_path.is_empty() {
                continue;
            }
            if !is_safe_asset_path(asset_path) {
                if unsafe_paths.len() < SAMPLE_LIMIT {
                    unsafe_paths.push(asset_path.to_string());
                }
                continue;
            }
            asset_count += 1;
            if sample_assets.len() < SAMPLE_LIMIT {
                sample_assets.push(asset_path.to_string());
            }
            if root_consistent {
                if let Some(folder) = first_assets_subfolder(asset_path) {
                    match &root_folder {
                        None => root_folder = Some(folder.to_string()),
                        Some(existing) if !existing.eq_ignore_ascii_case(folder) => {
                            root_consistent = false;
                            root_folder = None;
                        }
                        Some(_) => {}
                    }
                } else {
                    root_consistent = false;
                    root_folder = None;
                }
            }
        } else {
            skip_bytes(&mut reader, size.saturating_add(padding))
                .map_err(|_| corrupt("truncated tar entry body"))?;
        }
    }

    if seen_headers == 0 {
        return Err(corrupt("empty or invalid tar archive"));
    }

    Ok(UnityPackageMeta {
        asset_count,
        sample_assets,
        root_folder,
        unsafe_paths,
    })
}

pub fn import_command(editor: &Path, project: &ProjectDir, package: &Path) -> Command {
    let args = vec![
        "-importPackage".to_string(),
        package.to_string_lossy().into_owned(),
    ];
    engines::adapter(EngineFamily::Unity).editor_command(editor, Some(project), &args)
}

pub fn import_into_project(
    package: &Path,
    project_path: &Path,
    locations: &Locations,
    engines: &[Engine],
    control: &Control,
) -> Result<PathBuf, Error> {
    let project = ProjectDir::open(project_path)?;
    project.require_family(EngineFamily::Unity)?;
    let meta = inspect_package(package, control)?;
    if !meta.unsafe_paths.is_empty() {
        return Err(Error::new(
            Code::UnsafePath,
            package,
            "package contains unsafe asset paths",
        ));
    }
    let editor = launch::project_editor(&project.path, locations, engines)?;
    let command = import_command(&editor, &project, package);
    launch::spawn(command, &editor)?;
    Ok(editor)
}

pub fn is_safe_asset_path(raw: &str) -> bool {
    if raw.is_empty() || raw.contains('\0') || raw.contains('\\') || raw.starts_with('/') {
        return false;
    }
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return false;
    }
    for part in raw.split('/') {
        if part.is_empty() || part == "." || part == ".." || !files::is_file_name(part) {
            return false;
        }
    }
    true
}

fn first_assets_subfolder(asset_path: &str) -> Option<&str> {
    let mut parts = asset_path.split('/');
    let root = parts.next()?;
    if !root.eq_ignore_ascii_case("Assets") {
        return None;
    }
    let folder = parts.next()?;
    // Only treat it as a root folder if there is at least one item inside it.
    parts.next()?;
    Some(folder)
}

fn read_full_or_eof(reader: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        match reader.read(&mut buf[total..]) {
            Ok(0) => return Ok(total),
            Ok(n) => total += n,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(total)
}

fn read_bounded(reader: &mut impl Read, size: u64, limit: usize) -> io::Result<Vec<u8>> {
    if size > limit as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "entry too large",
        ));
    }
    let mut buf = Vec::with_capacity(size as usize);
    reader.take(size).read_to_end(&mut buf)?;
    if buf.len() as u64 != size {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "truncated entry",
        ));
    }
    Ok(buf)
}

fn skip_bytes(reader: &mut impl Read, count: u64) -> io::Result<()> {
    if count == 0 {
        return Ok(());
    }
    let skipped = io::copy(&mut reader.take(count), &mut io::sink())?;
    if skipped != count {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "truncated body",
        ));
    }
    Ok(())
}

fn valid_tar_checksum(header: &[u8; 512]) -> bool {
    let stored = match parse_tar_octal(&header[148..156]) {
        Some(value) => value,
        None => return false,
    };
    let mut unsigned_sum: u64 = 0;
    let mut signed_sum: i64 = 0;
    for (index, &byte) in header.iter().enumerate() {
        let value = if (148..156).contains(&index) {
            b' '
        } else {
            byte
        };
        unsigned_sum += u64::from(value);
        signed_sum += i64::from(value as i8);
    }
    stored == unsigned_sum || stored as i64 == signed_sum
}

fn parse_tar_octal(field: &[u8]) -> Option<u64> {
    let text = String::from_utf8_lossy(field);
    let trimmed = text.trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    if trimmed.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(trimmed, 8).ok()
}

fn parse_tar_size(field: &[u8]) -> Option<u64> {
    if let Some(&first) = field.first()
        && first & 0x80 != 0
    {
        // GNU base-256 encoding (only non-negative sizes supported).
        if first & 0x40 != 0 {
            return None;
        }
        let mut value = u64::from(first & 0x3f);
        for &byte in &field[1..] {
            value = value.checked_shl(8)?.checked_add(u64::from(byte))?;
        }
        return Some(value);
    }
    parse_tar_octal(field)
}

fn tar_entry_name(header: &[u8; 512]) -> String {
    let name = cstring(&header[0..100]);
    let prefix = if &header[257..263] == b"ustar\0" || &header[257..263] == b"ustar " {
        cstring(&header[345..500])
    } else {
        String::new()
    };
    if prefix.is_empty() {
        name
    } else {
        format!("{prefix}/{name}")
    }
}

fn cstring(field: &[u8]) -> String {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).into_owned()
}

fn parse_pax_path(data: &[u8]) -> Option<String> {
    let mut rest = data;
    while !rest.is_empty() {
        let space = rest.iter().position(|&b| b == b' ')?;
        let len: usize = std::str::from_utf8(&rest[..space]).ok()?.parse().ok()?;
        if len <= space + 1 || len > rest.len() {
            return None;
        }
        let record = &rest[space + 1..len];
        rest = &rest[len..];
        let line = record.strip_suffix(b"\n").unwrap_or(record);
        if let Some(value) = line.strip_prefix(b"path=") {
            return Some(String::from_utf8_lossy(value).into_owned());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_unity_asset_paths() {
        assert!(is_safe_asset_path("Assets/MyPack/Scripts/Player.cs"));
        assert!(is_safe_asset_path("Assets/README.txt"));
        for bad in [
            "",
            "/Assets/Evil.cs",
            "Assets/../Evil.cs",
            "../Evil.cs",
            "C:/Assets/Evil.cs",
            "Assets\\Evil.cs",
            "Assets/./Evil.cs",
            "Assets/con/Evil.cs",
        ] {
            assert!(!is_safe_asset_path(bad), "{bad}");
        }
    }
}
