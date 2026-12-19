//! Isolated test profiles: `FINANCE_PROFILE=standA` moves the data dir and
//! the keyring service into a parallel namespace and drops the
//! single-instance guard, so several copies of the app can run side by side
//! on one machine (a sync stand, manual testing of multi-device flows).
//! Production runs never set the variable and keep the default namespaces.

use std::path::Path;
use std::sync::OnceLock;

static PROFILE: OnceLock<Option<String>> = OnceLock::new();

/// Active profile name, validated once per process. Invalid values are
/// treated as absent: a malformed name must not redirect user data anywhere.
pub fn profile() -> Option<&'static str> {
    PROFILE
        .get_or_init(|| {
            std::env::var("FINANCE_PROFILE")
                .ok()
                .and_then(|v| parse(&v))
        })
        .as_deref()
}

/// Alphanumeric plus `-`/`_`, 1–32 chars: the name becomes part of
/// file-system paths and keyring service names, so nothing else is allowed.
fn parse(raw: &str) -> Option<String> {
    let p = raw.trim();
    if p.is_empty()
        || p.len() > 32
        || !p
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    Some(p.to_string())
}

/// `…/by.kostyan.finance` → `…/by.kostyan.finance-standA` — the suffix goes
/// on the last component, so the profile dir sits next to the default one.
fn suffixed(dir: &Path, profile: &str) -> std::path::PathBuf {
    let Some(name) = dir.file_name() else {
        return dir.to_path_buf();
    };
    dir.with_file_name(format!("{}-{profile}", name.to_string_lossy()))
}

/// Data dir of the current profile — the single funnel every consumer uses
/// instead of `app.path().app_data_dir()`.
pub fn data_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    use tauri::Manager;
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(match profile() {
        None => dir,
        Some(p) => suffixed(&dir, p),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_accepts_simple_names() {
        assert_eq!(parse("standA").as_deref(), Some("standA"));
        assert_eq!(parse("test-2_b").as_deref(), Some("test-2_b"));
    }

    #[test]
    fn parse_rejects_unsafe_names() {
        for bad in ["", "  ", "a/b", "..\\x", "имя", "a b", &"x".repeat(33)] {
            assert_eq!(parse(bad), None, "must reject {bad:?}");
        }
    }

    #[test]
    fn suffix_goes_on_last_component() {
        let dir = Path::new("C:/data/by.kostyan.finance");
        assert_eq!(
            suffixed(dir, "standA"),
            Path::new("C:/data/by.kostyan.finance-standA")
        );
    }
}
