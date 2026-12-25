use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::Command,
};
#[cfg(test)]
use std::{fs, io::Cursor};
use walkdir::WalkDir;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SniffResult {
    pub graphics_apis: Vec<String>,
    pub upscalers: Vec<String>,
    pub anti_cheats: Vec<String>,
    pub arch: Option<String>,
    pub frameworks: Vec<String>,
    pub is_64bit: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MachoArch {
    Arm64,
    Universal,
    X86_64,
    I386,
    Unknown,
}

impl MachoArch {
    pub fn as_str(&self) -> Option<&'static str> {
        match self {
            Self::Arm64 => Some("arm64"),
            Self::Universal => Some("universal"),
            Self::X86_64 => Some("x86_64"),
            Self::I386 => Some("i386"),
            Self::Unknown => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachoInfo {
    pub arch: MachoArch,
    pub frameworks: Vec<String>,
}

const CPU_TYPE_X86: u32 = 7;
const CPU_TYPE_X86_64: u32 = 0x0100_0007;
const CPU_TYPE_ARM64: u32 = 0x0100_000C;
const LC_LOAD_DYLIB: u32 = 0x0C;
const LC_LOAD_WEAK_DYLIB: u32 = 0x8000_0018;

fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(buf.get(off..off + 2)?.try_into().ok()?))
}
fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(buf.get(off..off + 4)?.try_into().ok()?))
}
fn read_u32_be(buf: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_be_bytes(buf.get(off..off + 4)?.try_into().ok()?))
}
fn read_u64_be(buf: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_be_bytes(buf.get(off..off + 8)?.try_into().ok()?))
}

fn read_c_string_from_reader<R: Read + Seek>(r: &mut R, offset: u64, max_len: usize) -> Option<String> {
    r.seek(SeekFrom::Start(offset)).ok()?;
    let mut buf = vec![0u8; max_len];
    let n = r.read(&mut buf).ok()?;
    if n == 0 {
        return None;
    }
    let slice = &buf[..n];
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    let s = std::str::from_utf8(&slice[..end]).ok()?.trim();
    (!s.is_empty()).then(|| s.to_owned())
}

#[derive(Clone, Copy)]
struct PeSection {
    vaddr: u32,
    vsize: u32,
    raw_ptr: u32,
    raw_size: u32,
}

fn rva_to_offset(sections: &[PeSection], rva: u32) -> Option<u64> {
    for s in sections {
        let span = s.vsize.max(s.raw_size);
        if rva >= s.vaddr && rva < s.vaddr.saturating_add(span) {
            let delta = rva - s.vaddr;
            if delta < s.raw_size || s.raw_size == 0 {
                return Some(s.raw_ptr as u64 + delta as u64);
            }
        }
    }
    None
}

