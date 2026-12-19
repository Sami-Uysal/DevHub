mod mock;

use dev_hub::{
    Code, ProjectDir,
    detect::{Engine, EngineKind, Locations, Source, Version},
    engines::EngineFamily,
    jobs::Control,
    market::{
        godot::{GodotLibrary, GodotQuery, GodotSort, install_addon_archive},
        unity::{
            import_command, import_into_project, inspect_package, scan_vault, set_vault_dir,
            vault_dir,
        },
    },
    store::Store,
};
use flate2::{Compression, write::GzEncoder};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Write},
    path::Path,
    sync::Arc,
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

fn make_godot_project(root: &Path, name: &str) -> std::path::PathBuf {
    let dir = root.join(name);
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("project.godot");
    fs::write(
        &file,
        "config_version=5\n[application]\nconfig/name=\"Demo\"\nconfig/features=PackedStringArray(\"4.3\")\n",
    )
    .unwrap();
    file
}

fn make_unity_project(root: &Path, name: &str) -> std::path::PathBuf {
    let dir = root.join(name);
    let settings = dir.join("ProjectSettings");
    fs::create_dir_all(&settings).unwrap();
    fs::write(
        settings.join("ProjectVersion.txt"),
        "m_EditorVersion: 6000.0.23f1\n",
    )
    .unwrap();
    dir
}

fn make_zip(entries: &[(&str, &[u8], Option<u32>)]) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        for (name, data, mode) in entries {
            let mut opts =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            if let Some(perms) = mode {
                opts = opts.unix_permissions(*perms);
            }
            zip.start_file(*name, opts).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }
    cursor.into_inner()
}

fn write_tar_entry(out: &mut Vec<u8>, name: &str, data: &[u8]) {
    let mut header = [0u8; 512];
    let name_bytes = name.as_bytes();
    assert!(name_bytes.len() <= 100);
    header[..name_bytes.len()].copy_from_slice(name_bytes);
    header[100..108].copy_from_slice(b"0000644\0");
    header[108..116].copy_from_slice(b"0000000\0");
    header[116..124].copy_from_slice(b"0000000\0");
    let size_oct = format!("{:011o}\0", data.len());
    header[124..136].copy_from_slice(size_oct.as_bytes());
    header[136..148].copy_from_slice(b"00000000000\0");
    header[148..156].copy_from_slice(b"        ");
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    let checksum: u64 = header.iter().map(|&b| u64::from(b)).sum();
    let csum_oct = format!("{checksum:06o}\0 ");
    header[148..156].copy_from_slice(csum_oct.as_bytes());
    out.extend_from_slice(&header);
    out.extend_from_slice(data);
    let pad = (512 - (data.len() % 512)) % 512;
    out.resize(out.len() + pad, 0);
}

fn make_unitypackage(path: &Path, assets: &[(&str, &str, &[u8])]) {
    let mut tar = Vec::new();
    for (guid, asset_path, content) in assets {
        write_tar_entry(&mut tar, &format!("{guid}/pathname"), asset_path.as_bytes());
        write_tar_entry(&mut tar, &format!("{guid}/asset"), content);
        write_tar_entry(
            &mut tar,
            &format!("{guid}/asset.meta"),
            b"fileFormatVersion: 2\n",
        );
    }
    tar.resize(tar.len() + 1024, 0);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let file = fs::File::create(path).unwrap();
    let mut gz = GzEncoder::new(file, Compression::default());
    gz.write_all(&tar).unwrap();
    gz.finish().unwrap();
}

