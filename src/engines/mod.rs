pub mod unreal;

use crate::{Error, files::ProjectDir, jobs::Control, projects::Stats, text};
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum EngineFamily {
    #[default]
    Unreal,
    Unity,
    Godot,
}

impl EngineFamily {
    pub const ALL: [Self; 3] = [Self::Unreal, Self::Unity, Self::Godot];

    pub const fn is_unreal(&self) -> bool {
        matches!(self, Self::Unreal)
    }

    pub const fn is_dir_project(self) -> bool {
        matches!(self, Self::Unity)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unreal => "unreal",
            Self::Unity => "unity",
            Self::Godot => "godot",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Unreal => "Unreal Engine",
            Self::Unity => "Unity",
            Self::Godot => "Godot",
        }
    }

    pub const fn badge(self) -> &'static str {
        match self {
            Self::Unreal => "UE",
            Self::Unity => "Unity",
            Self::Godot => "Godot",
        }
    }
}

impl fmt::Display for EngineFamily {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineCapabilities {
    pub plugins: bool,
    pub config_editor: bool,
    pub switch_engine: bool,
    pub launch_profiles: bool,
    pub logs_folder: bool,
    pub clean_cache: bool,
    pub stats: bool,
    pub git_lfs: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GitTemplate {
    pub gitignore: &'static str,
    pub gitattributes: &'static str,
}

pub trait EngineAdapter: Sync {
    fn family(&self) -> EngineFamily;
    fn capabilities(&self) -> EngineCapabilities;
    fn cache_folders(&self) -> &'static [&'static str];
    fn generated_folders(&self) -> &'static [&'static str];
    fn git_template(&self) -> GitTemplate;
    fn default_name(&self, project: &ProjectDir) -> String;
    fn read_version(&self, project: &ProjectDir) -> Option<String>;
    fn auto_thumbnail(&self, project: &ProjectDir) -> Option<PathBuf>;
    fn logs_folder(&self, project: &ProjectDir) -> PathBuf;
    fn project_stats(&self, project: &ProjectDir, control: &Control) -> Result<Stats, Error>;
    fn editor_command(
        &self,
        editor: &Path,
        project: Option<&ProjectDir>,
        arguments: &[String],
    ) -> Command;
}

pub fn adapter(family: EngineFamily) -> &'static dyn EngineAdapter {
    match family {
        EngineFamily::Unreal => &unreal::UNREAL,
        EngineFamily::Unity => &UNITY,
        EngineFamily::Godot => &GODOT,
    }
}

const BASIC_CAPABILITIES: EngineCapabilities = EngineCapabilities {
    plugins: false,
    config_editor: false,
    switch_engine: false,
    launch_profiles: false,
    logs_folder: false,
    clean_cache: true,
    stats: false,
    git_lfs: true,
};

const UNITY_IGNORE: &str = "\
/[Ll]ibrary/
/[Tt]emp/
/[Oo]bj/
/[Bb]uild/
/[Bb]uilds/
/[Ll]ogs/
/[Uu]ser[Ss]ettings/
.vs/
*.csproj
*.sln
*.suo
*.user
*.pidb
*.booproj
";
const GODOT_IGNORE: &str = "\
.godot/
.import/
export.cfg
export_presets.cfg
*.translation
.mono/
data_*/
mono_crash.*.json
";
const LARGE_ASSETS: &str = "\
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

fn folder_name(project: &ProjectDir) -> String {
    project
        .dir
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn plain_command(editor: &Path, arguments: &[String]) -> Command {
    let mut command = Command::new(editor);
    command.args(arguments);
    if let Some(folder) = editor.parent() {
        command.current_dir(folder);
    }
    command
}

pub struct UnityAdapter;
pub static UNITY: UnityAdapter = UnityAdapter;

impl EngineAdapter for UnityAdapter {
    fn family(&self) -> EngineFamily {
        EngineFamily::Unity
    }

    fn capabilities(&self) -> EngineCapabilities {
        BASIC_CAPABILITIES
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
            ".git",
            ".vs",
        ]
    }

    fn git_template(&self) -> GitTemplate {
        GitTemplate {
            gitignore: UNITY_IGNORE,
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
        project.dir.clone()
    }

    fn project_stats(&self, _: &ProjectDir, control: &Control) -> Result<Stats, Error> {
        control.check()?;
        Ok(Stats::default())
    }

    fn editor_command(&self, editor: &Path, _: Option<&ProjectDir>, args: &[String]) -> Command {
        plain_command(editor, args)
    }
}

pub struct GodotAdapter;
pub static GODOT: GodotAdapter = GodotAdapter;

impl EngineAdapter for GodotAdapter {
    fn family(&self) -> EngineFamily {
        EngineFamily::Godot
    }

    fn capabilities(&self) -> EngineCapabilities {
        BASIC_CAPABILITIES
    }

    fn cache_folders(&self) -> &'static [&'static str] {
        &[".godot", ".import"]
    }

    fn generated_folders(&self) -> &'static [&'static str] {
        &[".godot", ".import", ".git", ".vs"]
    }

    fn git_template(&self) -> GitTemplate {
        GitTemplate {
            gitignore: GODOT_IGNORE,
            gitattributes: LARGE_ASSETS,
        }
    }

    fn default_name(&self, project: &ProjectDir) -> String {
        folder_name(project)
    }

    fn read_version(&self, project: &ProjectDir) -> Option<String> {
        godot_version(&text::read(&project.file).ok()?)
    }

    fn auto_thumbnail(&self, _: &ProjectDir) -> Option<PathBuf> {
        None
    }

    fn logs_folder(&self, project: &ProjectDir) -> PathBuf {
        project.dir.clone()
    }

    fn project_stats(&self, _: &ProjectDir, control: &Control) -> Result<Stats, Error> {
        control.check()?;
        Ok(Stats::default())
    }

    fn editor_command(&self, editor: &Path, _: Option<&ProjectDir>, args: &[String]) -> Command {
        plain_command(editor, args)
    }
}

pub(crate) fn unity_version(text: &str) -> Option<String> {
    text.lines()
        .find_map(|line| line.trim().strip_prefix("m_EditorVersion:"))
        .map(str::trim)
        .filter(|version| !version.is_empty())
        .map(str::to_string)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_baseline_versions() {
        let unity = "m_EditorVersion: 2022.3.10f1\nm_EditorVersionWithRevision: x\n";
        assert_eq!(unity_version(unity).as_deref(), Some("2022.3.10f1"));
        assert_eq!(unity_version("nothing"), None);
        let godot4 = "config_version=5\n[application]\nconfig/features=PackedStringArray(\"4.2\", \"Forward Plus\")\n";
        assert_eq!(godot_version(godot4).as_deref(), Some("4.2"));
        assert_eq!(godot_version("config_version=4\n").as_deref(), Some("3"));
        assert_eq!(godot_version("").as_deref(), None);
    }

    #[test]
    fn families_round_trip_as_lowercase() {
        for family in EngineFamily::ALL {
            let text = serde_json::to_string(&family).unwrap();
            assert_eq!(text, format!("\"{}\"", family.as_str()));
            assert_eq!(adapter(family).family(), family);
        }
        assert_eq!(EngineFamily::default(), EngineFamily::Unreal);
    }
}
