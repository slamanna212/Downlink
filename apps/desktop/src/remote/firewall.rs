//! Letting phones through the system firewall.
//!
//! - Windows: an inbound allow rule for Downlink.exe on Private and Domain networks, added once with
//!   a UAC prompt (the app itself runs without admin rights). Any block rule Windows created when its
//!   own "allow access" prompt was dismissed is removed at the same time.
//! - macOS: the application firewall is off by default; when it is on and blocks Downlink, the fix
//!   runs `socketfilterfw` through the standard administrator prompt.
//! - Linux: ufw or firewalld, when active, get the port opened through `pkexec`. Anything else is
//!   left alone and the exact command is shown.

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FirewallStatus {
    /// `windows` | `macos` | `ufw` | `firewalld` | `none`
    pub kind: &'static str,
    /// `ok`: phones can connect. `blocked`: a rule is missing or blocks Downlink. `unknown`: a
    /// firewall is on but its rules cannot be read without admin rights.
    pub state: &'static str,
    /// The fix button works on this system.
    pub can_fix: bool,
    /// The command a user can run by hand, when there is one.
    pub command: Option<String>,
    /// Windows: the current network is marked Public, where the rule does not apply.
    pub public_network: bool,
}

impl FirewallStatus {
    fn none() -> Self {
        Self {
            kind: "none",
            state: "ok",
            can_fix: false,
            command: None,
            public_network: false,
        }
    }
}

#[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
fn exe_path() -> String {
    std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_default()
}

#[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
fn run(program: &str, args: &[&str]) -> Option<(bool, String)> {
    let mut cmd = std::process::Command::new(program);
    cmd.args(args);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashes up.
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    let text =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    Some((out.status.success(), text))
}

/// PowerShell single-quoted string literal.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// `-EncodedCommand` takes base64 of the UTF-16LE script, which sidesteps every quoting problem.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn ps_encode(script: &str) -> String {
    use base64::Engine;
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn windows_fix_script(exe: &str) -> String {
    let p = ps_quote(exe);
    format!(
        "$ErrorActionPreference = 'Stop'\n\
         Get-NetFirewallApplicationFilter -Program {p} -ErrorAction SilentlyContinue | Get-NetFirewallRule -ErrorAction SilentlyContinue | Where-Object {{ $_.Direction -eq 'Inbound' -and $_.Action -eq 'Block' }} | Remove-NetFirewallRule\n\
         Get-NetFirewallRule -DisplayName 'Downlink Remote' -ErrorAction SilentlyContinue | Remove-NetFirewallRule\n\
         New-NetFirewallRule -DisplayName 'Downlink Remote' -Description 'Lets the Downlink phone remote connect on private networks.' -Direction Inbound -Program {p} -Protocol TCP -Action Allow -Profile Private,Domain | Out-Null\n"
    )
}

#[cfg(target_os = "windows")]
fn status_blocking(_port: u16) -> FirewallStatus {
    let p = ps_quote(&exe_path());
    let script = format!(
        "$r = @(Get-NetFirewallApplicationFilter -Program {p} -ErrorAction SilentlyContinue | Get-NetFirewallRule -ErrorAction SilentlyContinue | Where-Object {{ $_.Direction -eq 'Inbound' -and $_.Enabled -eq 'True' }})\n\
         $allow = @($r | Where-Object {{ $_.Action -eq 'Allow' }}).Count\n\
         $block = @($r | Where-Object {{ $_.Action -eq 'Block' }}).Count\n\
         $on = @(Get-NetFirewallProfile -ErrorAction SilentlyContinue | Where-Object {{ $_.Enabled }}).Count\n\
         $pub = @(Get-NetConnectionProfile -ErrorAction SilentlyContinue | Where-Object {{ $_.NetworkCategory -eq 'Public' }}).Count\n\
         \"$allow $block $on $pub\""
    );
    let enc = ps_encode(&script);
    let out = run(
        "powershell.exe",
        &["-NoProfile", "-NonInteractive", "-EncodedCommand", &enc],
    );
    let nums: Vec<u32> = out
        .map(|(_, t)| {
            t.split_whitespace()
                .filter_map(|n| n.parse().ok())
                .collect()
        })
        .unwrap_or_default();
    let [allow, block, on, public] = nums[..] else {
        return FirewallStatus {
            kind: "windows",
            state: "unknown",
            can_fix: true,
            command: None,
            public_network: false,
        };
    };
    let ok = on == 0 || (allow > 0 && block == 0);
    FirewallStatus {
        kind: "windows",
        state: if ok { "ok" } else { "blocked" },
        can_fix: true,
        command: None,
        public_network: on > 0 && public > 0,
    }
}

#[cfg(target_os = "windows")]
fn fix_blocking(_port: u16) -> Result<(), String> {
    let inner = ps_encode(&windows_fix_script(&exe_path()));
    // The outer, unelevated PowerShell asks for elevation and waits for the inner one.
    let outer = format!(
        "$p = Start-Process powershell.exe -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile','-NonInteractive','-EncodedCommand','{inner}'\nexit $p.ExitCode"
    );
    let enc = ps_encode(&outer);
    match run(
        "powershell.exe",
        &["-NoProfile", "-NonInteractive", "-EncodedCommand", &enc],
    ) {
        Some((true, _)) => Ok(()),
        _ => Err("Windows did not allow the change.".into()),
    }
}

#[cfg(target_os = "macos")]
const SOCKETFILTERFW: &str = "/usr/libexec/ApplicationFirewall/socketfilterfw";

