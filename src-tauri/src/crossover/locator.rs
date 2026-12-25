use std::path::{Path, PathBuf};
pub fn home() -> PathBuf {
    std::env::home_dir().expect("macOS home directory")
}
pub fn expand(path: &str) -> PathBuf {
    if let Some(p) = path.strip_prefix("~/") {
        home().join(p)
    } else {
        path.into()
    }
}
pub fn root() -> PathBuf {
    home().join("Library/Application Support/CrossOver/Bottles")
}
pub fn bottle(name: &str) -> Result<PathBuf, String> {
    let b = root().join(name);
    if name.is_empty()
        || name.starts_with('-')
        || name.contains('/')
        || matches!(name, "." | "..")
        || !b.join("cxbottle.conf").is_file()
    {
        return Err("Bottle unavailable".into());
    }
    Ok(b)
}
pub fn bin(app: &Path) -> PathBuf {
    app.join("Contents/SharedSupport/CrossOver/bin")
}
pub fn locate(custom: &str) -> Result<PathBuf, String> {
    let paths = if custom.is_empty() {
        vec![
            PathBuf::from("/Applications/CrossOver.app"),
            home().join("Applications/CrossOver.app"),
        ]
    } else {
        vec![expand(custom)]
    };
    paths
        .into_iter()
        .find(|p| {
            p.is_absolute()
                && p.extension().is_some_and(|e| e == "app")
                && bin(p).join("wine").is_file()
        })
        .ok_or("Check the CrossOver app path in Settings.".into())
}
