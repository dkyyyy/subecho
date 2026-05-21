use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub const DEFAULT_SUBTITLE_FONT_SIZE: u8 = 24;
pub const DEFAULT_OVERLAY_OPACITY: u8 = 90;

const ALLOWED_SUBTITLE_FONT_SIZES: [u8; 4] = [20, 24, 28, 32];
const ALLOWED_OVERLAY_OPACITIES: [u8; 3] = [50, 75, 90];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AppSettings {
    pub deepl_api_key: Option<String>,
    #[serde(default = "default_subtitle_font_size")]
    pub subtitle_font_size: Option<u8>,
    #[serde(default = "default_overlay_opacity")]
    pub overlay_opacity: Option<u8>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            deepl_api_key: None,
            subtitle_font_size: default_subtitle_font_size(),
            overlay_opacity: default_overlay_opacity(),
        }
    }
}

fn default_subtitle_font_size() -> Option<u8> {
    Some(DEFAULT_SUBTITLE_FONT_SIZE)
}

fn default_overlay_opacity() -> Option<u8> {
    Some(DEFAULT_OVERLAY_OPACITY)
}

pub fn normalize_deepl_key(input: &str) -> Option<String> {
    let trimmed = input.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

pub fn normalize_subtitle_font_size(size: u8) -> Option<u8> {
    ALLOWED_SUBTITLE_FONT_SIZES.contains(&size).then_some(size)
}

pub fn normalize_overlay_opacity(opacity: u8) -> Option<u8> {
    ALLOWED_OVERLAY_OPACITIES.contains(&opacity).then_some(opacity)
}

pub fn load() -> Result<AppSettings> {
    let path = settings_path()?;
    if !path.exists() {
        return Ok(AppSettings::default());
    }

    let raw = fs::read_to_string(&path)
        .with_context(|| format!("failed to read settings file at {}", path.display()))?;
    let settings = serde_json::from_str::<AppSettings>(&raw)
        .with_context(|| format!("failed to parse settings file at {}", path.display()))?;
    Ok(settings)
}

pub fn save(settings: &AppSettings) -> Result<()> {
    let path = settings_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| {
            format!(
                "failed to create settings directory at {}",
                parent.display()
            )
        })?;
    }

    let raw = serde_json::to_string_pretty(settings)?;
    fs::write(&path, raw)
        .with_context(|| format!("failed to write settings file at {}", path.display()))?;
    Ok(())
}

fn settings_path() -> Result<PathBuf> {
    let base = settings_base_dir().context("unable to resolve settings base directory")?;
    Ok(settings_path_from_base(base))
}

fn settings_base_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA").map(PathBuf::from)
    }

    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
    }
}

pub fn settings_path_from_base(base: PathBuf) -> PathBuf {
    base.join("SubEcho").join("settings.json")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::Value;
    use uuid::Uuid;

    use super::{
        normalize_deepl_key, normalize_overlay_opacity, normalize_subtitle_font_size,
        settings_path_from_base, AppSettings,
    };

    fn temp_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("subecho-{name}-{}", Uuid::new_v4()))
    }

    fn load_from_path(path: &std::path::Path) -> anyhow::Result<AppSettings> {
        if !path.exists() {
            return Ok(AppSettings::default());
        }

        let raw = fs::read_to_string(path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    fn save_to_path(path: &std::path::Path, settings: &AppSettings) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, serde_json::to_string_pretty(settings)?)?;
        Ok(())
    }

    #[test]
    fn windows_settings_path_uses_appdata_subecho_settings_json() {
        let base = std::path::PathBuf::from(r"C:\Users\alice\AppData\Roaming");
        assert_eq!(
            settings_path_from_base(base.clone()),
            base.join("SubEcho").join("settings.json")
        );
    }

    #[test]
    fn normalize_key_turns_blank_input_into_none() {
        assert_eq!(normalize_deepl_key("   "), None);
        assert_eq!(normalize_deepl_key(" key "), Some("key".to_string()));
    }

    #[test]
    fn load_missing_settings_returns_default() {
        let path = temp_path("settings").join("settings.json");
        let loaded = load_from_path(&path).unwrap();
        assert_eq!(loaded, AppSettings::default());
    }

    #[test]
    fn save_and_load_round_trip_settings() {
        let root = temp_path("settings-roundtrip");
        let path = root.join("SubEcho").join("settings.json");
        let settings = AppSettings {
            deepl_api_key: Some("secret".into()),
            subtitle_font_size: Some(28),
            overlay_opacity: Some(75),
        };

        save_to_path(&path, &settings).unwrap();
        let loaded = load_from_path(&path).unwrap();

        assert_eq!(loaded, settings);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn default_settings_include_overlay_preferences() {
        let value = serde_json::to_value(AppSettings::default()).unwrap();

        assert_eq!(value.get("subtitle_font_size"), Some(&Value::from(24)));
        assert_eq!(value.get("overlay_opacity"), Some(&Value::from(90)));
    }

    #[test]
    fn normalize_subtitle_font_size_rejects_unknown_values() {
        assert_eq!(normalize_subtitle_font_size(24), Some(24));
        assert_eq!(normalize_subtitle_font_size(21), None);
    }

    #[test]
    fn normalize_overlay_opacity_rejects_unknown_values() {
        assert_eq!(normalize_overlay_opacity(75), Some(75));
        assert_eq!(normalize_overlay_opacity(60), None);
    }
}
