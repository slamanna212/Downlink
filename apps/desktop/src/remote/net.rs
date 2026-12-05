//! This machine's LAN address and name, for the pairing screen.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};

/// The address other devices on the network reach this machine at: the local end of the route
/// the OS would use for outside traffic. `connect` on a UDP socket sends nothing; it only picks the
/// interface. Returns `None` when there is no route (no network).
pub fn lan_ip() -> Option<IpAddr> {
    let probe = |target: &str| -> Option<IpAddr> {
        let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        s.connect(target).ok()?;
        let ip = s.local_addr().ok()?.ip();
        (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
    };
    // A public address first (the default route), then a private one (networks with no internet).
    probe("192.0.2.1:9").or_else(|| probe("10.255.255.255:9"))
}

/// The computer's name as the user knows it ("Living room PC"). Best effort.
pub fn host_name() -> String {
    #[cfg(target_os = "windows")]
    let name = std::env::var("COMPUTERNAME").ok();
    #[cfg(target_os = "macos")]
    let name = std::process::Command::new("scutil")
        .args(["--get", "ComputerName"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok());
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let name = std::fs::read_to_string("/etc/hostname")
        .ok()
        .or_else(|| std::env::var("HOSTNAME").ok());
    name.map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Downlink".to_owned())
}
