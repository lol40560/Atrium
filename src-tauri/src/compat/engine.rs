use super::{
    external::{community_links, AwacyMatch, CuratedRecipe, PcgwMeta, SteamStoreMeta},
    hardware::HardwareProfile,
    sniffer::{emulator_scale_advice, SniffResult},
    verdicts::UserVerdict,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupDiffEntry {
    pub key: String,
    pub label: String,
    pub current_value: String,
    pub recommended_value: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecommendedCrossOver {
    pub graphics_backend: String,
    pub sync_mode: String,
    pub rosetta_avx: bool,
    pub enable_metal_fx: bool,
    pub diffs: Vec<SetupDiffEntry>,
    pub env_patch: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorAdvice {
    pub recommended_scale: String,
    pub renderer_hint: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalLinks {
    pub codeweavers_url: Option<String>,
    pub mac_gaming_db_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatibilityReport {
    pub item_id: String,
    pub tier: String, // "verified" | "playable" | "caution" | "blocked" | "unknown"
    pub tier_reason: String,
    pub expected_performance: String,
    pub detected_tech: Vec<String>,
    pub advisories: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recommended_cross_over: Option<RecommendedCrossOver>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emulator_advice: Option<EmulatorAdvice>,
    pub external_links: ExternalLinks,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_verdict: Option<UserVerdict>,
}

pub struct EvalInput<'a> {
    pub item_id: &'a str,
    pub title: &'a str,
    pub kind: &'a str,
    pub platform: Option<&'a str>,
    pub hardware: &'a HardwareProfile,
    pub sniff: &'a SniffResult,
    pub recipe: Option<&'a CuratedRecipe>,
    pub steam: Option<&'a SteamStoreMeta>,
    pub awacy: Option<&'a AwacyMatch>,
    pub pcgw: Option<&'a PcgwMeta>,
    pub current_env: &'a BTreeMap<String, String>,
    pub user_verdict: Option<&'a UserVerdict>,
    pub throttled_recently: bool,
}

fn current_sync(env: &BTreeMap<String, String>) -> &'static str {
    if env.get("WINEMSYNC").is_some_and(|v| v == "1") {
        "msync"
    } else if env.get("WINEESYNC").is_some_and(|v| v == "1") {
        "esync"
    } else {
        "none"
    }
}

fn downgrade_one(tier: &str) -> &'static str {
    match tier {
        "verified" => "playable",
        "playable" => "caution",
        "caution" => "caution",
        "blocked" => "blocked",
        _ => "caution",
    }
}

fn expected_fps_range(tier: &str, gpu_tier: &str, demanding: bool, is_native: bool) -> String {
    if tier == "blocked" {
        return "Blocked on macOS / CrossOver".into();
    }
    if !demanding {
        return match gpu_tier {
            "max" | "ultra" => "1440p–4K High · 60–120 FPS".into(),
            "pro" => "1080p–1440p High · 60–120 FPS".into(),
            _ => "1080p High · 60 FPS".into(),
        };
    }
    match (gpu_tier, is_native) {
        ("ultra" | "max", true) => "1440p High · 60–90 FPS".into(),
        ("ultra" | "max", false) => "1080p–1440p High · 55–80 FPS".into(),
        ("pro", true) => "1080p–1440p High · 55–75 FPS".into(),
        ("pro", false) => "1080p Medium–High · 45–60 FPS".into(),
        ("intel", _) => "720p–1080p Low · 30–45 FPS".into(),
        (_, true) => "1080p Medium · 45–60 FPS".into(),
        (_, false) => "900p–1080p Low–Medium · 30–50 FPS".into(),
    }
}

pub fn evaluate(input: &EvalInput<'_>) -> CompatibilityReport {
    let (cw_url, mgdb_url) = community_links(input.title);
    let external_links = ExternalLinks {
        codeweavers_url: Some(cw_url),
        mac_gaming_db_url: Some(mgdb_url),
    };
    let mut tech = BTreeSet::new();
    let mut advisories: Vec<String> = Vec::new();

    if input.throttled_recently {
        advisories.push(
            "Thermal throttling was observed in your last long session — try capping FPS or lowering shadows."
                .into(),
        );
    }

    // --- Case 1: Retro Emulator ROM ---
    if input.kind == "emulator_rom" {
        let plat = input.platform.unwrap_or("custom");
        let (scale, renderer) = emulator_scale_advice(plat, &input.hardware.gpu_tier);
        tech.insert(plat.to_ascii_uppercase());
        tech.insert("METAL".into());
        if input.hardware.fanless && plat.eq_ignore_ascii_case("switch") {
            advisories.push(
                "Fanless MacBook Air: cap in-game FPS to 30 or 60 for steady thermals.".into(),
            );
        }
        let mut tier = if plat.eq_ignore_ascii_case("switch") && input.hardware.gpu_tier == "base" {
            "playable"
        } else {
            "verified"
        };
        let mut reason = if tier == "verified" {
            format!("Runs smoothly via {renderer} at {scale}")
        } else {
            format!("Playable via {renderer} at {scale}")
        };
        if let Some(v) = input.user_verdict {
            if v.rating == "great" {
                tier = "verified";
                reason = "Verified on This Mac".into();
            } else if v.rating == "issues" {
                tier = "caution";
            }
        }
        return CompatibilityReport {
            item_id: input.item_id.into(),
            tier: tier.into(),
            tier_reason: reason,
            expected_performance: format!("{scale} · 30–60 FPS"),
            detected_tech: tech.into_iter().collect(),
            advisories,
            recommended_cross_over: None,
            emulator_advice: Some(EmulatorAdvice {
                recommended_scale: scale,
                renderer_hint: renderer,
            }),
            external_links,
            user_verdict: input.user_verdict.cloned(),
        };
    }

    // --- Case 2: macOS Native Game ---
    if input.kind == "macos_native" {
        let arch = input.sniff.arch.as_deref();
        let mut blocked = false;
        let mut tier = "verified";
        let mut reason;
        let mut demanding = input.recipe.is_some_and(|r| r.demanding_3d);

        match arch {
            Some("arm64") => {
                tech.insert("ARM64".into());
                tech.insert("Apple Silicon Native".into());
                reason = "Apple Silicon Native".into();
            }
            Some("universal") => {
                tech.insert("UNIVERSAL".into());
                tech.insert("Apple Silicon Native".into());
                reason = "Apple Silicon Native".into();
            }
            Some("x86_64") => {
                tech.insert("X86_64".into());
                tech.insert("ROSETTA 2".into());
                tier = "playable";
                reason = "Runs via Rosetta 2 translation".into();
                advisories.push(
                    "Intel binary runs under Rosetta 2 — expect slight translation overhead; enable MetalFX or resolution scaling if available."
                        .into(),
                );
            }
            Some("i386") => {
                tech.insert("32-BIT".into());
                blocked = true;
                tier = "blocked";
                reason = "32-bit macOS binary is unsupported on modern macOS".into();
                advisories.push(
                    "macOS Catalina and newer cannot run 32-bit Intel binaries.".into(),
                );
            }
            _ => {
                tier = "playable";
                reason = "macOS application".into();
            }
        }
        for fw in &input.sniff.frameworks {
            tech.insert(fw.to_ascii_uppercase());
        }
        if input.sniff.frameworks.iter().any(|f| f == "OpenGL")
            && !input.sniff.frameworks.iter().any(|f| f == "Metal")
        {
            advisories.push("Uses legacy OpenGL — performance may vary on newer macOS versions.".into());
        }
        if let Some(steam) = input.steam {
            if steam.recommended_ram_gb.is_some_and(|r| r >= 16) {
                demanding = true;
            }
        }
        if !blocked && input.hardware.fanless && demanding {
            advisories.push(
                "Fanless MacBook Air: cap in-game FPS to 40 or 60 for steady thermals.".into(),
            );
        }
        if !blocked {
            if let Some(v) = input.user_verdict {
                if v.rating == "great" {
                    tier = "verified";
                    reason = "Verified on This Mac".into();
                } else if v.rating == "issues" && tier != "caution" {
                    tier = "caution";
                }
            }
        }
        let perf = expected_fps_range(tier, &input.hardware.gpu_tier, demanding, true);
        return CompatibilityReport {
            item_id: input.item_id.into(),
            tier: tier.into(),
            tier_reason: reason,
            expected_performance: perf,
            detected_tech: tech.into_iter().collect(),
            advisories,
            recommended_cross_over: None,
            emulator_advice: None,
            external_links,
            user_verdict: input.user_verdict.cloned(),
        };
    }

    // --- Case 3: CrossOver Windows Game ---
    let mut apis: BTreeSet<String> = input.sniff.graphics_apis.iter().cloned().collect();
    if let Some(pcgw) = input.pcgw {
        for api in &pcgw.apis {
            apis.insert(api.clone());
        }
    }
    if let Some(dx) = input.steam.and_then(|s| s.directx_version) {
        if apis.is_empty() {
            apis.insert(format!("DX{dx}"));
        }
    }
    for api in &apis {
        tech.insert(api.clone());
    }
    if let Some(is64) = input.sniff.is_64bit {
        tech.insert(if is64 { "64-BIT".into() } else { "32-BIT".into() });
    }
    for up in &input.sniff.upscalers {
        tech.insert(up.clone());
    }
    if let Some(pcgw) = input.pcgw {
        for eng in pcgw.engines.iter().take(2) {
            tech.insert(eng.to_ascii_uppercase());
        }
    }

    let has_dx12 = apis.contains("DX12");
    let has_dx11_or_10 = apis.contains("DX11") || apis.contains("DX10");
    let has_dx9 = apis.contains("DX9");
    let has_dlss = input.sniff.upscalers.iter().any(|u| u == "DLSS");

    // Detect anti-cheat blocks
    let awacy_blocked = input
        .awacy
        .is_some_and(|m| matches!(m.status.as_str(), "Denied" | "Broken"));
    let recipe_blocked = input.recipe.is_some_and(|r| r.blocked);
    let local_ac = input.sniff.anti_cheats.first().cloned();
    // Respect curated recipes where anti-cheat is offline-playable (e.g., ELDEN RING).
    let recipe_overrides_ac = input.recipe.is_some_and(|r| !r.blocked);
    let blocked =
        recipe_blocked || (!recipe_overrides_ac && (local_ac.is_some() || awacy_blocked));

    if blocked {
        let ac_name = input
            .recipe
            .and_then(|r| r.anti_cheat.clone())
            .or_else(|| input.awacy.and_then(|a| a.anti_cheat.clone()))
            .or(local_ac)
            .unwrap_or_else(|| "Kernel Anti-Cheat".into());
        tech.insert(ac_name.to_ascii_uppercase());
        if let Some(tip) = input.recipe.and_then(|r| r.tip.clone()) {
            advisories.push(tip);
        } else {
            advisories.push(format!(
                "{ac_name} requires kernel-level access unavailable under CrossOver/Wine."
            ));
        }
        return CompatibilityReport {
            item_id: input.item_id.into(),
            tier: "blocked".into(),
            tier_reason: format!("Blocked by {ac_name}"),
            expected_performance: "Blocked on macOS / CrossOver".into(),
            detected_tech: tech.into_iter().collect(),
            advisories,
            recommended_cross_over: None,
            emulator_advice: None,
            external_links,
            user_verdict: input.user_verdict.cloned(),
        };
    }

    // Determine recommended CrossOver backend & env vars
    let (backend, sync_mode, rosetta_avx, enable_metal_fx, mut tier, mut reason) =
        if let Some(r) = input.recipe {
            let reason = if let Some(v) = r.tip.as_deref() {
                v.to_owned()
            } else {
                format!("Curated recipe: {}", r.graphics_backend.to_uppercase())
            };
            (
                r.graphics_backend.clone(),
                r.sync_mode.clone(),
                r.rosetta_avx,
                r.enable_metal_fx || (has_dlss && r.graphics_backend == "d3dmetal"),
                r.tier.as_str(),
                reason,
            )
        } else if has_dx12 {
            (
                "d3dmetal".into(),
                "msync".into(),
                true,
                has_dlss,
                "playable",
                "DirectX 12 title — D3DMetal recommended".into(),
            )
        } else if has_dx11_or_10 {
            advisories.push("Switch to D3DMetal if you see visual artifacts.".into());
            (
                "dxmt".into(),
                "msync".into(),
                false,
                false,
                "playable",
                "DirectX 11/10 title — DXMT recommended".into(),
            )
        } else if has_dx9 {
            (
                "dxvk".into(),
                "msync".into(),
                false,
                false,
                "playable",
                "DirectX 9 title — DXVK recommended (WineD3D fallback)".into(),
            )
        } else {
            (
                "d3dmetal".into(),
                "msync".into(),
                false,
                false,
                "unknown",
                "No direct API fingerprint — D3DMetal is a safe default".into(),
            )
        };

    // Build validated env patch and diff against current effective config
    let mut env_patch = BTreeMap::new();
    env_patch.insert("CX_GRAPHICS_BACKEND".into(), backend.clone());
    env_patch.insert(
        "WINEMSYNC".into(),
        if sync_mode == "msync" { "1" } else { "0" }.into(),
    );
    env_patch.insert(
        "WINEESYNC".into(),
        if sync_mode == "esync" { "1" } else { "0" }.into(),
    );
    if rosetta_avx {
        env_patch.insert("ROSETTA_ADVERTISE_AVX".into(), "1".into());
    }
    if enable_metal_fx {
        env_patch.insert("D3DM_ENABLE_METALFX".into(), "1".into());
    }

    let mut diffs = Vec::new();
    let cur_backend = input
        .current_env
        .get("CX_GRAPHICS_BACKEND")
        .map(String::as_str)
        .unwrap_or("auto");
    if !cur_backend.eq_ignore_ascii_case(&backend) {
        diffs.push(SetupDiffEntry {
            key: "CX_GRAPHICS_BACKEND".into(),
            label: "Graphics Backend".into(),
            current_value: cur_backend.to_uppercase(),
            recommended_value: backend.to_uppercase(),
        });
    }
    let cur_sync = current_sync(input.current_env);
    if cur_sync != sync_mode {
        diffs.push(SetupDiffEntry {
            key: "WINEMSYNC".into(),
            label: "Sync Mode".into(),
            current_value: cur_sync.to_uppercase(),
            recommended_value: sync_mode.to_uppercase(),
        });
    }
    let cur_avx = input
        .current_env
        .get("ROSETTA_ADVERTISE_AVX")
        .map(String::as_str)
        .unwrap_or("0");
    if rosetta_avx && cur_avx != "1" {
        diffs.push(SetupDiffEntry {
            key: "ROSETTA_ADVERTISE_AVX".into(),
            label: "Rosetta AVX".into(),
            current_value: "OFF".into(),
            recommended_value: "ON".into(),
        });
    }
    let cur_mfx = input
        .current_env
        .get("D3DM_ENABLE_METALFX")
        .map(String::as_str)
        .unwrap_or("0");
    if enable_metal_fx && cur_mfx != "1" {
        diffs.push(SetupDiffEntry {
            key: "D3DM_ENABLE_METALFX".into(),
            label: "MetalFX Upscaling".into(),
            current_value: "OFF".into(),
            recommended_value: "ON".into(),
        });
    }

    let demanding = input
        .recipe
        .is_some_and(|r| r.demanding_3d)
        || has_dx12
        || input
            .steam
            .and_then(|s| s.recommended_ram_gb)
            .is_some_and(|ram| ram >= 12);

    // Hardware-tailored advisories
    let native_mac = input.steam.is_some_and(|s| s.mac_native)
        || input.recipe.is_some_and(|r| r.native_mac_available);
    if native_mac {
        advisories.push(
            "Native macOS version available on Steam for better battery and performance.".into(),
        );
    }
    if input.hardware.fanless && demanding {
        advisories.push(
            "Fanless MacBook Air: cap in-game FPS to 40 or 60 for steady thermals.".into(),
        );
    }
    let rec_ram = input
        .steam
        .and_then(|s| s.recommended_ram_gb)
        .or_else(|| input.recipe.and_then(|r| r.recommended_ram_gb));
    if rec_ram.is_some_and(|r| r >= input.hardware.memory_gb)
        || (input.hardware.memory_tier == "8gb_or_less" && demanding)
    {
        tier = downgrade_one(tier);
        advisories.push(format!(
            "Tight unified memory ({}GB) for this title — enable Console Mode (Graceful Quit) and lower texture quality.",
            input.hardware.memory_gb
        ));
    }
    if let Some(tip) = input.recipe.and_then(|r| r.tip.clone()) {
        if !advisories.contains(&tip) && tip != reason {
            advisories.push(tip);
        }
    }

    if let Some(v) = input.user_verdict {
        if v.rating == "great" {
            tier = "verified";
            reason = "Verified on This Mac".into();
        } else if v.rating == "issues" && tier != "blocked" {
            tier = "caution";
        }
    }

    let perf = expected_fps_range(tier, &input.hardware.gpu_tier, demanding, false);

    CompatibilityReport {
        item_id: input.item_id.into(),
        tier: tier.into(),
        tier_reason: reason,
        expected_performance: perf,
        detected_tech: tech.into_iter().collect(),
        advisories,
        recommended_cross_over: Some(RecommendedCrossOver {
            graphics_backend: backend,
            sync_mode,
            rosetta_avx,
            enable_metal_fx,
            diffs,
            env_patch,
        }),
        emulator_advice: None,
        external_links,
        user_verdict: input.user_verdict.cloned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hw(gpu_tier: &str, memory_gb: u64, fanless: bool) -> HardwareProfile {
        HardwareProfile {
            chip_name: "Apple M3".into(),
            gpu_cores: Some(10),
            gpu_tier: gpu_tier.into(),
            memory_gb,
            memory_tier: if memory_gb <= 8 {
                "8gb_or_less".into()
            } else if memory_gb < 24 {
                "16gb".into()
            } else {
                "24gb_plus".into()
            },
            model_name: if fanless {
                "MacBook Air".into()
            } else {
                "MacBook Pro".into()
            },
            fanless,
            macos_version: "15.0".into(),
            crossover_version: Some("25.0".into()),
            summary: format!("Apple M3 · {memory_gb}GB"),
        }
    }

    #[test]
    fn dx12_with_dlss_recommends_d3dmetal_metalfx_and_computes_diffs() {
        let sniff = SniffResult {
            graphics_apis: vec!["DX12".into()],
            upscalers: vec!["DLSS".into()],
            is_64bit: Some(true),
            ..Default::default()
        };
        let env = BTreeMap::from([
            ("CX_GRAPHICS_BACKEND".into(), "dxmt".into()),
            ("WINEMSYNC".into(), "0".into()),
            ("WINEESYNC".into(), "1".into()),
        ]);
        let r = evaluate(&EvalInput {
            item_id: "cx:Steam:1",
            title: "Test DX12",
            kind: "crossover_steam",
            platform: None,
            hardware: &hw("pro", 24, false),
            sniff: &sniff,
            recipe: None,
            steam: None,
            awacy: None,
            pcgw: None,
            current_env: &env,
            user_verdict: None,
            throttled_recently: false,
        });
        let rec = r.recommended_cross_over.unwrap();
        assert_eq!(rec.graphics_backend, "d3dmetal");
        assert_eq!(rec.sync_mode, "msync");
        assert!(rec.rosetta_avx);
        assert!(rec.enable_metal_fx);
        assert_eq!(rec.diffs.len(), 4);

        // Already matching env produces zero diffs
        let matching = rec.env_patch.clone();
        let r2 = evaluate(&EvalInput {
            item_id: "cx:Steam:1",
            title: "Test DX12",
            kind: "crossover_steam",
            platform: None,
            hardware: &hw("pro", 24, false),
            sniff: &sniff,
            recipe: None,
            steam: None,
            awacy: None,
            pcgw: None,
            current_env: &matching,
            user_verdict: None,
            throttled_recently: false,
        });
        assert!(r2.recommended_cross_over.unwrap().diffs.is_empty());
    }

    #[test]
    fn dx11_recommends_dxmt_and_artifact_advisory() {
        let sniff = SniffResult {
            graphics_apis: vec!["DX11".into()],
            is_64bit: Some(true),
            ..Default::default()
        };
        let r = evaluate(&EvalInput {
            item_id: "cx:Steam:2",
            title: "Test DX11",
            kind: "crossover_steam",
            platform: None,
            hardware: &hw("base", 16, true),
            sniff: &sniff,
            recipe: None,
            steam: None,
            awacy: None,
            pcgw: None,
            current_env: &BTreeMap::new(),
            user_verdict: None,
            throttled_recently: false,
        });
        assert_eq!(r.recommended_cross_over.unwrap().graphics_backend, "dxmt");
        assert!(r
            .advisories
            .iter()
            .any(|a| a.contains("Switch to D3DMetal")));
    }

    #[test]
    fn ram_pressure_and_fanless_air_advisories() {
        let sniff = SniffResult {
            graphics_apis: vec!["DX12".into()],
            ..Default::default()
        };
        let steam = SteamStoreMeta {
            mac_native: true,
            min_ram_gb: Some(8),
            recommended_ram_gb: Some(16),
            directx_version: Some(12),
        };
        let r8 = evaluate(&EvalInput {
            item_id: "cx:Steam:3",
            title: "Heavy Game",
            kind: "crossover_steam",
            platform: None,
            hardware: &hw("base", 8, true),
            sniff: &sniff,
            recipe: None,
            steam: Some(&steam),
            awacy: None,
            pcgw: None,
            current_env: &BTreeMap::new(),
            user_verdict: None,
            throttled_recently: false,
        });
        assert_eq!(r8.tier, "caution");
        assert!(r8.advisories.iter().any(|a| a.contains("Fanless MacBook Air")));
        assert!(r8.advisories.iter().any(|a| a.contains("Console Mode")));
        assert!(r8.advisories.iter().any(|a| a.contains("Native macOS version")));

        let r24 = evaluate(&EvalInput {
            item_id: "cx:Steam:3",
            title: "Heavy Game",
            kind: "crossover_steam",
            platform: None,
            hardware: &hw("pro", 24, false),
            sniff: &sniff,
            recipe: None,
            steam: Some(&steam),
            awacy: None,
            pcgw: None,
            current_env: &BTreeMap::new(),
            user_verdict: None,
            throttled_recently: false,
        });
        assert_eq!(r24.tier, "playable");
        assert!(!r24.advisories.iter().any(|a| a.contains("Fanless MacBook Air")));
        assert!(!r24.advisories.iter().any(|a| a.contains("Console Mode")));
    }

    #[test]
    fn blocks_anticheat_and_32bit_macos_and_notes_rosetta() {
        let ac_sniff = SniffResult {
            anti_cheats: vec!["Easy Anti-Cheat".into()],
            ..Default::default()
        };
        let blocked = evaluate(&EvalInput {
            item_id: "cx:Steam:1172470",
            title: "Apex Legends",
            kind: "crossover_steam",
            platform: None,
            hardware: &hw("pro", 24, false),
            sniff: &ac_sniff,
            recipe: None,
            steam: None,
            awacy: None,
            pcgw: None,
            current_env: &BTreeMap::new(),
            user_verdict: None,
            throttled_recently: false,
        });
        assert_eq!(blocked.tier, "blocked");
        assert!(blocked.recommended_cross_over.is_none());

        let mac32 = evaluate(&EvalInput {
            item_id: "mac:old",
            title: "Old Mac Game",
            kind: "macos_native",
            platform: None,
            hardware: &hw("base", 16, false),
            sniff: &SniffResult {
                arch: Some("i386".into()),
                ..Default::default()
            },
            recipe: None,
            steam: None,
            awacy: None,
            pcgw: None,
            current_env: &BTreeMap::new(),
            user_verdict: None,
            throttled_recently: false,
        });
        assert_eq!(mac32.tier, "blocked");

        let rosetta = evaluate(&EvalInput {
            item_id: "mac:x64",
            title: "Intel Mac Game",
            kind: "macos_native",
            platform: None,
            hardware: &hw("base", 16, false),
            sniff: &SniffResult {
                arch: Some("x86_64".into()),
                frameworks: vec!["OpenGL".into()],
                ..Default::default()
            },
            recipe: None,
            steam: None,
            awacy: None,
            pcgw: None,
            current_env: &BTreeMap::new(),
            user_verdict: None,
            throttled_recently: false,
        });
        assert_eq!(rosetta.tier, "playable");
        assert!(rosetta.advisories.iter().any(|a| a.contains("Rosetta 2")));
    }
}