/// Pure-Rust PE32 / PE32+ import and delay-import DLL name parser.
/// Never panics on malformed or truncated inputs.
pub fn parse_pe_imports_reader<R: Read + Seek>(r: &mut R) -> Option<(bool, Vec<String>)> {
    let mut dos = [0u8; 64];
    r.seek(SeekFrom::Start(0)).ok()?;
    r.read_exact(&mut dos).ok()?;
    if &dos[0..2] != b"MZ" {
        return None;
    }
    let pe_off = read_u32_le(&dos, 0x3C)? as u64;
    if pe_off < 0x40 || pe_off > 64 * 1024 * 1024 {
        return None;
    }
    r.seek(SeekFrom::Start(pe_off)).ok()?;
    let mut coff = [0u8; 24];
    r.read_exact(&mut coff).ok()?;
    if &coff[0..4] != b"PE\0\0" {
        return None;
    }
    let num_sections = read_u16_le(&coff, 6)? as usize;
    let opt_size = read_u16_le(&coff, 20)? as usize;
    if num_sections == 0 || num_sections > 96 || opt_size < 96 || opt_size > 4096 {
        return None;
    }

    let mut opt = vec![0u8; opt_size];
    r.read_exact(&mut opt).ok()?;
    let magic = read_u16_le(&opt, 0)?;
    let (is_64bit, dd_off) = match magic {
        0x010B => (false, 96usize),
        0x020B => (true, 112usize),
        _ => return None,
    };

    let num_rva = read_u32_le(&opt, dd_off.checked_sub(4)?).unwrap_or(0) as usize;
    let get_dir = |idx: usize| -> Option<(u32, u32)> {
        if idx >= num_rva {
            return None;
        }
        let off = dd_off + idx * 8;
        let rva = read_u32_le(&opt, off)?;
        let size = read_u32_le(&opt, off + 4)?;
        (rva != 0 && size != 0).then_some((rva, size))
    };

    let mut sections = Vec::with_capacity(num_sections);
    for _ in 0..num_sections {
        let mut sh = [0u8; 40];
        r.read_exact(&mut sh).ok()?;
        sections.push(PeSection {
            vsize: read_u32_le(&sh, 8)?,
            vaddr: read_u32_le(&sh, 12)?,
            raw_size: read_u32_le(&sh, 16)?,
            raw_ptr: read_u32_le(&sh, 20)?,
        });
    }

    let mut dlls = BTreeSet::new();

    // Standard Import Directory (index 1, 20-byte descriptors, Name RVA at +12)
    if let Some((imp_rva, imp_size)) = get_dir(1) {
        if let Some(base_off) = rva_to_offset(&sections, imp_rva) {
            let count = (imp_size as usize / 20).min(512);
            for i in 0..count {
                if r.seek(SeekFrom::Start(base_off + (i * 20) as u64)).is_err() {
                    break;
                }
                let mut desc = [0u8; 20];
                if r.read_exact(&mut desc).is_err() {
                    break;
                }
                if desc.iter().all(|&b| b == 0) {
                    break;
                }
                if let Some(name_rva) = read_u32_le(&desc, 12).filter(|&v| v != 0) {
                    if let Some(name_off) = rva_to_offset(&sections, name_rva) {
                        if let Some(name) = read_c_string_from_reader(r, name_off, 128) {
                            dlls.insert(name.to_ascii_lowercase());
                        }
                    }
                }
            }
        }
    }

    // Delay Import Directory (index 13, 32-byte descriptors, szName RVA at +4)
    if let Some((delay_rva, delay_size)) = get_dir(13) {
        if let Some(base_off) = rva_to_offset(&sections, delay_rva) {
            let count = (delay_size as usize / 32).min(256);
            for i in 0..count {
                if r.seek(SeekFrom::Start(base_off + (i * 32) as u64)).is_err() {
                    break;
                }
                let mut desc = [0u8; 32];
                if r.read_exact(&mut desc).is_err() {
                    break;
                }
                if desc.iter().all(|&b| b == 0) {
                    break;
                }
                if let Some(name_rva) = read_u32_le(&desc, 4).filter(|&v| v != 0) {
                    if let Some(name_off) = rva_to_offset(&sections, name_rva) {
                        if let Some(name) = read_c_string_from_reader(r, name_off, 128) {
                            dlls.insert(name.to_ascii_lowercase());
                        }
                    }
                }
            }
        }
    }

    Some((is_64bit, dlls.into_iter().collect()))
}

#[cfg(test)]
pub fn parse_pe_imports(bytes: &[u8]) -> Option<(bool, Vec<String>)> {
    let mut cursor = Cursor::new(bytes);
    parse_pe_imports_reader(&mut cursor)
}

pub fn parse_pe_imports_file(path: &Path) -> Option<(bool, Vec<String>)> {
    let mut file = File::open(path).ok()?;
    parse_pe_imports_reader(&mut file)
}

