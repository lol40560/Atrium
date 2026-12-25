use super::{bottle_conf::Settings, locator::*};
use std::{
    io,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};
fn server(app: &Path, b: &Path) -> Command {
    let mut cmd = Command::new(bin(app).join("wineserver"));
    cmd.env("WINEPREFIX", b)
        .env("CX_BOTTLE", b.file_name().unwrap());
    cmd
}
// Wait only on the probe. A timeout means this prefix may still be active.
pub fn running(app: &Path, b: &Path) -> io::Result<bool> {
    let mut probe = server(app, b).arg("-w").spawn()?;
    for _ in 0..20 {
        if let Some(status) = probe.try_wait()? {
            return if status.success() {
                Ok(false)
            } else {
                Err(io::Error::other("Cannot verify bottle status"))
            };
        }
        std::thread::sleep(Duration::from_millis(15))
    }
    let _ = probe.kill();
    probe.wait()?;
    Ok(true)
}
pub fn stop(app: &Path, b: &Path) -> Result<(), String> {
    if server(app, b)
        .arg("-k")
        .status()
        .map_err(|e| e.to_string())?
        .success()
    {
        Ok(())
    } else {
        Err("Could not stop bottle".into())
    }
}
/// Prevent Wine's `winemenubuilder.exe` from writing `.app` launcher stubs into
/// `~/Applications/CrossOver/`, which triggers macOS App Management popups
/// attributed to `Atrium.app`.
pub fn merge_winemenubuilder_disable(existing: Option<&str>) -> String {
    match existing.map(str::trim).filter(|s| !s.is_empty()) {
        None => "winemenubuilder.exe=d".into(),
        Some(s) if s.to_ascii_lowercase().contains("winemenubuilder") => s.to_owned(),
        Some(s) => format!("{s};winemenubuilder.exe=d"),
    }
}

fn command(
    app: &Path,
    name: &str,
    id: &str,
    env: Settings,
    extra_args: &[String],
) -> Result<Command, String> {
    if id.parse::<u32>().is_err() {
        return Err("Invalid Steam ID".into());
    }
    for (key, value) in &env {
        if key.is_empty()
            || !key
                .bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
            || value.contains('\0')
            || key.starts_with("DYLD_")
            || key.starts_with("LD_")
            || key.starts_with("CX_") && key != "CX_GRAPHICS_BACKEND"
            || matches!(
                key.as_str(),
                "PATH" | "HOME" | "WINEPREFIX" | "WINESERVER" | "WINELOADER" | "BASH_ENV" | "ENV"
            )
        {
            return Err(format!("Unsupported override {key}"));
        }
    }
    let dll_overrides =
        merge_winemenubuilder_disable(env.get("WINEDLLOVERRIDES").map(String::as_str));
    let mut cmd = Command::new(bin(app).join("wine"));
    cmd.args([
        "--bottle",
        name,
        "--cx-app",
        "steam.exe",
        "--",
        "-silent",
        "-applaunch",
        id,
    ])
    .args(extra_args)
    .envs(env)
    .env("WINEDLLOVERRIDES", dll_overrides)
    .env("CX_SKIP_MENUS", "1")
    .stdin(Stdio::null());
    Ok(cmd)
}
pub async fn open_steam(app: &Path, name: &str) -> Result<(), String> {
    bottle(name)?;
    let mut cmd = Command::new(bin(app).join("wine"));
    cmd.args(["--bottle", name, "--cx-app", "steam.exe"])
        .env("WINEDLLOVERRIDES", merge_winemenubuilder_disable(None))
        .env("CX_SKIP_MENUS", "1")
        .stdin(Stdio::null());
    let mut child = tokio::process::Command::from(cmd)
        .spawn()
        .map_err(|e| e.to_string())?;
    match tokio::time::timeout(Duration::from_millis(750), child.wait()).await {
        Ok(Ok(s)) if s.success() => Ok(()),
        Ok(_) => Err("CrossOver could not open Steam".into()),
        Err(_) => {
            tokio::spawn(async move {
                let _ = child.wait().await;
            });
            Ok(())
        }
    }
}
pub async fn launch(
    app: &Path,
    name: &str,
    id: &str,
    env: Settings,
    extra_args: &[String],
) -> Result<(), String> {
    bottle(name)?;
    let mut child = tokio::process::Command::from(command(app, name, id, env, extra_args)?)
        .spawn()
        .map_err(|e| e.to_string())?;
    match tokio::time::timeout(Duration::from_millis(750), child.wait()).await {
        Ok(Ok(s)) if s.success() => Ok(()),
        Ok(_) => Err("CrossOver could not start Steam".into()),
        Err(_) => {
            tokio::spawn(async move {
                let _ = child.wait().await;
            });
            Ok(())
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn child_only_overrides_and_argv() {
        let key = "ATRIUM_TEST_FLAG";
        let before = std::env::var_os(key);
        let cmd = command(
            Path::new("/Applications/CrossOver.app"),
            "Game Space",
            "42",
            [(key.into(), "test".into())].into(),
            &["-ResX=1920".into(), "-ResY=1080".into()],
        )
        .unwrap();
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            [
                "--bottle",
                "Game Space",
                "--cx-app",
                "steam.exe",
                "--",
                "-silent",
                "-applaunch",
                "42",
                "-ResX=1920",
                "-ResY=1080"
            ]
        );
        assert!(cmd
            .get_envs()
            .any(|(k, v)| k == key && v.unwrap() == "test"));
        assert_eq!(std::env::var_os(key), before);
        assert!(command(
            Path::new("/"),
            "Steam",
            "42",
            [("WINEPREFIX".into(), "/tmp".into())].into(),
            &[]
        )
        .is_err())
    }
    #[test]
    fn server_targets_only_selected_prefix() {
        let path = Path::new("/tmp/Game Space");
        let cmd = server(Path::new("/Applications/CrossOver.app"), path);
        assert!(cmd
            .get_envs()
            .any(|(k, v)| k == "WINEPREFIX" && v.unwrap() == path));
        assert!(cmd
            .get_envs()
            .any(|(k, v)| k == "CX_BOTTLE" && v.unwrap() == "Game Space"));
    }
    #[test]
    fn disables_winemenubuilder_without_clobbering_existing_overrides() {
        assert_eq!(merge_winemenubuilder_disable(None), "winemenubuilder.exe=d");
        assert_eq!(merge_winemenubuilder_disable(Some("")), "winemenubuilder.exe=d");
        assert_eq!(
            merge_winemenubuilder_disable(Some("dinput8=n,b")),
            "dinput8=n,b;winemenubuilder.exe=d"
        );
        assert_eq!(
            merge_winemenubuilder_disable(Some("dinput8=n,b;winemenubuilder.exe=n")),
            "dinput8=n,b;winemenubuilder.exe=n"
        );
    }
}
