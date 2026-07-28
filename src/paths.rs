use std::path::PathBuf;

pub fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

pub fn expand(path: &str) -> PathBuf {
    let trimmed = path.trim();
    if trimmed == "~" {
        return home();
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        return home().join(rest);
    }
    #[cfg(windows)]
    if let Some(rest) = trimmed.strip_prefix("~\\") {
        return home().join(rest);
    }
    PathBuf::from(trimmed)
}

pub fn display(path: &std::path::Path) -> String {
    path.to_string_lossy().into_owned()
}