fn classify_dll(name: &str, apis: &mut BTreeSet<String>, upscalers: &mut BTreeSet<String>) {
    let l = name.to_ascii_lowercase();
    match l.as_str() {
        "d3d12.dll" | "d3d12core.dll" => {
            apis.insert("DX12".into());
        }
        "d3d11.dll" => {
            apis.insert("DX11".into());
        }
        "d3d10.dll" | "d3d10_1.dll" | "d3d10core.dll" => {
            apis.insert("DX10".into());
        }
        "d3d9.dll" => {
            apis.insert("DX9".into());
        }
        "vulkan-1.dll" => {
            apis.insert("Vulkan".into());
        }
        "opengl32.dll" => {
            apis.insert("OpenGL".into());
        }
        "nvngx_dlss.dll" | "nvngx_dlssg.dll" => {
            upscalers.insert("DLSS".into());
        }
        "libxess.dll" => {
            upscalers.insert("XeSS".into());
        }
        "amd_fidelityfx_dx12.dll" | "ffx_fsr2_api_x64.dll" | "ffx_fsr3_dx12.dll" => {
            upscalers.insert("FSR".into());
        }
        _ => {}
    }
}

fn detect_anti_cheat_name(name: &str) -> Option<&'static str> {
    let l = name.to_ascii_lowercase();
    if l.contains("easyanticheat") || l == "eac.exe" || l == "eac_launcher.exe" {
        Some("Easy Anti-Cheat")
    } else if l.contains("battleye") || l.starts_with("beservice") || l == "beclient.dll" {
        Some("BattlEye")
    } else if l == "vgk.sys" || l == "vgc.exe" || l.contains("vanguard") {
        Some("Riot Vanguard")
    } else if l.contains("gameguard") || l == "npggnt.des" {
        Some("nProtect GameGuard")
    } else if l.starts_with("mhyprot") {
        Some("miHoYo Anti-Cheat")
    } else {
        None
    }
}

const SKIP_DIRS: &[&str] = &[
    "movies", "video", "videos", "audio", "sound", "sounds", "textures", "paks", "locales",
    "shaders", "shader_cache", "cache", "logs", "screenshots", "saves", "redist", "_commonredist",
];

fn should_skip_exe(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    [
        "unins",
        "setup",
        "redist",
        "vcredist",
        "dxsetup",
        "crashreport",
        "crashhandler",
        "bugreport",
        "unitycrashhandler",
        "ue4prereq",
        "ueprereq",
        "dotnet",
        "helper",
    ]
    .iter()
    .any(|bad| l.contains(bad))
}

pub fn sniff_crossover_dir(install_dir: &Path) -> SniffResult {
    let mut result = SniffResult::default();
    if !install_dir.is_dir() {
        return result;
    }
    let mut apis = BTreeSet::new();
    let mut upscalers = BTreeSet::new();
    let mut anti_cheats = BTreeSet::new();
    let mut exes: Vec<(u64, PathBuf)> = Vec::new();
    let mut any_64 = false;
    let mut any_32 = false;

    for entry in WalkDir::new(install_dir)
        .max_depth(3)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            if e.file_type().is_dir() {
                let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                return !SKIP_DIRS.contains(&name.as_str());
            }
            true
        })
        .flatten()
    {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy();
        if let Some(ac) = detect_anti_cheat_name(&name) {
            anti_cheats.insert(ac.to_owned());
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match ext.as_str() {
            "dll" => classify_dll(&name, &mut apis, &mut upscalers),
            "exe" => {
                if !should_skip_exe(&name) {
                    let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    exes.push((size, path.to_owned()));
                }
            }
            _ => {}
        }
    }

    // Prioritize largest executables (typically the primary game binary).
    exes.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, exe_path) in exes.into_iter().take(6) {
        if let Some((is_64, dlls)) = parse_pe_imports_file(&exe_path) {
            if is_64 {
                any_64 = true;
            } else {
                any_32 = true;
            }
            for dll in dlls {
                classify_dll(&dll, &mut apis, &mut upscalers);
                if let Some(ac) = detect_anti_cheat_name(&dll) {
                    anti_cheats.insert(ac.to_owned());
                }
            }
        }
    }

    // Order APIs from newest/most prominent to oldest
    for api in ["DX12", "DX11", "DX10", "DX9", "Vulkan", "OpenGL"] {
        if apis.contains(api) {
            result.graphics_apis.push(api.into());
        }
    }
    result.upscalers = upscalers.into_iter().collect();
    result.anti_cheats = anti_cheats.into_iter().collect();
    result.is_64bit = if any_64 {
        Some(true)
    } else if any_32 {
        Some(false)
    } else {
        None
    };
    result
}

