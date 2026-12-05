//! Pairing codes, device tokens and the guards in front of them. Pure, so it is unit tested.
//!
//! A phone pairs by typing the 4-digit code shown in Settings → Remote. A right code issues a long
//! random token (a cookie on the phone). Only the token's SHA-256 is kept, in the OS keychain
//! (CLAUDE rule 7). Wrong guesses lock the guessing address out for a while, and enough wrong
//! guesses replace the code, so the code cannot be walked.

use std::collections::HashMap;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

/// Wrong codes from one address before it is locked out.
pub const MAX_FAILS_PER_IP: u32 = 5;
/// How long a locked-out address waits.
pub const IP_LOCKOUT: Duration = Duration::from_secs(60);
/// Wrong codes (from anywhere) before the code is replaced.
pub const MAX_FAILS_PER_CODE: u32 = 20;
/// Bytes of randomness in a device token (hex-encoded in the cookie).
pub const TOKEN_BYTES: usize = 32;

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    // getrandom only fails on platforms without an entropy source; a zero buffer would still be a
    // valid (if weak) value, so fall back to the time to never hand out a constant.
    if getrandom::fill(&mut b).is_err() {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default()
            .to_le_bytes();
        for (i, x) in b.iter_mut().enumerate() {
            *x = t[i % t.len()];
        }
    }
    b
}

/// A fresh 4-digit code, "0000".."9999".
pub fn new_code() -> String {
    // 2^32 is not a multiple of 10 000: draw again in the biased tail.
    loop {
        let n = u32::from_le_bytes(random_bytes::<4>());
        if n < u32::MAX - (u32::MAX % 10_000) {
            return format!("{:04}", n % 10_000);
        }
    }
}

/// A new device token (hex).
pub fn new_token() -> String {
    hex::encode(random_bytes::<TOKEN_BYTES>())
}

/// A short random id for a device (hex).
pub fn new_device_id() -> String {
    hex::encode(random_bytes::<8>())
}

/// What is stored for a token: its SHA-256 (hex). The token itself is never stored.
pub fn token_hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

#[derive(Debug, PartialEq, Eq)]
pub enum Attempt {
    Paired,
    Wrong,
    /// Locked out; try again after this many seconds.
    Locked(u64),
}

/// The current code and the wrong-guess bookkeeping.
pub struct Pairing {
    code: String,
    fails_on_code: u32,
    per_ip: HashMap<IpAddr, (u32, Instant)>,
}

impl Default for Pairing {
    fn default() -> Self {
        Self::new()
    }
}

impl Pairing {
    pub fn new() -> Self {
        Self::with_code(new_code())
    }

