//! Locate the Whisper model on disk.
//!
//! Search order:
//!   1. `SUBECHO_MODEL_PATH` env var (explicit override)
//!   2. `%APPDATA%/SubEcho/models/<default-name>.bin` on Windows
//!      (`$XDG_CONFIG_HOME/SubEcho/models` or `~/.config/SubEcho/models`
//!      elsewhere)
//!   3. `<exe-dir>/models/<default-name>.bin`
//!   4. `<cwd>/models/<default-name>.bin`
//!
//! Phase 1 default name is `ggml-tiny.en.bin` for fast first-run; later we'll
//! pick the model size dynamically based on hardware.

use std::path::PathBuf;

const DEFAULT_MODEL_NAMES: &[&str] = &[
    "ggml-base.en.bin",
    "ggml-tiny.en.bin",
    "ggml-small.en.bin",
    "ggml-base.bin",
    "ggml-tiny.bin",
    "ggml-small.bin",
];

pub enum ModelResolution {
    Found { path: PathBuf, label: String },
    NotFound { searched: Vec<PathBuf> },
}

pub fn resolve_model_path() -> ModelResolution {
    resolve_model_path_with(
        std::env::var_os("SUBECHO_MODEL_PATH").map(PathBuf::from),
        candidate_dirs(),
    )
}

fn resolve_model_path_with(
    env_override: Option<PathBuf>,
    candidates: Vec<PathBuf>,
) -> ModelResolution {
    let mut searched = Vec::new();

    if let Some(path) = env_override {
        if path.exists() {
            return ModelResolution::Found {
                label: "env".into(),
                path,
            };
        }
        searched.push(path);
    }

    for dir in &candidates {
        for name in DEFAULT_MODEL_NAMES {
            let path = dir.join(name);
            if path.exists() {
                return ModelResolution::Found {
                    label: name
                        .trim_start_matches("ggml-")
                        .trim_end_matches(".bin")
                        .into(),
                    path,
                };
            }
            searched.push(path);
        }
    }

    ModelResolution::NotFound { searched }
}

fn candidate_dirs() -> Vec<PathBuf> {
    candidate_dirs_for(
        dirs_user_config(),
        current_exe_dir(),
        std::env::current_dir().ok(),
    )
}

fn candidate_dirs_for(
    user_config: Option<PathBuf>,
    exe_dir: Option<PathBuf>,
    cwd: Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();

    if let Some(base) = user_config {
        dirs.push(base.join("SubEcho").join("models"));
    }
    if let Some(exe_dir) = exe_dir {
        dirs.push(exe_dir.join("models"));
    }
    if let Some(cwd) = cwd {
        dirs.push(cwd.join("models"));
    }
    dirs
}

fn current_exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|parent| parent.to_path_buf()))
}

#[cfg(target_os = "windows")]
fn dirs_user_config() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}

#[cfg(not(target_os = "windows"))]
fn dirs_user_config() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use uuid::Uuid;

    use super::{candidate_dirs_for, resolve_model_path_with, ModelResolution};

    fn temp_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("subecho-{name}-{}", Uuid::new_v4()))
    }

    #[test]
    fn searches_appdata_models_before_exe_and_cwd() {
        let root = temp_path("model-search");
        let appdata = root.join("AppData").join("Roaming");
        let exe_dir = root.join("bin");
        let cwd = root.join("workspace");
        let appdata_models = appdata.join("SubEcho").join("models");
        let exe_models = exe_dir.join("models");
        let cwd_models = cwd.join("models");
        let expected = appdata_models.join("ggml-base.en.bin");

        fs::create_dir_all(&appdata_models).unwrap();
        fs::create_dir_all(&exe_models).unwrap();
        fs::create_dir_all(&cwd_models).unwrap();
        fs::write(&expected, b"appdata-model").unwrap();
        fs::write(exe_models.join("ggml-tiny.en.bin"), b"exe-model").unwrap();
        fs::write(cwd_models.join("ggml-small.en.bin"), b"cwd-model").unwrap();

        let resolution = resolve_model_path_with(
            None,
            candidate_dirs_for(Some(appdata), Some(exe_dir), Some(cwd)),
        );

        match resolution {
            ModelResolution::Found { path, label } => {
                assert_eq!(path, expected);
                assert_eq!(label, "base.en");
            }
            ModelResolution::NotFound { searched } => {
                panic!("expected a model, searched: {searched:?}");
            }
        }

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn prefers_env_override_when_file_exists() {
        let root = temp_path("model-env");
        let env_model = root.join("ggml-base.en.bin");
        fs::create_dir_all(&root).unwrap();
        fs::write(&env_model, b"env-model").unwrap();

        let resolution = resolve_model_path_with(
            Some(env_model.clone()),
            candidate_dirs_for(None, None, None),
        );

        match resolution {
            ModelResolution::Found { path, label } => {
                assert_eq!(path, env_model);
                assert_eq!(label, "env");
            }
            ModelResolution::NotFound { searched } => {
                panic!("expected env override to win, searched: {searched:?}");
            }
        }

        let _ = fs::remove_dir_all(root);
    }
}
