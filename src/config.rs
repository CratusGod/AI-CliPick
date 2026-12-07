use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const CURRENT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ExitBehavior {
    #[default]
    InteractiveZsh,
    CloseTerminal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TerminalMode {
    #[default]
    #[serde(alias = "ryoku_app")]
    AutoSystem,
    KittyWindow,
    KittyTab,
    CustomTemplate,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub default_dir: String,
    pub always_use_cwd: bool,
    pub close_on_launch: bool,
    pub exit_behavior: ExitBehavior,
    pub check_updates_on_startup: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            default_dir: default_starting_dir(),
            always_use_cwd: false,
            close_on_launch: true,
            exit_behavior: ExitBehavior::InteractiveZsh,
            check_updates_on_startup: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalConfig {
    pub mode: TerminalMode,
    pub custom_command: String,
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            mode: TerminalMode::AutoSystem,
            custom_command: "kitty --directory {dir} --title {title} -- zsh -ic {shell_cmd}"
                .to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    #[serde(alias = "follow_ryoku_colors")]
    pub follow_wallpaper_colors: bool,
    pub compact_mode: bool,
    pub show_uninstalled_and_hidden: bool,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            follow_wallpaper_colors: true,
            compact_mode: false,
            show_uninstalled_and_hidden: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EnvironmentConfig {
    pub extra_paths: Vec<String>,
    pub global_env: BTreeMap<String, String>,
}

impl Default for EnvironmentConfig {
    fn default() -> Self {
        Self {
            extra_paths: vec!["~/.local/bin".to_string()],
            global_env: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ToolConfig {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub command: String,
    /// Steam-style launch options: trailing flags or wrapper with `%command%`.
    pub launch_options: String,
    pub working_dir_override: Option<String>,
    pub builtin: bool,
    pub hidden: bool,
}

impl Default for ToolConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            subtitle: String::new(),
            command: String::new(),
            launch_options: String::new(),
            working_dir_override: None,
            builtin: false,
            hidden: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub schema_version: u32,
    pub general: GeneralConfig,
    pub terminal: TerminalConfig,
    pub appearance: AppearanceConfig,
    pub environment: EnvironmentConfig,
    pub tools: Vec<ToolConfig>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            general: GeneralConfig::default(),
            terminal: TerminalConfig::default(),
            appearance: AppearanceConfig::default(),
            environment: EnvironmentConfig::default(),
            tools: crate::registry::builtin_tools(),
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        let base = dirs::config_dir().unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".config")
        });
        base.join("ai-clipick").join("config.json")
    }

    pub fn load_or_init() -> Result<Self, String> {
        let path = Self::config_path();
        if !path.exists() {
            let cfg = Self::default();
            cfg.save()?;
            return Ok(cfg);
        }
        Self::load_from_path(&path)
    }

    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("Failed to read config {}: {e}", path.display()))?;
        let mut cfg: Self = serde_json::from_str(&raw)
            .map_err(|e| format!("Failed to parse config {}: {e}", path.display()))?;
        if crate::registry::merge_missing_builtins(&mut cfg.tools) {
            let _ = cfg.save_to_path(path);
        }
        Ok(cfg)
    }

    pub fn save(&self) -> Result<(), String> {
        Self::save_to_path(self, &Self::config_path())
    }

    /// Writes atomically using a temporary file + rolling `.bak` backup.
    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                format!("Failed to create config directory {}: {e}", parent.display())
            })?;
        }

        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize config: {e}"))?;

        let tmp_path = path.with_extension("json.tmp");
        let bak_path = path.with_extension("json.bak");

        {
            let mut file = fs::File::create(&tmp_path).map_err(|e| {
                format!("Failed to create temp config {}: {e}", tmp_path.display())
            })?;
            file.write_all(json.as_bytes()).map_err(|e| {
                format!("Failed to write temp config {}: {e}", tmp_path.display())
            })?;
            file.write_all(b"\n").map_err(|e| {
                format!("Failed to write newline to {}: {e}", tmp_path.display())
            })?;
            file.sync_all().map_err(|e| {
                format!("Failed to sync temp config {}: {e}", tmp_path.display())
            })?;
        }

        if path.exists() {
            let _ = fs::copy(path, &bak_path);
        }

        fs::rename(&tmp_path, path)
            .map_err(|e| format!("Failed to replace config {}: {e}", path.display()))?;

        Ok(())
    }
}

pub fn default_starting_dir() -> String {
    if let Some(home) = dirs::home_dir() {
        let ai = home.join("AI");
        if ai.is_dir() {
            return ai.to_string_lossy().into_owned();
        }
        return home.to_string_lossy().into_owned();
    }
    "/".to_string()
}

pub fn expand_tilde(input: &str) -> PathBuf {
    let trimmed = input.trim();
    if trimmed == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from("~"));
    }
    if let Some(rest) = trimmed.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(trimmed)
}

pub fn collapse_tilde(path: &Path) -> String {
    if let Some(home) = dirs::home_dir()
        && let Ok(rel) = path.strip_prefix(&home)
    {
        if rel.as_os_str().is_empty() {
            return "~".to_string();
        }
        return format!("~/{}", rel.to_string_lossy());
    }
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("ai-clipick-test-{name}-{nanos}"))
    }

    #[test]
    fn atomic_save_creates_backup_and_roundtrips() {
        let dir = unique_temp_dir("config");
        let path = dir.join("config.json");

        let mut cfg = AppConfig::default();
        cfg.general.default_dir = "/tmp".to_string();
        cfg.tools[0].launch_options = "--continue".to_string();
        cfg.save_to_path(&path).unwrap();

        assert!(path.exists());
        cfg.general.compact_mode_unused_check();
        cfg.appearance.compact_mode = true;
        cfg.save_to_path(&path).unwrap();
        assert!(path.with_extension("json.bak").exists());

        let loaded = AppConfig::load_from_path(&path).unwrap();
        assert_eq!(loaded.general.default_dir, "/tmp");
        assert!(loaded.appearance.compact_mode);
        assert_eq!(loaded.tools[0].launch_options, "--continue");

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn parses_legacy_ryoku_aliases() {
        let json = r#"{
            "terminal": { "mode": "ryoku_app" },
            "appearance": { "follow_ryoku_colors": false }
        }"#;
        let cfg: AppConfig = serde_json::from_str(json).unwrap();
        assert_eq!(cfg.terminal.mode, TerminalMode::AutoSystem);
        assert!(!cfg.appearance.follow_wallpaper_colors);
    }

    trait UnusedCheck {
        fn compact_mode_unused_check(&self) {}
    }
    impl UnusedCheck for GeneralConfig {}
}
