use crate::storage;
use qrcode::QrCode;
use regex::Regex;
use std::{
    fs,
    net::UdpSocket,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Stdio,
    sync::LazyLock,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, Command},
};

static TRY_CF_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"https://[a-z0-9-]+\.trycloudflare\.com").unwrap());

pub fn detect_lan_ip() -> Option<String> {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("1.1.1.1:80").is_ok() {
            if let Ok(local) = sock.local_addr() {
                let ip = local.ip();
                if !ip.is_loopback() && ip.is_ipv4() {
                    return Some(ip.to_string());
                }
            }
        }
    }
    for iface in ["en0", "en1"] {
        if let Ok(out) = std::process::Command::new("/usr/sbin/ipconfig")
            .args(["getifaddr", iface])
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_owned();
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
    }
    None
}

pub fn detect_tailscale_host() -> Option<String> {
    let bin = [
        "/opt/homebrew/bin/tailscale",
        "/usr/local/bin/tailscale",
        "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
    ]
    .into_iter()
    .find(|p| Path::new(p).is_file())?;
    let out = std::process::Command::new(bin)
        .args(["status", "--json"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    if json["BackendState"].as_str() != Some("Running") {
        return None;
    }
    let dns = json["Self"]["DNSName"]
        .as_str()
        .map(|s| s.trim_end_matches('.').to_owned())
        .filter(|s| !s.is_empty());
    if dns.is_some() {
        return dns;
    }
    json["Self"]["TailscaleIPs"]
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(|v| v.as_str())
        .map(String::from)
}

fn app_cloudflared_path() -> PathBuf {
    storage::root().join("bin/cloudflared")
}

pub fn find_cloudflared() -> Option<PathBuf> {
    let candidates = [
        app_cloudflared_path(),
        PathBuf::from("/opt/homebrew/bin/cloudflared"),
        PathBuf::from("/usr/local/bin/cloudflared"),
    ];
    candidates.into_iter().find(|p| {
        p.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
}

pub async fn install_cloudflared() -> Result<PathBuf, String> {
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "amd64"
    };
    let url = format!(
        "https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-darwin-{arch}.tgz"
    );
    let dest_dir = storage::root().join("bin");
    fs::create_dir_all(&dest_dir).map_err(|e| format!("Could not create bin folder: {e}"))?;
    let tgz_path = dest_dir.join("cloudflared.tgz");

    let client = reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(90))
        .user_agent("Atrium")
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Failed downloading cloudflared: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "Cloudflare download returned HTTP {}",
            resp.status().as_u16()
        ));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Download interrupted: {e}"))?;
    tokio::fs::write(&tgz_path, &bytes)
        .await
        .map_err(|e| format!("Failed saving archive: {e}"))?;

    let status = Command::new("/usr/bin/tar")
        .args(["-xzf"])
        .arg(&tgz_path)
        .arg("-C")
        .arg(&dest_dir)
        .status()
        .await
        .map_err(|e| format!("Failed extracting cloudflared: {e}"))?;
    let _ = tokio::fs::remove_file(&tgz_path).await;
    if !status.success() {
        return Err("Failed extracting cloudflared archive.".into());
    }
    let bin = app_cloudflared_path();
    let mut perms = fs::metadata(&bin)
        .map_err(|_| "Extracted cloudflared binary not found.".to_owned())?
        .permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&bin, perms).map_err(|e| e.to_string())?;
    Ok(bin)
}

pub fn extract_tunnel_url(line: &str) -> Option<String> {
    TRY_CF_RE.find(line).map(|m| m.as_str().to_owned())
}

pub async fn start_quick_tunnel(port: u16) -> Result<(Child, String), String> {
    let bin = find_cloudflared()
        .ok_or("cloudflared is not installed. Click Install cloudflared (Free) to enable remote sharing.")?;
    let mut child = Command::new(bin)
        .args([
            "tunnel",
            "--no-autoupdate",
            "--url",
            &format!("http://127.0.0.1:{port}"),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Failed starting cloudflared: {e}"))?;

    let stderr = child
        .stderr
        .take()
        .ok_or("Could not read cloudflared output.")?;
    let mut lines = BufReader::new(stderr).lines();

    let wait_res = tokio::time::timeout(Duration::from_secs(20), async {
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(url) = extract_tunnel_url(&line) {
                return Ok::<String, String>(url);
            }
        }
        Err("cloudflared exited before returning a public URL.".into())
    })
    .await;

    match wait_res {
        Ok(Ok(url)) => {
            // Drain stderr quietly in the background so the pipe never fills up.
            tokio::spawn(async move {
                while let Ok(Some(_)) = lines.next_line().await {}
            });
            Ok((child, url))
        }
        Ok(Err(e)) => {
            let _ = child.kill().await;
            Err(e)
        }
        Err(_) => {
            let _ = child.kill().await;
            Err("Timed out waiting for Cloudflare Quick Tunnel URL.".into())
        }
    }
}

pub fn qr_svg_path(data: &str) -> (u32, String) {
    let Ok(code) = QrCode::new(data.as_bytes()) else {
        return (0, String::new());
    };
    let quiet = 2usize;
    let width = code.width();
    let total = (width + quiet * 2) as u32;
    let mut d = String::new();
    for y in 0..width {
        for x in 0..width {
            if code[(x, y)] == qrcode::Color::Dark {
                d.push_str(&format!("M{},{}h1v1h-1z", x + quiet, y + quiet));
            }
        }
    }
    (total, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_trycloudflare_url_and_builds_qr() {
        let log = "2026-12-26T06:00:00Z INF |  https://gentle-cinema-share.trycloudflare.com  |";
        assert_eq!(
            extract_tunnel_url(log).as_deref(),
            Some("https://gentle-cinema-share.trycloudflare.com")
        );
        let (size, path) = qr_svg_path("http://192.168.1.50:48080/w/abc");
        assert!(size > 20);
        assert!(path.starts_with('M'));
    }
}