fn parse_macho_slice_frameworks(bytes: &[u8], slice_off: usize, slice_len: usize) -> Vec<String> {
    let mut frameworks = BTreeSet::new();
    let Some(slice) = bytes.get(slice_off..slice_off.saturating_add(slice_len)) else {
        return vec![];
    };
    let Some(magic) = read_u32_le(slice, 0) else {
        return vec![];
    };
    let header_size = match magic {
        0xFEED_FACF => 32usize, // 64-bit little endian
        0xFEED_FACE => 28usize, // 32-bit little endian
        _ => return vec![],
    };
    let ncmds = read_u32_le(slice, 16).unwrap_or(0) as usize;
    let sizeofcmds = read_u32_le(slice, 20).unwrap_or(0) as usize;
    let mut off = header_size;
    let limit = header_size.saturating_add(sizeofcmds).min(slice.len());

    for _ in 0..ncmds.min(512) {
        if off + 8 > limit {
            break;
        }
        let cmd = read_u32_le(slice, off).unwrap_or(0);
        let cmdsize = read_u32_le(slice, off + 4).unwrap_or(0) as usize;
        if cmdsize < 8 || off + cmdsize > limit {
            break;
        }
        if cmd == LC_LOAD_DYLIB || cmd == LC_LOAD_WEAK_DYLIB {
            if let Some(str_off) = read_u32_le(slice, off + 8).map(|v| v as usize) {
                if str_off < cmdsize {
                    let tail = &slice[off + str_off..off + cmdsize];
                    let end = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
                    if let Ok(path) = std::str::from_utf8(&tail[..end]) {
                        if path.contains("Metal.framework") {
                            frameworks.insert("Metal".into());
                        } else if path.contains("OpenGL.framework") {
                            frameworks.insert("OpenGL".into());
                        }
                    }
                }
            }
        }
        off += cmdsize;
    }
    frameworks.into_iter().collect()
}

