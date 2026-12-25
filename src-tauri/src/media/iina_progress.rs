use crate::crossover::locator::{expand, home};
use std::{
    fs,
    path::{Path, PathBuf},
};
pub fn folder(custom: &str) -> PathBuf {
    let base = if custom.trim().is_empty() {
        home().join("Library/Application Support/com.colliderli.iina")
    } else {
        expand(custom.trim())
    };
    base.join("watch_later")
}
fn filename(path: &Path) -> String {
    let path = path.canonicalize().unwrap_or_else(|_| path.into());
    format!("{:X}", md5::compute(path.as_os_str().as_encoded_bytes()))
}
fn start(text: &str) -> Option<f64> {
    text.lines().find_map(|line| {
        line.trim()
            .strip_prefix("start=")?
            .trim()
            .trim_matches('"')
            .parse::<f64>()
            .ok()
            .filter(|s| s.is_finite() && *s > 0.)
    })
}
pub fn position(path: &Path, config: &str) -> Option<f64> {
    let file = folder(config).join(filename(path));
    if file.is_symlink() || file.metadata().ok()?.len() > 1024 * 1024 {
        return None;
    }
    start(&fs::read_to_string(file).ok()?)
}
pub fn duration(path: &Path) -> Option<u64> {
    use std::process::Command;
    let read = |cmd: &mut Command| {
        let out = cmd.arg(path).output().ok()?;
        let secs = std::str::from_utf8(&out.stdout)
            .ok()?
            .trim()
            .parse::<f64>()
            .ok()?;
        (secs.is_finite() && secs > 0.).then(|| (secs / 60.).ceil() as u64)
    };
    if let Some(n) =
        read(Command::new("/usr/bin/mdls").args(["-raw", "-name", "kMDItemDurationSeconds"]))
    {
        return Some(n);
    }
    let probe = ["/opt/homebrew/bin/ffprobe", "/usr/local/bin/ffprobe"]
        .into_iter()
        .find(|p| Path::new(p).is_file())?;
    read(Command::new(probe).args([
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-show_entries",
        "format=duration",
        "-of",
        "default=nw=1:nk=1",
    ]))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_folder_and_canonical_path() {
        let t = tempfile::tempdir().unwrap();
        let config = t.path().to_str().unwrap();
        let film = t.path().join("Film.mkv");
        fs::write(&film, []).unwrap();
        let alias = t.path().join("Alias.mkv");
        std::os::unix::fs::symlink(&film, &alias).unwrap();
        fs::create_dir(folder(config)).unwrap();
        fs::write(folder(config).join(filename(&film)), "start=2520.000").unwrap();
        assert_eq!(position(&alias, config), Some(2520.));
    }
    #[test]
    fn watch_later() {
        assert_eq!(
            filename(Path::new("/Volumes/Films/Arrival.mkv")),
            "0B5FF5965C83D83DFAD52C454E3C95F2"
        );
        assert_eq!(start("pause=yes\nstart=42.125\n"), Some(42.125));
        for s in ["start=-5", "start=NaN", "restart=24"] {
            assert_eq!(start(s), None)
        }
    }
}
