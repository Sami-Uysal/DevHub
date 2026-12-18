pub const NAME: &str = "DevHub";
pub const APP_ID: &str = "dev-hub";
pub const MARK: &str = "D";
pub const DATA_DIR: &str = "dev-hub";
pub const LEGACY_DATA_DIR: &str = "unreal-hub";
pub const REPOSITORY: &str = "Sami-Uysal/DevHub";
pub const USER_AGENT: &str = concat!("DevHub/", env!("CARGO_PKG_VERSION"));
pub const VERSION_LABEL: &str = concat!("DevHub ", env!("CARGO_PKG_VERSION"));
pub const SETUP_PREFIX: &str = "DevHub-Setup-";
pub const UNINSTALLER: &str = "Uninstall DevHub.exe";
pub const WORK_DIR: &str = "Saved/DevHub";
pub const SIGN_IN_TITLE: &str = "DevHub - Epic Games";
pub const SIGN_IN_DIR: &str = "DevHub-sign-in";
pub const TIMING_ENV: &str = "DEV_HUB_TIMING";
pub const SCREENS_ENV: &str = "DEV_HUB_SCREENS";

pub fn setup_file(version: &str) -> String {
    format!("{SETUP_PREFIX}{version}.exe")
}
