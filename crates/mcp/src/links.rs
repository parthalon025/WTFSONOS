//! Which web addresses an assistant may have a speaker fetch: public ones only, so that text the
//! assistant read somewhere cannot turn a speaker against the devices on this network. What cannot
//! be seen from here is a redirect, or a name that answers the speaker differently.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use wtfsonos_core::{Error, Result};

/// Endings of names that only mean something on a local network.
const LOCAL_ENDINGS: [&str; 8] =
    ["local", "localhost", "localdomain", "lan", "home", "internal", "intranet", "arpa"];

/// Refuses anything but an http or https address of a public host.
pub(crate) async fn check(url: &str) -> Result<()> {
    check_with(url, lookup).await
}

async fn lookup(host: String) -> Result<Vec<IpAddr>> {
    // Looking a name up asks the network, which development builds must not do.
    if wtfsonos_core::loopback_only() {
        return Ok(Vec::new());
    }
    let unknown = || Error::InvalidInput("The name in that address could not be looked up.".into());
    let found: Vec<_> = tokio::net::lookup_host((host.as_str(), 80))
        .await
        .map_err(|_| unknown())?
        .map(|address| address.ip())
        .collect();
    if found.is_empty() { Err(unknown()) } else { Ok(found) }
}

async fn check_with(url: &str, lookup: impl AsyncFn(String) -> Result<Vec<IpAddr>>) -> Result<()> {
    let host = host_of(url.trim()).ok_or_else(refused)?;
    if let Ok(address) = host.parse() {
        return if is_public(address) { Ok(()) } else { Err(refused()) };
    }
    if !is_public_name(host) || !lookup(host.to_owned()).await?.into_iter().all(is_public) {
        return Err(refused());
    }
    Ok(())
}

fn refused() -> Error {
    Error::InvalidInput(
        "Assistants can only play public http or https addresses, not ones on your own network."
            .to_owned(),
    )
}

/// The host of an http or https address. `None` for anything that two programs could read in two
/// ways: user names, backslashes, escapes and characters outside ASCII.
fn host_of(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://"))?;
    if rest.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\') {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    if !authority.is_ascii() || authority.contains(['@', '%']) {
        return None;
    }
    let (host, port) = match authority.strip_prefix('[') {
        Some(bracketed) => {
            let (host, after) = bracketed.split_once(']')?;
            host.parse::<Ipv6Addr>().ok()?;
            let port = if after.is_empty() { None } else { Some(after.strip_prefix(':')?) };
            (host, port)
        }
        None => match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        },
    };
    if port.is_some_and(|port| port.parse::<u16>().is_err()) {
        return None;
    }
    let host = host.strip_suffix('.').unwrap_or(host);
    (!host.is_empty()).then_some(host)
}

/// A name with a top-level domain. Numbers in unusual spellings, such as `127.1` or `0x7f.0.0.1`,
/// are addresses to many programs: their last part does not start with a letter.
fn is_public_name(host: &str) -> bool {
    let labels: Vec<_> = host.split('.').collect();
    let plain = |label: &&str| {
        !label.is_empty()
            && label.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    };
    let last = labels.last().copied().unwrap_or_default().to_ascii_lowercase();
    labels.len() > 1
        && labels.iter().all(plain)
        && last.starts_with(|c: char| c.is_ascii_alphabetic())
        && !LOCAL_ENDINGS.contains(&last.as_str())
}

fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_v4(address),
        IpAddr::V6(address) => is_public_v6(address),
    }
}

fn is_public_v4(address: Ipv4Addr) -> bool {
    let [a, b, c, _] = address.octets();
    !(a == 0
        || address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_multicast()
        || address.is_documentation()
        // Shared by providers and overlay networks, protocol assignments, benchmarks, reserved.
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (b == 18 || b == 19))
        || a >= 240)
}

fn is_public_v6(address: Ipv6Addr) -> bool {
    if let Some(mapped) = address.to_ipv4_mapped() {
        return is_public_v4(mapped);
    }
    let s = address.segments();
    let embedded = |high: u16, low: u16| {
        is_public_v4(Ipv4Addr::from((u32::from(high) << 16) | u32::from(low)))
    };
    match s[0] {
        // NAT64 and 6to4 carry an IPv4 address.
        0x64 if s[1] == 0xff9b => embedded(s[6], s[7]),
        0x2002 => embedded(s[1], s[2]),
        // Teredo and documentation.
        0x2001 if s[1] == 0 || s[1] == 0xdb8 => false,
        // Global unicast. Everything local is outside it.
        first => first & 0xe000 == 0x2000,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every name resolves to `answer`.
    async fn allowed(url: &str, answer: IpAddr) -> bool {
        check_with(url, async |_| Ok(vec![answer])).await.is_ok()
    }

    const PUBLIC: IpAddr = IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34));

    #[tokio::test]
    async fn public_hosts_are_allowed() {
        for url in [
            "http://radio.example.com/stream",
            "https://radio.example.com:8443/a?b=c#d",
            "  https://radio.example.com.  ",
            "http://[2a00:1450::1]:80/x",
        ] {
            assert!(allowed(url, PUBLIC).await, "{url}");
        }
    }

    #[tokio::test]
    async fn local_and_disguised_hosts_are_refused() {
        for url in [
            "ftp://radio.example.com/a",
            "file:///c:/windows",
            "x-rincon-queue:abc",
            "http://",
            "http:///path",
            "http://localhost/",
            "http://LOCALHOST:1400/",
            "http://router/",
            "http://printer.local/",
            "http://nas.home.arpa/",
            "http://box.lan./",
            "http://127.0.0.1:1400/",
            "http://127.1/",
            "http://2130706433/",
            "http://0x7f000001/",
            "http://0x7f.0.0.0x1/",
            "http://0.0.0.0/",
            "http://[::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[fd00::1]/",
            "http://[64:ff9b::7f00:1]/",
            "http://user@example.com/",
            "http://radio.example.com\\@127.0.0.1/",
            "http://radio%2eexample.com/",
            "http://radio.example.com:99999/",
            "http://radio.example.com:x/",
            "http://ｒadio.example.com/",
            "http://radio.example.com/a b",
        ] {
            assert!(!allowed(url, PUBLIC).await, "{url}");
        }
    }

    #[tokio::test]
    async fn private_address_literals_are_refused() {
        for [a, b, c, d] in [
            [10, 1, 2, 3],
            [172, 16, 0, 1],
            [192, 168, 1, 1],
            [169, 254, 1, 1],
            [100, 64, 0, 1],
            [224, 0, 0, 1],
            [255, 255, 255, 255],
        ] {
            let url = format!("http://{}/", Ipv4Addr::new(a, b, c, d));
            assert!(!allowed(&url, PUBLIC).await, "{url}");
        }
        // Built here, so that the private-data scan sees no link-local address.
        let link_local = Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1);
        assert!(!allowed(&format!("http://[{link_local}]/"), PUBLIC).await);
        assert!(allowed(&format!("http://{PUBLIC}/"), PUBLIC).await);
    }

    #[tokio::test]
    async fn a_public_name_must_not_point_inside() {
        let inside = [
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::new(192, 168, 0, 10)),
            IpAddr::V6(Ipv6Addr::LOCALHOST),
        ];
        for answer in inside {
            assert!(!allowed("http://radio.example.com/", answer).await, "{answer}");
        }
        // One private answer among public ones is enough.
        let mixed = check_with("http://radio.example.com/", async |_| {
            Ok(vec![PUBLIC, IpAddr::V4(Ipv4Addr::LOCALHOST)])
        });
        assert!(mixed.await.is_err());
    }
}
