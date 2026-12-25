use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};
type Result<T> = std::result::Result<T, String>;
const SERVICE: &str = "com.atrium.mac";
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};
static KEYS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);
pub fn key(name: &str) -> Result<String> {
    let mut keys = KEYS.lock().unwrap();
    if let Some(value) = keys.get(name) {
        return Ok(value.clone());
    }
    let value = match get_generic_password(SERVICE, name) {
        Ok(bytes) => String::from_utf8(bytes).map_err(|_| "Invalid Keychain entry")?,
        Err(e) if e.code() == -25300 => String::new(),
        Err(_) => return Err(format!("Allow Keychain access for {name}.")),
    };
    keys.insert(name.into(), value.clone());
    Ok(value)
}
pub fn save_key(name: &str, value: &str) -> Result<()> {
    let value = value.trim();
    let mut keys = KEYS.lock().unwrap();
    if value.is_empty() {
        match delete_generic_password(SERVICE, name) {
            Ok(()) => (),
            Err(e) if e.code() == -25300 => (),
            Err(_) => return Err(format!("Could not remove {name} key.")),
        }
    } else {
        set_generic_password(SERVICE, name, value.as_bytes())
            .map_err(|_| format!("Cannot save {name} key to Keychain."))?
    }
    keys.insert(name.into(), value.into());
    Ok(())
}