/// Pure-Rust Mach-O header parser supporting thin 32/64-bit and FAT universal binaries.
pub fn parse_macho_bytes(bytes: &[u8]) -> MachoInfo {
    let Some(magic_be) = read_u32_be(bytes, 0) else {
        return MachoInfo {
            arch: MachoArch::Unknown,
            frameworks: vec![],
        };
    };
    let Some(magic_le) = read_u32_le(bytes, 0) else {
        return MachoInfo {
            arch: MachoArch::Unknown,
            frameworks: vec![],
        };
    };

    // Thin Mach-O (little-endian on arm64/x86_64/i386 macOS)
    if magic_le == 0xFEED_FACF || magic_le == 0xFEED_FACE {
        let cputype = read_u32_le(bytes, 4).unwrap_or(0);
        let arch = match cputype {
            CPU_TYPE_ARM64 => MachoArch::Arm64,
            CPU_TYPE_X86_64 => MachoArch::X86_64,
            CPU_TYPE_X86 => MachoArch::I386,
            _ => MachoArch::Unknown,
        };
        let frameworks = parse_macho_slice_frameworks(bytes, 0, bytes.len());
        return MachoInfo { arch, frameworks };
    }

    // Universal FAT binary (big-endian magic: 0xCAFEBABE, or FAT64: 0xCAFEBABF)
    if magic_be == 0xCAFE_BABE || magic_be == 0xCAFE_BABF {
        let is_fat64 = magic_be == 0xCAFE_BABF;
        let nfat = read_u32_be(bytes, 4).unwrap_or(0) as usize;
        if nfat == 0 || nfat > 16 {
            return MachoInfo {
                arch: MachoArch::Unknown,
                frameworks: vec![],
            };
        }
        let mut has_arm64 = false;
        let mut has_x86_64 = false;
        let mut has_i386 = false;
        let mut preferred_slice: Option<(usize, usize)> = None;

        for i in 0..nfat {
            let entry_size = if is_fat64 { 32 } else { 20 };
            let off = 8 + i * entry_size;
            let Some(cputype) = read_u32_be(bytes, off) else {
                break;
            };
            let (slice_off, slice_len) = if is_fat64 {
                (
                    read_u64_be(bytes, off + 8).unwrap_or(0) as usize,
                    read_u64_be(bytes, off + 16).unwrap_or(0) as usize,
                )
            } else {
                (
                    read_u32_be(bytes, off + 8).unwrap_or(0) as usize,
                    read_u32_be(bytes, off + 12).unwrap_or(0) as usize,
                )
            };
            match cputype {
                CPU_TYPE_ARM64 => {
                    has_arm64 = true;
                    preferred_slice = Some((slice_off, slice_len));
                }
                CPU_TYPE_X86_64 => {
                    has_x86_64 = true;
                    if preferred_slice.is_none() {
                        preferred_slice = Some((slice_off, slice_len));
                    }
                }
                CPU_TYPE_X86 => {
                    has_i386 = true;
                }
                _ => {}
            }
        }

        let arch = if has_arm64 && has_x86_64 {
            MachoArch::Universal
        } else if has_arm64 {
            MachoArch::Arm64
        } else if has_x86_64 {
            MachoArch::X86_64
        } else if has_i386 {
            MachoArch::I386
        } else {
            MachoArch::Unknown
        };
        let frameworks = preferred_slice
            .map(|(off, len)| parse_macho_slice_frameworks(bytes, off, len))
            .unwrap_or_default();
        return MachoInfo { arch, frameworks };
    }

    MachoInfo {
        arch: MachoArch::Unknown,
        frameworks: vec![],
    }
}

fn read_macho_file(path: &Path) -> Option<MachoInfo> {
    let mut file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    let cap = meta.len().min(512 * 1024) as usize;
    let mut buf = vec![0u8; cap];
    let n = file.read(&mut buf).ok()?;
    buf.truncate(n);
    let mut info = parse_macho_bytes(&buf);

    // If FAT binary slice starts beyond the 512 KB header prefix, read slice header directly.
    if info.frameworks.is_empty() && buf.len() >= 8 {
        if let Some(magic_be) = read_u32_be(&buf, 0) {
            if magic_be == 0xCAFE_BABE {
                let nfat = read_u32_be(&buf, 4).unwrap_or(0) as usize;
                let mut best_off = None;
                for i in 0..nfat.min(16) {
                    let off = 8 + i * 20;
                    if let (Some(ct), Some(so)) = (read_u32_be(&buf, off), read_u32_be(&buf, off + 8)) {
                        if ct == CPU_TYPE_ARM64 {
                            best_off = Some(so as u64);
                            break;
                        }
                        if ct == CPU_TYPE_X86_64 && best_off.is_none() {
                            best_off = Some(so as u64);
                        }
                    }
                }
                if let Some(slice_off) = best_off {
                    if file.seek(SeekFrom::Start(slice_off)).is_ok() {
                        let mut slice_buf = vec![0u8; 64 * 1024];
                        if let Ok(sn) = file.read(&mut slice_buf) {
                            slice_buf.truncate(sn);
                            info.frameworks = parse_macho_slice_frameworks(&slice_buf, 0, sn);
                        }
                    }
                }
            }
        }
    }

    // Optional lightweight otool -L fallback if load commands didn't reveal Metal/OpenGL.
    if info.frameworks.is_empty() && info.arch != MachoArch::Unknown {
        if let Ok(out) = Command::new("/usr/bin/otool").args(["-L"]).arg(path).output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                if text.contains("Metal.framework") {
                    info.frameworks.push("Metal".into());
                }
                if text.contains("OpenGL.framework") {
                    info.frameworks.push("OpenGL".into());
                }
            }
        }
    }
    Some(info)
}

