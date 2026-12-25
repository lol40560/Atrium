use crate::crossover::locator;
use serde::{Deserialize, Serialize};
use std::{process::Command, sync::OnceLock};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareProfile {
    pub chip_name: String,
    pub gpu_cores: Option<u32>,
    pub gpu_tier: String,
    pub memory_gb: u64,
    pub memory_tier: String,
    pub model_name: String,
    pub fanless: bool,
    pub macos_version: String,
    pub crossover_version: Option<String>,
    pub summary: String,
}

static BASE_PROFILE: OnceLock<HardwareProfile> = OnceLock::new();

fn run_cmd(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

pub fn classify_gpu_tier(chip_name: &str) -> &'static str {
    let lower = chip_name.to_ascii_lowercase();
    if lower.contains("intel") {
        "intel"
    } else if lower.contains("ultra") {
        "ultra"
    } else if lower.contains("max") {
        "max"
    } else if lower.contains("pro") {
        "pro"
    } else {
        "base"
    }
}

pub fn classify_memory_tier(memory_gb: u64) -> &'static str {
    if memory_gb <= 8 {
        "8gb_or_less"
    } else if memory_gb < 24 {
        "16gb"
    } else {
        "24gb_plus"
    }
}

pub fn detect_fanless(model_name: &str, hw_model: &str) -> bool {
    let m = model_name.to_ascii_lowercase();
    let h = hw_model.to_ascii_lowercase();
    m.contains("macbook air") || h.contains("macbookair") || matches!(h.as_str(), "mac14,2" | "mac14,15" | "mac15,12" | "mac15,13" | "mac16,12" | "mac16,13")
}

pub fn parse_gpu_cores(ioreg_out: &str, profiler_out: &str) -> Option<u32> {
    for line in ioreg_out.lines() {
        if line.contains("gpu-core-count") {
            if let Some((_, rhs)) = line.split_once('=') {
                if let Ok(n) = rhs.trim().trim_matches(|c: char| !c.is_ascii_digit()).parse::<u32>() {
                    if n > 0 {
                        return Some(n);
                    }
                }
            }
        }
    }
    for line in profiler_out.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Total Number of Cores:") {
            if let Ok(n) = rest.trim().parse::<u32>() {
                if n > 0 {
                    return Some(n);
                }
            }
        }
    }
    None
}

pub fn parse_model_name(profiler_out: &str) -> Option<String> {
    profiler_out.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("Model Name:")?;
        let name = rest.trim();
        (!name.is_empty()).then(|| name.to_owned())
    })
}

pub fn format_summary(chip_name: &str, memory_gb: u64, fanless: bool) -> String {
    let cooling = if fanless { "Fanless" } else { "Active Cooling" };
    format!("{chip_name} · {memory_gb}GB · {cooling}")
}

fn read_crossover_version(custom: &str) -> Option<String> {
    let app = locator::locate(custom).ok()?;
    let plist = plist::Value::from_file(app.join("Contents/Info.plist")).ok()?;
    plist
        .as_dictionary()?
        .get("CFBundleShortVersionString")?
        .as_string()
        .map(String::from)
}

fn detect_base() -> HardwareProfile {
    let chip_name = run_cmd("/usr/sbin/sysctl", &["-n", "machdep.cpu.brand_string"])
        .unwrap_or_else(|| "Apple Silicon".into());
    let mem_bytes = run_cmd("/usr/sbin/sysctl", &["-n", "hw.memsize"])
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(16 * 1024 * 1024 * 1024);
    let memory_gb = ((mem_bytes as f64) / (1024.0 * 1024.0 * 1024.0)).round().max(1.0) as u64;
    let hw_model = run_cmd("/usr/sbin/sysctl", &["-n", "hw.model"]).unwrap_or_default();
    let hw_profiler =
        run_cmd("/usr/sbin/system_profiler", &["SPHardwareDataType"]).unwrap_or_default();
    let model_name = parse_model_name(&hw_profiler)
        .unwrap_or_else(|| if hw_model.is_empty() { "Mac".into() } else { hw_model.clone() });
    let ioreg_gpu = run_cmd("/usr/sbin/ioreg", &["-rc", "AGXAccelerator", "-d", "1"]).unwrap_or_default();
    let gpu_cores = parse_gpu_cores(&ioreg_gpu, "").or_else(|| {
        let disp = run_cmd("/usr/sbin/system_profiler", &["SPDisplaysDataType"]).unwrap_or_default();
        parse_gpu_cores("", &disp)
    });
    let gpu_tier = classify_gpu_tier(&chip_name).to_owned();
    let memory_tier = classify_memory_tier(memory_gb).to_owned();
    let fanless = detect_fanless(&model_name, &hw_model);
    let macos_version =
        run_cmd("/usr/bin/sw_vers", &["-productVersion"]).unwrap_or_else(|| "Unknown".into());
    let summary = format_summary(&chip_name, memory_gb, fanless);

    HardwareProfile {
        chip_name,
        gpu_cores,
        gpu_tier,
        memory_gb,
        memory_tier,
        model_name,
        fanless,
        macos_version,
        crossover_version: None,
        summary,
    }
}

pub fn detect(custom_crossover: &str) -> HardwareProfile {
    let mut profile = BASE_PROFILE.get_or_init(detect_base).clone();
    profile.crossover_version = read_crossover_version(custom_crossover);
    profile
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_gpu_and_memory_tiers() {
        assert_eq!(classify_gpu_tier("Apple M3"), "base");
        assert_eq!(classify_gpu_tier("Apple M3 Pro"), "pro");
        assert_eq!(classify_gpu_tier("Apple M4 Max"), "max");
        assert_eq!(classify_gpu_tier("Apple M2 Ultra"), "ultra");
        assert_eq!(classify_gpu_tier("Intel(R) Core(TM) i9"), "intel");

        assert_eq!(classify_memory_tier(8), "8gb_or_less");
        assert_eq!(classify_memory_tier(16), "16gb");
        assert_eq!(classify_memory_tier(18), "16gb");
        assert_eq!(classify_memory_tier(24), "24gb_plus");
        assert_eq!(classify_memory_tier(36), "24gb_plus");
    }

    #[test]
    fn detects_fanless_and_parses_cores() {
        assert!(detect_fanless("MacBook Air", "Mac15,12"));
        assert!(detect_fanless("Mac", "MacBookAir10,1"));
        assert!(!detect_fanless("MacBook Pro", "Mac15,6"));
        assert!(!detect_fanless("Mac mini", "Mac14,3"));

        assert_eq!(parse_gpu_cores("  \"gpu-core-count\" = 10\n", ""), Some(10));
        assert_eq!(
            parse_gpu_cores("", "      Total Number of Cores: 18\n"),
            Some(18)
        );
        assert_eq!(
            format_summary("Apple M3", 16, true),
            "Apple M3 · 16GB · Fanless"
        );
    }
}
