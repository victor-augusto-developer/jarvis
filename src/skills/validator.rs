use anyhow::{bail, Result};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use tokio::net::lookup_host;
use url::Url;

pub const MAX_SKILL_BYTES: usize = 1024 * 1024;

pub struct ValidatedSource {
    pub url: Url,
    pub host: String,
    pub address: IpAddr,
    pub port: u16,
}

pub async fn validate_source_url(raw: &str) -> Result<ValidatedSource> {
    let url = Url::parse(raw)?;
    if url.scheme() != "https" {
        bail!("skill URLs must use HTTPS");
    }
    if url.username() != "" || url.password().is_some() {
        bail!("credential URLs are not allowed");
    }

    let host = url
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("skill URL must contain a host"))?
        .to_string();
    if host.eq_ignore_ascii_case("localhost") {
        bail!("local hosts are not allowed");
    }

    let port = url
        .port_or_known_default()
        .ok_or_else(|| anyhow::anyhow!("skill URL must contain a supported port"))?;
    let addresses = lookup_host((host.as_str(), port))
        .await
        .map_err(|_| anyhow::anyhow!("could not resolve skill host"))?;
    let mut resolved = false;
    let mut pinned_address = None;
    for address in addresses {
        resolved = true;
        let ip = normalize_ip(address.ip());
        if is_blocked_ip(ip) {
            bail!("private or local network addresses are not allowed");
        }
        pinned_address.get_or_insert(ip);
    }
    if !resolved {
        bail!("skill host did not resolve");
    }
    let address = pinned_address
        .ok_or_else(|| anyhow::anyhow!("skill host did not produce a usable address"))?;

    Ok(ValidatedSource {
        url,
        host: host.to_string(),
        address,
        port,
    })
}

fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(value) => value
            .to_ipv4_mapped()
            .map(IpAddr::V4)
            .unwrap_or(IpAddr::V6(value)),
        other => other,
    }
}

fn is_blocked_ip(ip: IpAddr) -> bool {
    let ip = match ip {
        IpAddr::V6(value) => value
            .to_ipv4_mapped()
            .map(IpAddr::V4)
            .unwrap_or(IpAddr::V6(value)),
        other => other,
    };
    match ip {
        IpAddr::V4(value) => {
            value.is_loopback()
                || value.is_private()
                || value.is_link_local()
                || value.is_unspecified()
                || value.is_multicast()
                || value == Ipv4Addr::new(169, 254, 169, 254)
        }
        IpAddr::V6(value) => {
            value.is_loopback()
                || value.is_unspecified()
                || value.is_multicast()
                || value == Ipv6Addr::LOCALHOST
                || (value.segments()[0] & 0xfe00) == 0xfc00
                || (value.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

pub fn validate_markdown(content: &[u8]) -> Result<()> {
    if content.is_empty() {
        bail!("skill file is empty");
    }
    if content.len() > MAX_SKILL_BYTES {
        bail!("skill file exceeds the 1 MB limit");
    }
    std::str::from_utf8(content).map_err(|_| anyhow::anyhow!("skill file must be UTF-8 text"))?;
    Ok(())
}

pub fn validate_content_length(content_length: Option<u64>) -> Result<()> {
    let content_length = content_length
        .ok_or_else(|| anyhow::anyhow!("skill response must include Content-Length"))?;
    if content_length > MAX_SKILL_BYTES as u64 {
        bail!("skill file exceeds the 1 MB limit");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        is_blocked_ip, validate_content_length, validate_markdown, validate_source_url,
        MAX_SKILL_BYTES,
    };
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    #[test]
    fn rejects_empty_markdown() {
        assert!(validate_markdown(&[]).is_err());
    }

    #[test]
    fn rejects_unbounded_or_oversized_downloads() {
        assert!(validate_content_length(None).is_err());
        assert!(validate_content_length(Some(MAX_SKILL_BYTES as u64 + 1)).is_err());
        assert!(validate_content_length(Some(10)).is_ok());
    }

    #[test]
    fn blocks_private_and_loopback_addresses() {
        assert!(is_blocked_ip(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))));
        assert!(is_blocked_ip(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10))));
        assert!(is_blocked_ip(IpAddr::V6(Ipv6Addr::LOCALHOST)));
        assert!(is_blocked_ip("::ffff:127.0.0.1".parse().unwrap()));
    }

    #[tokio::test]
    async fn rejects_plain_http_before_resolving_the_host() {
        assert!(validate_source_url("http://example.com/skill.md")
            .await
            .is_err());
    }
}