fn find_macos_executable(app_path: Option<&Path>, install_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(bundle) = app_path {
        if bundle.extension().is_some_and(|e| e == "app") && bundle.is_dir() {
            if let Ok(info) = plist::Value::from_file(bundle.join("Contents/Info.plist")) {
                if let Some(exec) = info
                    .as_dictionary()
                    .and_then(|d| d.get("CFBundleExecutable"))
                    .and_then(|v| v.as_string())
                    .filter(|s| !s.is_empty() && !s.contains('/'))
                {
                    let candidate = bundle.join("Contents/MacOS").join(exec);
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        } else if bundle.is_file() {
            return Some(bundle.to_owned());
        }
    }
    if let Some(dir) = install_dir.filter(|d| d.is_dir()) {
        for entry in WalkDir::new(dir).max_depth(2).into_iter().flatten() {
            let p = entry.path();
            if p.extension().is_some_and(|e| e == "app") && p.is_dir() {
                if let Some(exec) = find_macos_executable(Some(p), None) {
                    return Some(exec);
                }
            }
        }
    }
    None
}

pub fn sniff_macos_app(app_path: Option<&Path>, install_dir: Option<&Path>) -> SniffResult {
    let mut result = SniffResult::default();
    let Some(exec) = find_macos_executable(app_path, install_dir) else {
        return result;
    };
    let Some(info) = read_macho_file(&exec) else {
        return result;
    };
    result.arch = info.arch.as_str().map(String::from);
    result.frameworks = info.frameworks;
    result.is_64bit = match info.arch {
        MachoArch::Arm64 | MachoArch::Universal | MachoArch::X86_64 => Some(true),
        MachoArch::I386 => Some(false),
        MachoArch::Unknown => None,
    };
    result
}

pub fn emulator_scale_advice(platform: &str, gpu_tier: &str) -> (String, String) {
    let high = matches!(gpu_tier, "pro" | "max" | "ultra");
    match platform.to_ascii_lowercase().as_str() {
        "switch" => (
            if high {
                "1x–2x (1080p–4K)".into()
            } else {
                "1x (Docked 1080p / Handheld 720p)".into()
            },
            "Metal / MoltenVK".into(),
        ),
        "ps2" | "gamecube" | "wii" => (
            if high {
                "3x–4x (1080p–1440p)".into()
            } else {
                "2x–3x (720p–1080p)".into()
            },
            "Metal".into(),
        ),
        "psp" => (
            if high {
                "4x–5x (1080p–1440p)".into()
            } else {
                "3x (720p–1080p)".into()
            },
            "Vulkan / MoltenVK".into(),
        ),
        "ps1" | "n64" | "nds" => (
            if high {
                "4x (1080p)".into()
            } else {
                "2x–3x (720p)".into()
            },
            "Metal / Vulkan".into(),
        ),
        _ => ("Native (Integer Scaling)".into(), "Metal".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_thin_macho(cputype: u32, dylib: Option<&str>) -> Vec<u8> {
        let mut buf = vec![0u8; 32];
        buf[0..4].copy_from_slice(&0xFEED_FACFu32.to_le_bytes());
        buf[4..8].copy_from_slice(&cputype.to_le_bytes());
        if let Some(lib) = dylib {
            let mut cmd_bytes = vec![0u8; 24];
            cmd_bytes.extend_from_slice(lib.as_bytes());
            cmd_bytes.push(0);
            while cmd_bytes.len() % 4 != 0 {
                cmd_bytes.push(0);
            }
            let cmdsize = cmd_bytes.len() as u32;
            cmd_bytes[0..4].copy_from_slice(&LC_LOAD_DYLIB.to_le_bytes());
            cmd_bytes[4..8].copy_from_slice(&cmdsize.to_le_bytes());
            cmd_bytes[8..12].copy_from_slice(&24u32.to_le_bytes());
            buf[16..20].copy_from_slice(&1u32.to_le_bytes());
            buf[20..24].copy_from_slice(&cmdsize.to_le_bytes());
            buf.extend_from_slice(&cmd_bytes);
        }
        buf
    }

    #[test]
    fn parses_macho_thin_and_universal_and_invalid() {
        let arm = parse_macho_bytes(&build_thin_macho(
            CPU_TYPE_ARM64,
            Some("/System/Library/Frameworks/Metal.framework/Metal"),
        ));
        assert_eq!(arm.arch, MachoArch::Arm64);
        assert_eq!(arm.frameworks, vec!["Metal"]);

        let x64 = parse_macho_bytes(&build_thin_macho(
            CPU_TYPE_X86_64,
            Some("/System/Library/Frameworks/OpenGL.framework/OpenGL"),
        ));
        assert_eq!(x64.arch, MachoArch::X86_64);
        assert_eq!(x64.frameworks, vec!["OpenGL"]);

        let i386 = parse_macho_bytes(&build_thin_macho(CPU_TYPE_X86, None));
        assert_eq!(i386.arch, MachoArch::I386);

        // Build Universal FAT binary containing arm64 + x86_64 slices
        let slice_arm = build_thin_macho(
            CPU_TYPE_ARM64,
            Some("/System/Library/Frameworks/Metal.framework/Metal"),
        );
        let slice_x64 = build_thin_macho(CPU_TYPE_X86_64, None);
        let mut fat = vec![0u8; 8 + 2 * 20];
        fat[0..4].copy_from_slice(&0xCAFE_BABEu32.to_be_bytes());
        fat[4..8].copy_from_slice(&2u32.to_be_bytes());
        let off1 = fat.len() as u32;
        fat[8..12].copy_from_slice(&CPU_TYPE_X86_64.to_be_bytes());
        fat[16..20].copy_from_slice(&off1.to_be_bytes());
        fat[20..24].copy_from_slice(&(slice_x64.len() as u32).to_be_bytes());
        fat.extend_from_slice(&slice_x64);
        let off2 = fat.len() as u32;
        fat[28..32].copy_from_slice(&CPU_TYPE_ARM64.to_be_bytes());
        fat[36..40].copy_from_slice(&off2.to_be_bytes());
        fat[40..44].copy_from_slice(&(slice_arm.len() as u32).to_be_bytes());
        fat.extend_from_slice(&slice_arm);

        let univ = parse_macho_bytes(&fat);
        assert_eq!(univ.arch, MachoArch::Universal);
        assert_eq!(univ.frameworks, vec!["Metal"]);

        assert_eq!(parse_macho_bytes(b"not a binary").arch, MachoArch::Unknown);
        assert_eq!(parse_macho_bytes(b"").arch, MachoArch::Unknown);
    }

    fn build_minimal_pe(is_64bit: bool, dll_names: &[&str]) -> Vec<u8> {
        let mut pe = vec![0u8; 0x600];
        pe[0..2].copy_from_slice(b"MZ");
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        // PE\0\0 header at 0x80
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x86..0x88].copy_from_slice(&1u16.to_le_bytes()); // 1 section
        let opt_size: u16 = if is_64bit { 240 } else { 224 };
        pe[0x94..0x96].copy_from_slice(&opt_size.to_le_bytes());
        let opt_off = 0x98usize;
        let magic: u16 = if is_64bit { 0x020B } else { 0x010B };
        pe[opt_off..opt_off + 2].copy_from_slice(&magic.to_le_bytes());
        let dd_off = opt_off + if is_64bit { 112 } else { 96 };
        pe[dd_off - 4..dd_off].copy_from_slice(&16u32.to_le_bytes()); // NumberOfRvaAndSizes
        // Import directory (index 1) at RVA 0x1000
        pe[dd_off + 8..dd_off + 12].copy_from_slice(&0x1000u32.to_le_bytes());
        let imp_size = ((dll_names.len() + 1) * 20) as u32;
        pe[dd_off + 12..dd_off + 16].copy_from_slice(&imp_size.to_le_bytes());
        // Section header immediately after optional header
        let sh_off = opt_off + opt_size as usize;
        pe[sh_off + 8..sh_off + 12].copy_from_slice(&0x400u32.to_le_bytes()); // vsize
        pe[sh_off + 12..sh_off + 16].copy_from_slice(&0x1000u32.to_le_bytes()); // vaddr
        pe[sh_off + 16..sh_off + 20].copy_from_slice(&0x400u32.to_le_bytes()); // raw_size
        pe[sh_off + 20..sh_off + 24].copy_from_slice(&0x200u32.to_le_bytes()); // raw_ptr
        // Write import descriptors at 0x200 and strings at 0x300
        let mut str_cursor = 0x300usize;
        for (i, dll) in dll_names.iter().enumerate() {
            let desc_off = 0x200 + i * 20;
            let name_rva = 0x1000u32 + (str_cursor - 0x200) as u32;
            pe[desc_off + 12..desc_off + 16].copy_from_slice(&name_rva.to_le_bytes());
            pe[str_cursor..str_cursor + dll.len()].copy_from_slice(dll.as_bytes());
            pe[str_cursor + dll.len()] = 0;
            str_cursor += dll.len() + 1;
        }
        pe
    }

    #[test]
    fn parses_pe32_and_pe32_plus_imports() {
        let pe64 = build_minimal_pe(true, &["d3d12.dll", "nvngx_dlss.dll"]);
        let (is64, dlls) = parse_pe_imports(&pe64).unwrap();
        assert!(is64);
        assert_eq!(dlls, vec!["d3d12.dll", "nvngx_dlss.dll"]);

        let pe32 = build_minimal_pe(false, &["d3d11.dll"]);
        let (is64_2, dlls2) = parse_pe_imports(&pe32).unwrap();
        assert!(!is64_2);
        assert_eq!(dlls2, vec!["d3d11.dll"]);

        assert!(parse_pe_imports(b"MZshort").is_none());
        assert!(parse_pe_imports(b"junk").is_none());
    }

    #[test]
    fn sniffs_crossover_dir_for_api_upscaler_and_anticheat() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        fs::create_dir_all(dir.join("EasyAntiCheat")).unwrap();
        fs::write(dir.join("BEService_x64.exe"), b"").unwrap();
        fs::write(dir.join("vgk.sys"), b"").unwrap();
        fs::write(dir.join("d3d12.dll"), b"").unwrap();
        fs::write(dir.join("nvngx_dlss.dll"), b"").unwrap();
        let game_pe = build_minimal_pe(true, &["d3d11.dll"]);
        fs::write(dir.join("Game.exe"), &game_pe).unwrap();

        let res = sniff_crossover_dir(dir);
        assert_eq!(res.graphics_apis, vec!["DX12", "DX11"]);
        assert_eq!(res.upscalers, vec!["DLSS"]);
        assert_eq!(
            res.anti_cheats,
            vec!["BattlEye", "Easy Anti-Cheat", "Riot Vanguard"]
        );
        assert_eq!(res.is_64bit, Some(true));
    }
}
