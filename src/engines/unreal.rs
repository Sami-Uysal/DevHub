use super::{EngineAdapter, EngineCapabilities, EngineFamily, GitTemplate};
use crate::{
    Error, detect,
    files::{ProjectDir, Tree},
    jobs::Control,
    launch,
    projects::Stats,
};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

const IGNORE: &str = "\
/Binaries/
/DerivedDataCache/
/Intermediate/
/Saved/
/Plugins/**/Intermediate/
.vs/
*.sln
*.slnx
*.VC.db
*.opensdf
*.sdf
*.suo
";
const LARGE_FILES: &str = "\
*.uasset filter=lfs diff=lfs merge=lfs -text
*.umap filter=lfs diff=lfs merge=lfs -text
*.fbx filter=lfs diff=lfs merge=lfs -text
*.png filter=lfs diff=lfs merge=lfs -text
*.jpg filter=lfs diff=lfs merge=lfs -text
*.tga filter=lfs diff=lfs merge=lfs -text
*.psd filter=lfs diff=lfs merge=lfs -text
*.exr filter=lfs diff=lfs merge=lfs -text
*.hdr filter=lfs diff=lfs merge=lfs -text
*.wav filter=lfs diff=lfs merge=lfs -text
*.mp4 filter=lfs diff=lfs merge=lfs -text
";

pub struct UnrealAdapter;
pub static UNREAL: UnrealAdapter = UnrealAdapter;

impl EngineAdapter for UnrealAdapter {
    fn family(&self) -> EngineFamily {
        EngineFamily::Unreal
    }

    fn capabilities(&self) -> EngineCapabilities {
        EngineCapabilities {
            plugins: true,
            config_editor: true,
            switch_engine: true,
            launch_profiles: true,
            logs_folder: true,
            clean_cache: true,
            stats: true,
            git_lfs: true,
        }
    }

    fn cache_folders(&self) -> &'static [&'static str] {
        &["Intermediate", "DerivedDataCache"]
    }

    fn generated_folders(&self) -> &'static [&'static str] {
        &[
            "intermediate",
            "saved",
            "deriveddatacache",
            "binaries",
            ".git",
            ".vs",
        ]
    }

    fn git_template(&self) -> GitTemplate {
        GitTemplate {
            gitignore: IGNORE,
            gitattributes: LARGE_FILES,
        }
    }

    fn default_name(&self, project: &ProjectDir) -> String {
        project
            .file
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    fn read_version(&self, project: &ProjectDir) -> Option<String> {
        detect::association(&project.file)
    }

    fn auto_thumbnail(&self, project: &ProjectDir) -> Option<PathBuf> {
        let file = project.dir.join("Saved").join("AutoScreenshot.png");
        file.is_file().then_some(file)
    }

    fn logs_folder(&self, project: &ProjectDir) -> PathBuf {
        let logs = project.dir.join("Saved").join("Logs");
        if logs.is_dir() {
            logs
        } else {
            project.dir.clone()
        }
    }

    fn project_stats(&self, project: &ProjectDir, control: &Control) -> Result<Stats, Error> {
        let mut stats = Stats::default();
        for folder in ["Content", "Source"] {
            let folder = project.inside(folder)?;
            if !folder.is_dir() {
                continue;
            }
            for file in Tree::read(&folder, &[], control)?.files {
                let name = file.path.file_name().unwrap_or_default().to_string_lossy();
                let extension = file.path.extension().unwrap_or_default().to_string_lossy();
                match &*extension.to_lowercase() {
                    "uasset" => {
                        stats.assets += 1;
                        if name.starts_with("BP_") || name.contains("Blueprint") {
                            stats.blueprints += 1;
                        }
                    }
                    "umap" => stats.maps += 1,
                    "cpp" => stats.cpp += 1,
                    "h" => stats.headers += 1,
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
        launch::editor_command(editor, project.map(|item| item.file.as_path()), arguments)
    }
}

pub fn find_editor(engine: &Path) -> Option<PathBuf> {
    let binaries = engine.join("Engine").join("Binaries");
    ["UnrealEditor", "UE4Editor"]
        .into_iter()
        .flat_map(|name| {
            [
                binaries.join("Win64").join(format!("{name}.exe")),
                binaries
                    .join("Mac")
                    .join(format!("{name}.app/Contents/MacOS/{name}")),
                binaries.join("Linux").join(name),
            ]
        })
        .find(|file| file.is_file())
}