    pub fn with_code(code: String) -> Self {
        Self {
            code,
            fails_on_code: 0,
            per_ip: HashMap::new(),
        }
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    /// Replace the code (Settings "New code", after a pairing, after too many wrong guesses).
    pub fn rotate(&mut self) {
        self.code = new_code();
        self.fails_on_code = 0;
    }

    /// Check a guess from `ip`. A right guess rotates the code so it works once. Returns whether the
    /// code was replaced as a side effect of too many wrong guesses (the UI shows the new one).
    pub fn attempt(&mut self, ip: IpAddr, guess: &str, now: Instant) -> (Attempt, bool) {
        self.per_ip
            .retain(|_, (_, since)| now.duration_since(*since) < IP_LOCKOUT);
        if let Some((fails, since)) = self.per_ip.get(&ip)
            && *fails >= MAX_FAILS_PER_IP
        {
            let left = IP_LOCKOUT.saturating_sub(now.duration_since(*since));
            return (Attempt::Locked(left.as_secs().max(1)), false);
        }
        let guess = guess.trim();
        if guess.len() == self.code.len()
            && constant_time_eq(guess.as_bytes(), self.code.as_bytes())
        {
            self.per_ip.remove(&ip);
            self.rotate();
            return (Attempt::Paired, true);
        }
        let entry = self.per_ip.entry(ip).or_insert((0, now));
        entry.0 += 1;
        entry.1 = now;
        self.fails_on_code += 1;
        let rotated = self.fails_on_code >= MAX_FAILS_PER_CODE;
        if rotated {
            self.rotate();
        }
        (Attempt::Wrong, rotated)
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// "iPhone · Safari", "Pixel · Chrome", "Android · Firefox": a name for the paired phones list,
/// from the User-Agent. Never more than the device family and browser.
pub fn device_name(user_agent: &str) -> String {
    let ua = user_agent;
    let device = if ua.contains("iPhone") {
        "iPhone"
    } else if ua.contains("iPad") || (ua.contains("Macintosh") && ua.contains("Mobile")) {
        "iPad"
    } else if ua.contains("Pixel") {
        "Pixel"
    } else if ua.contains("SM-") || ua.contains("Samsung") {
        "Galaxy"
    } else if ua.contains("Android") {
        "Android"
    } else if ua.contains("Windows") {
        "Windows"
    } else if ua.contains("Macintosh") {
        "Mac"
    } else if ua.contains("Linux") {
        "Linux"
    } else {
        "Phone"
    };
    let browser = if ua.contains("SamsungBrowser") {
        "Samsung Internet"
    } else if ua.contains("Firefox") || ua.contains("FxiOS") {
        "Firefox"
    } else if ua.contains("EdgA") || ua.contains("EdgiOS") || ua.contains("Edg/") {
        "Edge"
    } else if ua.contains("CriOS") || ua.contains("Chrome") {
        "Chrome"
    } else if ua.contains("Safari") {
        "Safari"
    } else {
        "Browser"
    };
    format!("{device} · {browser}")
}

/// The `Host` header must name an IP address (or localhost). Phones reach the remote by IP; a
/// hostname means a page on some other site that rebound its DNS to this machine, which must not
/// get to guess codes.
pub fn host_allowed(host: &str) -> bool {
    let name = if let Some(rest) = host.strip_prefix('[') {
        // [v6]:port
        match rest.split_once(']') {
            Some((v6, _)) => return v6.parse::<std::net::Ipv6Addr>().is_ok(),
            None => return false,
        }
    } else {
        host.rsplit_once(':')
            .filter(|(_, port)| port.chars().all(|c| c.is_ascii_digit()))
            .map_or(host, |(name, _)| name)
    };
    name.eq_ignore_ascii_case("localhost") || name.parse::<std::net::Ipv4Addr>().is_ok()
}

/// A WebSocket `Origin` must be this server (`http://<host>`), not some other page.
pub fn origin_allowed(origin: Option<&str>, host: &str) -> bool {
    match origin {
        // Browsers always send Origin on WebSocket upgrades; a missing one is not a browser page.
        None => true,
        Some(o) => o == format!("http://{host}"),
    }
}

/// The `dl_remote` cookie's value from a `Cookie` header.
pub fn cookie_token(cookie_header: &str) -> Option<&str> {
    cookie_header
        .split(';')
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == super::COOKIE)
        .map(|(_, v)| v)
        .filter(|v| v.len() == TOKEN_BYTES * 2 && v.chars().all(|c| c.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(n: u8) -> IpAddr {
        IpAddr::from([192, 168, 1, n])
    }

    #[test]
    fn codes_are_four_digits() {
        for _ in 0..200 {
            let c = new_code();
            assert_eq!(c.len(), 4);
            assert!(c.chars().all(|ch| ch.is_ascii_digit()));
        }
    }

    #[test]
    fn tokens_are_long_hex_and_distinct() {
        let a = new_token();
        let b = new_token();
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
        assert_eq!(token_hash(&a).len(), 64);
        assert_ne!(token_hash(&a), a);
    }

    #[test]
    fn right_code_pairs_once() {
        let mut p = Pairing::with_code("4821".into());
        let now = Instant::now();
        assert_eq!(p.attempt(ip(2), "4821", now).0, Attempt::Paired);
        // The code rotated, so the same digits (almost certainly) no longer work.
        if p.code() != "4821" {
            assert_eq!(p.attempt(ip(2), "4821", now).0, Attempt::Wrong);
        }
    }

    #[test]
    fn wrong_guesses_lock_the_address_out() {
        let mut p = Pairing::with_code("4821".into());
        let now = Instant::now();
        for _ in 0..MAX_FAILS_PER_IP {
            assert_eq!(p.attempt(ip(3), "0000", now).0, Attempt::Wrong);
        }
        assert!(matches!(
            p.attempt(ip(3), "4821", now).0,
            Attempt::Locked(_)
        ));
        // Another address is not affected.
        let code = p.code().to_owned();
        assert_eq!(p.attempt(ip(4), &code, now).0, Attempt::Paired);
        // The lockout ends.
        let later = now + IP_LOCKOUT + Duration::from_secs(1);
        let code = p.code().to_owned();
        assert_eq!(p.attempt(ip(3), &code, later).0, Attempt::Paired);
    }

    #[test]
    fn many_wrong_guesses_replace_the_code() {
        let mut p = Pairing::with_code("4821".into());
        let now = Instant::now();
        let mut rotated = false;
        for i in 0..MAX_FAILS_PER_CODE {
            // Spread over addresses so the per-address lockout does not kick in first.
            let (_, r) = p.attempt(ip(10 + (i % 50) as u8), "0000", now);
            rotated |= r;
        }
        assert!(rotated);
    }

    #[test]
    fn names_phones_from_the_user_agent() {
        let iphone = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";
        assert_eq!(device_name(iphone), "iPhone · Safari");
        let pixel = "Mozilla/5.0 (Linux; Android 15; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36";
        assert_eq!(device_name(pixel), "Pixel · Chrome");
        let fx = "Mozilla/5.0 (Android 15; Mobile; rv:133.0) Gecko/133.0 Firefox/133.0";
        assert_eq!(device_name(fx), "Android · Firefox");
        assert_eq!(device_name(""), "Phone · Browser");
    }

    #[test]
    fn host_must_be_an_address() {
        assert!(host_allowed("192.168.1.42:47821"));
        assert!(host_allowed("192.168.1.42"));
        assert!(host_allowed("localhost:47821"));
        assert!(host_allowed("[fe80::1]:47821"));
        assert!(!host_allowed("evil.example:47821"));
        assert!(!host_allowed("evil.example"));
        assert!(!host_allowed("192.168.1.42.evil.example:47821"));
        assert!(!host_allowed("[nonsense"));
    }

    #[test]
    fn origin_must_be_this_server() {
        assert!(origin_allowed(
            Some("http://192.168.1.42:47821"),
            "192.168.1.42:47821"
        ));
        assert!(!origin_allowed(
            Some("http://evil.example"),
            "192.168.1.42:47821"
        ));
        assert!(origin_allowed(None, "192.168.1.42:47821"));
    }

    #[test]
    fn reads_the_cookie() {
        let t = "a".repeat(64);
        assert_eq!(
            cookie_token(&format!("x=1; dl_remote={t}; y=2")),
            Some(t.as_str())
        );
        assert_eq!(cookie_token("dl_remote=short"), None);
        assert_eq!(cookie_token("other=1"), None);
    }
}
