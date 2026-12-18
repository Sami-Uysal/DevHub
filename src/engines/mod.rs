pub mod godot;
pub mod unity;
pub mod unreal;

use crate::{Error, files::ProjectDir, jobs::Control, projects::Stats};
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
        EngineFamily::Unity => &unity::UNITY,
        EngineFamily::Godot => &godot::GODOT,
    }
}

pub(crate) fn folder_name(project: &ProjectDir) -> String {
    project
        .dir
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_baseline_versions() {
        let unity = "m_EditorVersion: 2022.3.10f1\nm_EditorVersionWithRevision: x\n";
        assert_eq!(unity::unity_version(unity).as_deref(), Some("2022.3.10f1"));
        assert_eq!(unity::unity_version("nothing"), None);
        let godot4 = "config_version=5\n[application]\nconfig/features=PackedStringArray(\"4.2\", \"Forward Plus\")\n";
        assert_eq!(godot::godot_version(godot4).as_deref(), Some("4.2"));
        assert_eq!(
            godot::godot_version("config_version=4\n").as_deref(),
            Some("3")
        );
        assert_eq!(godot::godot_version("").as_deref(), None);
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
