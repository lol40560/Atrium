use serde::Serialize;
use std::{collections::BTreeMap, fs, io::Write, path::Path};
pub type Settings = BTreeMap<String, String>;
#[derive(Debug, Serialize)]
pub struct Error {
    pub code: &'static str,
    pub message: String,
}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self {
            code: "IO",
            message: e.to_string(),
        }
    }
}
pub fn valid(k: &str, v: &str) -> bool {
    match k {
        "CX_GRAPHICS_BACKEND" => matches!(v, "auto" | "dxmt" | "d3dmetal" | "dxvk" | "wined3d"),
        "WINEMSYNC"
        | "WINEESYNC"
        | "MTL_HUD_ENABLED"
        | "ROSETTA_ADVERTISE_AVX"
        | "D3DM_ENABLE_METALFX" => matches!(v, "0" | "1"),
        _ => false,
    }
}
fn transform(input: &str, mut patch: Settings) -> (Settings, String) {
    let newline = if input.contains("\r\n") { "\r\n" } else { "\n" };
    let mut values = Settings::new();
    let mut replaced = vec![];
    let mut lines = vec![];
    let mut env = false;
    let mut insert = None;
    for line in input.split_inclusive('\n') {
        let trim = line.trim_start_matches('\u{feff}').trim_start();
        if trim.starts_with('[') {
            env = trim.starts_with("[EnvironmentVariables]")
        }
        lines.push(line.to_owned());
        if !env {
            continue;
        }
        insert = Some(lines.len());
        let Some((key, tail)) = trim.strip_prefix('"').and_then(|s| s.split_once('"')) else {
            continue;
        };
        let Some(tail) = tail
            .trim_start()
            .strip_prefix('=')
            .and_then(|v| v.trim_start().strip_prefix('"'))
        else {
            continue;
        };
        let Some((value, _)) = tail.split_once('"') else {
            continue;
        };
        if valid(key, value) {
            values.insert(key.into(), value.into());
        }
        if let Some(new) = patch.get(key) {
            replaced.push(key);
            let i = line.len() - tail.len();
            lines
                .last_mut()
                .unwrap()
                .replace_range(i..i + value.len(), new);
        }
    }
    for k in replaced {
        patch.remove(k);
    }
    if !patch.is_empty() {
        let i = insert.unwrap_or(lines.len());
        let mut extra = String::new();
        if i > 0 && !lines[i - 1].ends_with('\n') {
            extra.push_str(newline)
        }
        if insert.is_none() {
            extra.push_str("[EnvironmentVariables]");
            extra.push_str(newline)
        }
        for (k, v) in patch {
            extra.push_str(&format!("\"{k}\" = \"{v}\"{newline}"))
        }
        lines.insert(i, extra);
    }
    (values, lines.concat())
}
pub fn read(path: &Path) -> Result<Settings, Error> {
    Ok(transform(&fs::read_to_string(path)?, Settings::new()).0)
}
pub fn write(
    path: &Path,
    patch: Settings,
    running: impl Fn() -> std::io::Result<bool>,
) -> Result<(), Error> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || patch.iter().any(|(k, v)| !valid(k, v)) {
        return Err(Error {
            code: "INVALID",
            message: "Invalid config or setting".into(),
        });
    }
    let old = fs::read_to_string(path)?;
    let (_, new) = transform(&old, patch);
    let current = transform(&new, Settings::new()).0;
    if ["WINEMSYNC", "WINEESYNC"]
        .iter()
        .all(|k| current.get(*k).is_some_and(|v| v == "1"))
    {
        return Err(Error {
            code: "SYNC",
            message: "Select one sync mode".into(),
        });
    }
    if new == old {
        return Ok(());
    }
    let guard = || -> Result<(), Error> {
        if running()? {
            return Err(Error {
                code: "BOTTLE_RUNNING",
                message: "Stop the bottle before saving changes.".into(),
            });
        }
        Ok(())
    };
    guard()?;
    let stage = |s: &str| -> std::io::Result<tempfile::NamedTempFile> {
        let mut f = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        f.write_all(s.as_bytes())?;
        f.as_file().set_permissions(meta.permissions())?;
        f.as_file().sync_all()?;
        Ok(f)
    };
    stage(&old)?
        .persist(path.with_extension("conf.bak"))
        .map_err(|e| e.error)?;
    let tmp = stage(&new)?;
    guard()?;
    if fs::read_to_string(path)? != old {
        return Err(Error {
            code: "STALE",
            message: "Configuration changed. Reopen settings.".into(),
        });
    }
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn patch() -> Settings {
        [
            ("WINEMSYNC".into(), "1".into()),
            ("WINEESYNC".into(), "0".into()),
        ]
        .into()
    }
    #[test]
    fn round_trip() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("cxbottle.conf");
        let s="[Bottle]\r\n\"WINEMSYNC\"=\"0\"\r\n\r\n[EnvironmentVariables]\r\n  \"WINEMSYNC\" = \"0\" ; test\r\n# keep\r\n[Other]\r\nraw";
        fs::write(&p, s).unwrap();
        assert_eq!(transform(s, Settings::new()).1, s);
        write(&p, patch(), || Ok(false)).unwrap();
        assert_eq!(fs::read_to_string(p.with_extension("conf.bak")).unwrap(), s);
        assert_eq!(
            fs::read_to_string(&p).unwrap(),
            s.replace("\"0\" ;", "\"1\" ;")
                .replace("[Other]", "\"WINEESYNC\" = \"0\"\r\n[Other]")
        );
        assert_eq!(read(&p).unwrap(), patch());
    }
    #[test]
    fn missing_section() {
        let s = transform("[Bottle]", patch()).1;
        assert!(s.starts_with("[Bottle]\n[EnvironmentVariables]\n"));
        assert_eq!(transform(&s, patch()).1, s)
    }
    #[test]
    fn guard() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("cxbottle.conf");
        fs::write(&p, "original").unwrap();
        assert_eq!(
            write(&p, patch(), || Ok(true)).unwrap_err().code,
            "BOTTLE_RUNNING"
        );
        assert_eq!(fs::read_to_string(p).unwrap(), "original");
    }
}
#[cfg(test)]
mod guard_tests {
    use super::*;
    #[test]
    fn refuse_late_start_and_probe_error() {
        let temp = tempfile::tempdir().unwrap();
        let p = temp.path().join("cxbottle.conf");
        fs::write(&p, "[Bottle]").unwrap();
        let patch = Settings::from([("CX_GRAPHICS_BACKEND".into(), "dxmt".into())]);
        let checked = std::cell::Cell::new(false);
        let err = write(&p, patch.clone(), || Ok(checked.replace(true))).unwrap_err();
        assert_eq!(err.code, "BOTTLE_RUNNING");
        assert_eq!(
            write(&p, patch, || Err(std::io::Error::other("probe failed")))
                .unwrap_err()
                .code,
            "IO"
        );
        assert_eq!(fs::read_to_string(p).unwrap(), "[Bottle]");
    }
    #[test]
    fn reject_conflicting_sync_and_arbitrary_keys() {
        let temp = tempfile::tempdir().unwrap();
        let p = temp.path().join("cxbottle.conf");
        fs::write(&p, "[EnvironmentVariables]\n\"WINEMSYNC\" = \"1\"\n").unwrap();
        for key in ["WINEESYNC", "PATH"] {
            assert!(write(&p, [(key.into(), "1".into())].into(), || Ok(false)).is_err())
        }
        assert!(!p.with_extension("conf.bak").exists());
    }
}