#[cfg(target_os = "macos")]
fn status_blocking(_port: u16) -> FirewallStatus {
    let exe = exe_path();
    let command = Some(format!(
        "sudo {SOCKETFILTERFW} --add \"{exe}\" && sudo {SOCKETFILTERFW} --unblockapp \"{exe}\""
    ));
    let Some((_, global)) = run(SOCKETFILTERFW, &["--getglobalstate"]) else {
        return FirewallStatus::none();
    };
    // "Firewall is disabled. (State = 0)" / "Firewall is enabled. (State = 1)" / "… (State = 2)" (block all).
    if global.contains("State = 0") || global.contains("disabled") {
        return FirewallStatus {
            kind: "macos",
            ..FirewallStatus::none()
        };
    }
    let block_all = global.contains("State = 2")
        || run(SOCKETFILTERFW, &["--getblockall"]).is_some_and(|(_, t)| t.contains("ENABLED"));
    let app = run(SOCKETFILTERFW, &["--getappblocked", &exe]).map(|(_, t)| t);
    let blocked = block_all || app.as_deref().is_some_and(|t| t.contains("blocked"));
    let permitted = app.as_deref().is_some_and(|t| t.contains("permitted"));
    FirewallStatus {
        kind: "macos",
        state: if blocked {
            "blocked"
        } else if permitted {
            "ok"
        } else {
            // Not listed yet: macOS asks the first time a phone connects.
            "unknown"
        },
        can_fix: !block_all,
        command,
        public_network: false,
    }
}

#[cfg(target_os = "macos")]
fn fix_blocking(_port: u16) -> Result<(), String> {
    // Shell-quote the path, then escape the whole command once for the AppleScript string.
    let exe = exe_path().replace('\'', "'\\''");
    let shell = format!("{SOCKETFILTERFW} --add '{exe}' ; {SOCKETFILTERFW} --unblockapp '{exe}'");
    let script = format!(
        "do shell script \"{}\" with administrator privileges",
        shell.replace('\\', "\\\\").replace('"', "\\\"")
    );
    match run("osascript", &["-e", &script]) {
        Some((true, _)) => Ok(()),
        _ => Err("macOS did not allow the change.".into()),
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn linux_firewall() -> Option<&'static str> {
    let active = |unit: &str| {
        std::process::Command::new("systemctl")
            .args(["is-active", "--quiet", unit])
            .status()
            .is_ok_and(|s| s.success())
    };
    if active("firewalld") {
        return Some("firewalld");
    }
    let ufw_enabled = std::fs::read_to_string("/etc/ufw/ufw.conf").is_ok_and(|c| {
        c.lines()
            .any(|l| l.trim().eq_ignore_ascii_case("ENABLED=yes"))
    });
    (ufw_enabled && active("ufw")).then_some("ufw")
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn linux_command(kind: &str, port: u16) -> String {
    match kind {
        "firewalld" => format!(
            "sudo firewall-cmd --permanent --add-port={port}/tcp && sudo firewall-cmd --reload"
        ),
        _ => format!("sudo ufw allow {port}/tcp"),
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn has_pkexec() -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|d| d.join("pkexec").is_file()))
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn status_blocking(port: u16) -> FirewallStatus {
    let Some(kind) = linux_firewall() else {
        return FirewallStatus::none();
    };
    let state = if kind == "firewalld" {
        // Reading the runtime config is allowed without admin rights on most setups.
        match std::process::Command::new("firewall-cmd")
            .arg(format!("--query-port={port}/tcp"))
            .output()
        {
            Ok(o) if String::from_utf8_lossy(&o.stdout).trim() == "yes" => "ok",
            Ok(o) if String::from_utf8_lossy(&o.stdout).trim() == "no" => "blocked",
            _ => "unknown",
        }
    } else {
        // `ufw status` needs root: the rules cannot be read from here.
        "unknown"
    };
    FirewallStatus {
        kind,
        state,
        can_fix: has_pkexec(),
        command: Some(linux_command(kind, port)),
        public_network: false,
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn fix_blocking(port: u16) -> Result<(), String> {
    let Some(kind) = linux_firewall() else {
        return Ok(());
    };
    let port_arg = format!("{port}/tcp");
    let ok = match kind {
        "firewalld" => std::process::Command::new("pkexec")
            .args([
                "sh",
                "-c",
                &format!("firewall-cmd --permanent --add-port={port_arg} && firewall-cmd --reload"),
            ])
            .status(),
        _ => std::process::Command::new("pkexec")
            .args(["ufw", "allow", &port_arg])
            .status(),
    }
    .is_ok_and(|s| s.success());
    if ok {
        Ok(())
    } else {
        Err("The firewall was not changed.".into())
    }
}

/// The firewall's view of the remote's port. Runs system tools: call off the async runtime.
pub async fn status(port: u16) -> FirewallStatus {
    tokio::task::spawn_blocking(move || status_blocking(port))
        .await
        .unwrap_or_else(|_| FirewallStatus::none())
}

/// Open the firewall for the remote. Shows the system's admin prompt.
pub async fn fix(port: u16) -> Result<(), String> {
    tokio::task::spawn_blocking(move || fix_blocking(port))
        .await
        .map_err(|_| "The firewall was not changed.".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_powershell_strings() {
        assert_eq!(
            ps_quote(r"C:\Users\O'Brien\Downlink.exe"),
            r"'C:\Users\O''Brien\Downlink.exe'"
        );
    }

    #[test]
    fn encodes_utf16_base64() {
        // "hi" → 68 00 69 00
        assert_eq!(ps_encode("hi"), "aABpAA==");
    }

    #[test]
    fn windows_rule_is_private_and_program_scoped() {
        let s = windows_fix_script(r"C:\Program Files\Downlink\Downlink.exe");
        assert!(s.contains("-Profile Private,Domain"));
        assert!(s.contains(r"-Program 'C:\Program Files\Downlink\Downlink.exe'"));
        assert!(!s.contains("Public"));
    }
}
