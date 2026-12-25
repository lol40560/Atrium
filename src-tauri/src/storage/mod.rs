pub mod playtime;
pub mod volumes;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
pub fn root() -> PathBuf {
    crate::crossover::locator::home().join("Library/Application Support/com.atrium.mac")
}
pub fn write(path: &Path, data: &impl serde::Serialize) -> std::io::Result<()> {
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(&serde_json::to_vec(data)?)?;
    file.persist(path)?;
    Ok(())
}