#[test]
fn godot_search_detail_and_install_with_sha256() {
    let archive = make_zip(&[
        ("cool-addon-main/README.md", b"ignore me", None),
        (
            "cool-addon-main/addons/cool_addon/plugin.cfg",
            b"[plugin]\nname=\"Cool Addon\"\nversion=\"1.2.0\"\nscript=\"plugin.gd\"\n",
            None,
        ),
        (
            "cool-addon-main/addons/cool_addon/plugin.gd",
            b"@tool\nextends EditorPlugin\n",
            None,
        ),
    ]);
    let digest: String = Sha256::digest(&archive)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let archive_for_server = archive.clone();
    let server_port = std::sync::Arc::new(std::sync::Mutex::new(0u16));
    let port_slot = server_port.clone();
    let server = mock::Server::start(move |call| {
        if call.path == "/asset" {
            return mock::Answer::json(json!({
                "result": [{
                    "asset_id": "1234",
                    "title": "Cool Addon",
                    "author": "Ada",
                    "category": "Tools",
                    "godot_version": "4.3",
                    "cost": "MIT",
                    "version_string": "1.2.0",
                    "modify_date": "2026-01-02 10:00:00",
                    "support_level": "community",
                    "icon_url": ""
                }],
                "page": 0,
                "pages": 1,
                "total_items": 1
            }));
        }
        if call.path == "/asset/1234" {
            let port = *port_slot.lock().unwrap();
            return mock::Answer::json(json!({
                "asset_id": "1234",
                "title": "Cool Addon",
                "author": "Ada",
                "category": "Tools",
                "godot_version": "4.3",
                "cost": "MIT",
                "version_string": "1.2.0",
                "description": "A helpful editor plugin.",
                "browse_url": "https://github.com/example/cool-addon",
                "download_url": format!("http://127.0.0.1:{port}/dl/cool.zip"),
                "download_hash": digest
            }));
        }
        if call.path == "/dl/cool.zip" {
            return mock::Answer(200, archive_for_server.clone(), Vec::new());
        }
        mock::Answer::status(404)
    });
    *server_port.lock().unwrap() = server.port;

    let temp = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::new(temp.path().join("data")));
    let project = make_godot_project(temp.path(), "MyGodot");
    let client = GodotLibrary::local(store, server.port);
    let control = Control::default();

    let found = client
        .search(
            &GodotQuery {
                filter: "Cool".into(),
                godot_version: Some("4.3".into()),
                sort: GodotSort::Name,
                ..GodotQuery::default()
            },
            &control,
        )
        .unwrap();
    assert_eq!(found.total, 1);
    assert_eq!(found.items[0].title, "Cool Addon");
    assert_eq!(found.items[0].license, "MIT");

    let calls = server.calls.lock().unwrap();
    let search_call = calls.iter().find(|c| c.path == "/asset").unwrap();
    assert!(search_call.query.contains("filter=Cool"));
    assert!(search_call.query.contains("godot_version=4.3"));
    assert!(search_call.query.contains("sort=name"));
    assert!(search_call.agent.starts_with("DevHub/"));
    drop(calls);

    let installed = client
        .install_addon(&found.items[0], &project, &control)
        .unwrap();
    assert_eq!(installed.addon_dirs, vec!["cool_addon"]);
    assert_eq!(installed.files, 2);
    let root = project.parent().unwrap();
    assert!(root.join("addons/cool_addon/plugin.cfg").is_file());
    assert!(root.join("addons/cool_addon/plugin.gd").is_file());
    assert!(!root.join("README.md").exists());
}

#[test]
fn godot_install_handles_root_plugin_cfg_and_blocks_attacks() {
    let temp = tempfile::tempdir().unwrap();
    let godot = make_godot_project(temp.path(), "SafeGame");
    let unity = make_unity_project(temp.path(), "NotGodot");
    let control = Control::default();

    // Archive with plugin.cfg directly inside a single repo root (no addons/ prefix).
    let root_cfg_zip = make_zip(&[
        (
            "my-plugin-v1/plugin.cfg",
            b"[plugin]\nname=\"Mini\"\n",
            None,
        ),
        ("my-plugin-v1/mini.gd", b"extends EditorPlugin\n", None),
    ]);
    let installed =
        install_addon_archive(&root_cfg_zip, "Mini Tool!", "77", &godot, &control).unwrap();
    assert_eq!(installed.addon_dirs, vec!["mini_tool"]);
    assert!(
        godot
            .parent()
            .unwrap()
            .join("addons/mini_tool/plugin.cfg")
            .is_file()
    );

    // Wrong engine family must be rejected.
    let err = install_addon_archive(&root_cfg_zip, "Mini", "77", &unity, &control).unwrap_err();
    assert_eq!(err.code, Code::NotProject);

    // Path traversal entries must be rejected without writing anything.
    for malicious_name in [
        "../escape.txt",
        "addons/../../escape.txt",
        "/etc/passwd",
        "C:/evil.txt",
    ] {
        let zip = make_zip(&[(malicious_name, b"bad", None)]);
        let err = install_addon_archive(&zip, "Evil", "1", &godot, &control).unwrap_err();
        assert_eq!(err.code, Code::UnsafePath, "{malicious_name}");
    }
    assert!(!temp.path().join("escape.txt").exists());

    // Symlink entries must be rejected.
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zip.add_symlink("addons/link/evil", "/etc/passwd", opts)
            .unwrap();
        zip.finish().unwrap();
    }
    let symlink_zip = cursor.into_inner();
    let err = install_addon_archive(&symlink_zip, "Sym", "2", &godot, &control).unwrap_err();
    assert_eq!(err.code, Code::UnsafePath);
}

#[test]
fn unity_vault_scans_inspects_and_blocks_unsafe_packages() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::new(temp.path().join("data"));
    let vault = temp.path().join("AssetStore");
    set_vault_dir(&store, &vault).unwrap();
    assert_eq!(vault_dir(&store).unwrap(), Some(vault.clone()));

    let good_pkg = vault.join("Harbor/StarterKit.unitypackage");
    make_unitypackage(
        &good_pkg,
        &[
            (
                "aaaa1111",
                "Assets/StarterKit/Scripts/Player.cs",
                b"class Player {}",
            ),
            ("bbbb2222", "Assets/StarterKit/Materials/Rock.mat", b"mat"),
            ("cccc3333", "Assets/StarterKit/Scenes/Demo.unity", b"scene"),
        ],
    );
    let bad_pkg = vault.join("Untrusted/BadPack.unitypackage");
    make_unitypackage(&bad_pkg, &[("dddd4444", "../../evil/Injected.cs", b"evil")]);
    let corrupt_pkg = vault.join("Broken.unitypackage");
    fs::write(&corrupt_pkg, b"not a gzip tar").unwrap();

    let control = Control::default();
    let found = scan_vault(&vault, &control).unwrap();
    assert_eq!(found.len(), 3);
    let starter = found.iter().find(|p| p.name == "StarterKit").unwrap();
    assert_eq!(starter.category, "Harbor");
    assert!(starter.size > 0);

    let meta = inspect_package(&good_pkg, &control).unwrap();
    assert_eq!(meta.asset_count, 3);
    assert_eq!(meta.root_folder.as_deref(), Some("StarterKit"));
    assert!(meta.unsafe_paths.is_empty());

    let bad_meta = inspect_package(&bad_pkg, &control).unwrap();
    assert_eq!(bad_meta.unsafe_paths, vec!["../../evil/Injected.cs"]);

    assert_eq!(
        inspect_package(&corrupt_pkg, &control).unwrap_err().code,
        Code::FileCorrupt
    );

    let unity_proj = make_unity_project(temp.path(), "MyUnity");
    let engines = vec![Engine {
        path: temp.path().join("Unity6"),
        version: Version::parse("6000.0.23f1").unwrap(),
        kind: EngineKind::Installed,
        editor: Some(temp.path().join("Unity6/Editor/Unity.exe")),
        sources: vec![Source::UnityHub],
        incomplete: false,
        needs_repair: false,
        family: EngineFamily::Unity,
    }];
    let err = import_into_project(
        &bad_pkg,
        &unity_proj,
        &Locations::default(),
        &engines,
        &control,
    )
    .unwrap_err();
    assert_eq!(err.code, Code::UnsafePath);

    let dir = ProjectDir::open(&unity_proj).unwrap();
    let cmd = import_command(
        &temp.path().join("Unity6/Editor/Unity.exe"),
        &dir,
        &good_pkg,
    );
    let args: Vec<_> = cmd
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(args[0], "-projectPath");
    assert_eq!(args[2], "-importPackage");
    assert_eq!(args[3], good_pkg.to_string_lossy());
}

#[test]
fn packaging_and_workflows_use_devhub_identity() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for rel in [
        "Cargo.toml",
        "packaging/build.ps1",
        "packaging/installer.nsi",
        "packaging/build-linux.sh",
        "packaging/build-macos.sh",
        ".github/workflows/check.yml",
        ".github/workflows/release.yml",
    ] {
        let content = fs::read_to_string(root.join(rel)).unwrap();
        let lower = content.to_lowercase();
        assert!(!lower.contains("unrealhub"), "legacy brand in {rel}");
        assert!(!lower.contains("unreal-hub"), "legacy id in {rel}");
    }
    let cargo = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    assert!(cargo.contains("Sami-Uysal/DevHub"));
    assert!(cargo.contains("name = \"dev-hub\""));
    for rel in [
        ".github/workflows/check.yml",
        ".github/workflows/release.yml",
    ] {
        let workflow = fs::read_to_string(root.join(rel)).unwrap();
        for os in ["windows-latest", "ubuntu-22.04", "macos-latest"] {
            assert!(workflow.contains(os), "missing {os} in {rel}");
        }
        assert!(
            workflow.contains("libxkbcommon-x11-dev"),
            "missing libxkbcommon-x11-dev in {rel}"
        );
        assert!(workflow.contains("--locked"), "missing --locked in {rel}");
    }
    let linux = fs::read_to_string(root.join("packaging/build-linux.sh")).unwrap();
    assert!(
        linux.contains("libxkbcommon-x11-0"),
        "missing libxkbcommon-x11-0 in packaging/build-linux.sh"
    );
}
