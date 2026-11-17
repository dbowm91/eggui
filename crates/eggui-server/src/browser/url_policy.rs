//! The navigation policy: what the browser may load.
//!
//! The policy is checked twice by design. [`UrlPolicy::check`] runs before
//! `Page.navigate` so a refusal is a clean `browser_url_blocked` tool result.
//! The same check runs again inside the request interceptor for every
//! top-level document request, which is what catches a redirect chain and a
//! navigation started by page script.
//!
//! This is not a network sandbox: it is a navigation gate on one browser.
//! A page that loads from a permitted host can still fetch whatever its own
//! origin policy allows. The closure record states that limit.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::{Host, Url};

use super::BrowserError;

/// One owner allowlist entry: `host` or `host:port`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AllowedHost {
    host: String,
    port: Option<u16>,
}

impl AllowedHost {
    fn matches(&self, host: &str, port: u16) -> bool {
        self.host == host && self.port.is_none_or(|allowed| allowed == port)
    }
}

/// The parsed allowlist. Default empty: no private address loads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct UrlPolicy {
    allowed: Vec<AllowedHost>,
}

impl UrlPolicy {
    /// Parses the stored text: entries separated by newlines or commas.
    /// Malformed entries are dropped, not guessed at, so a typo can only make
    /// the policy stricter.
    pub(crate) fn parse(raw: &str) -> Self {
        let mut allowed = Vec::new();
        for entry in raw.split(['\n', ',', '\r']) {
            let entry = entry.trim().to_ascii_lowercase();
            if entry.is_empty() || allowed.len() >= 100 {
                continue;
            }
            if let Some(parsed) = parse_entry(&entry) {
                allowed.push(parsed);
            }
        }
        Self { allowed }
    }

    /// The normalized entries, for the Settings payload.
    pub(crate) fn entries(&self) -> Vec<String> {
        self.normalized()
            .lines()
            .filter(|entry| !entry.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// The normalized form written back to Settings.
    pub(crate) fn normalized(&self) -> String {
        self.allowed
            .iter()
            .map(|entry| match entry.port {
                Some(port) => format!("{}:{port}", entry.host),
                None => entry.host.clone(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Shape validation shared by the tool and the interceptor: scheme,
    /// credentials, a host, and the allowlist. Address class is separate
    /// because it needs a resolver.
    fn check_shape(&self, raw: &str) -> Result<(Url, String, u16), BrowserError> {
        let url = Url::parse(raw).map_err(|_| BrowserError::UrlBlocked)?;
        match url.scheme() {
            "http" | "https" => {}
            _ => return Err(BrowserError::UrlBlocked),
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(BrowserError::UrlBlocked);
        }
        if url.cannot_be_a_base() && url.host().is_none() {
            return Err(BrowserError::UrlBlocked);
        }
        let host = match url.host() {
            Some(Host::Domain(domain)) => domain.to_ascii_lowercase(),
            Some(Host::Ipv4(address)) => address.to_string(),
            Some(Host::Ipv6(address)) => address.to_string(),
            None => return Err(BrowserError::UrlBlocked),
        };
        let port = url
            .port_or_known_default()
            .ok_or(BrowserError::UrlBlocked)?;
        if self.allowed.iter().any(|entry| entry.matches(&host, port)) {
            return Ok((url, host, port));
        }
        Ok((url, host, port))
    }

    /// True when the host is allowlisted, so the address check is skipped.
    fn is_allowlisted(&self, host: &str, port: u16) -> bool {
        self.allowed.iter().any(|entry| entry.matches(host, port))
    }

    /// The full check. An unresolvable host is refused: the policy refuses
    /// what it cannot classify.
    pub(crate) async fn check(&self, raw: &str) -> Result<Url, BrowserError> {
        let (url, host, port) = self.check_shape(raw)?;
        if self.is_allowlisted(&host, port) {
            return Ok(url);
        }
        let addresses: Vec<IpAddr> = match url.host() {
            Some(Host::Ipv4(address)) => vec![IpAddr::V4(address)],
            Some(Host::Ipv6(address)) => vec![IpAddr::V6(address)],
            _ => tokio::net::lookup_host((host.as_str(), port))
                .await
                .map_err(|_| BrowserError::NavigationFailed)?
                .map(|socket| socket.ip())
                .collect(),
        };
        if addresses.is_empty() {
            return Err(BrowserError::NavigationFailed);
        }
        // Every resolved address must be publicly routable; one private answer
        // is enough to refuse, because the browser may pick it.
        if addresses.iter().any(|address| !is_public_address(*address)) {
            return Err(BrowserError::UrlBlocked);
        }
        Ok(url)
    }
}

fn parse_entry(entry: &str) -> Option<AllowedHost> {
    if entry.len() > 253
        || entry.contains("://")
        || entry.contains('/')
        || entry.contains(char::is_whitespace)
    {
        return None;
    }
    if let Some(stripped) = entry.strip_prefix('[') {
        // [::1] or [::1]:8080
        let (address, rest) = stripped.split_once(']')?;
        let address: Ipv6Addr = address.parse().ok()?;
        let port = match rest {
            "" => None,
            other => Some(other.strip_prefix(':')?.parse().ok()?),
        };
        return Some(AllowedHost {
            host: address.to_string(),
            port,
        });
    }
    match entry.rsplit_once(':') {
        Some((host, port)) if !host.is_empty() => {
            let port: u16 = port.parse().ok()?;
            Some(AllowedHost {
                host: host.to_owned(),
                port: Some(port),
            })
        }
        Some(_) => None,
        None => Some(AllowedHost {
            host: entry.to_owned(),
            port: None,
        }),
    }
}

/// Whether an address may load without an allowlist entry. Loopback, RFC1918,
/// link-local, unique-local, unspecified, multicast and the documentation
/// ranges are all refused; this is deliberately broader than the plan's four
/// classes so an unroutable answer can never be mistaken for a public site.
pub(crate) fn is_public_address(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_v4(address),
        IpAddr::V6(address) => {
            if let Some(mapped) = address.to_ipv4_mapped() {
                return is_public_v4(mapped);
            }
            // `::1` loopback, `::` unspecified, `fe80::/10` link-local,
            // `fc00::/7` unique-local, `ff00::/8` multicast. Everything else
            // (global unicast) is treated as public.
            !(address.is_loopback()
                || address.is_unspecified()
                || address.is_multicast()
                || (address.segments()[0] & 0xffc0) == 0xfe80
                || (address.segments()[0] & 0xfe00) == 0xfc00)
        }
    }
}

fn is_public_v4(address: Ipv4Addr) -> bool {
    let octets = address.octets();
    !(address.is_loopback()
        || address.is_private()
        || address.is_link_local()
        || address.is_broadcast()
        || address.is_documentation()
        || address.is_unspecified()
        || address.is_multicast()
        // 0.0.0.0/8 "this network"
        || octets[0] == 0
        // 100.64.0.0/10 carrier-grade NAT
        || (octets[0] == 100 && (64..128).contains(&octets[1]))
        // 198.18.0.0/15 benchmarking
        || (octets[0] == 198 && (18..20).contains(&octets[1])))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowlist(allow: &str) -> UrlPolicy {
        UrlPolicy::parse(allow)
    }

    #[tokio::test]
    async fn non_web_schemes_are_refused() {
        let policy = allowlist("");
        for url in [
            "file:///etc/passwd",
            "chrome://settings",
            "devtools://devtools/bundled/inspector.html",
            "view-source:https://example.com/",
            "javascript:alert(1)",
            "data:text/html,<h1>x</h1>",
            "ftp://example.com/file",
        ] {
            assert_eq!(
                policy.check(url).await,
                Err(BrowserError::UrlBlocked),
                "{url}"
            );
        }
    }

    #[tokio::test]
    async fn credentials_in_the_url_are_refused() {
        let policy = allowlist("");
        assert_eq!(
            policy.check("https://user:secret@example.com/").await,
            Err(BrowserError::UrlBlocked)
        );
        assert_eq!(
            policy.check("https://user@example.com/").await,
            Err(BrowserError::UrlBlocked)
        );
    }

    #[tokio::test]
    async fn loopback_and_private_literals_are_refused_without_an_allowlist() {
        let policy = allowlist("");
        for url in [
            "http://127.0.0.1:4283/",
            "http://127.0.0.1/",
            "http://10.0.0.5/",
            "http://172.16.4.4/",
            "http://192.168.1.1/",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::1]:8080/",
            "http://[fe80::1]/",
            "http://[fc00::1]/",
            "http://0.0.0.0/",
            "http://100.64.0.1/",
        ] {
            assert_eq!(
                policy.check(url).await,
                Err(BrowserError::UrlBlocked),
                "{url}"
            );
        }
    }

    #[tokio::test]
    async fn localhost_resolves_to_loopback_and_is_refused() {
        let policy = allowlist("");
        assert_eq!(
            policy.check("http://localhost:4283/").await,
            Err(BrowserError::UrlBlocked)
        );
    }

    #[tokio::test]
    async fn the_allowlist_permits_one_host_and_port() {
        let policy = allowlist("127.0.0.1:4283");
        assert!(policy.check("http://127.0.0.1:4283/fixture").await.is_ok());
        // The same host on another port is still refused.
        assert_eq!(
            policy.check("http://127.0.0.1:4284/").await,
            Err(BrowserError::UrlBlocked)
        );
        // A port-less entry allows every port on that host.
        let any = allowlist("127.0.0.1");
        assert!(any.check("http://127.0.0.1:1/").await.is_ok());
        // An allowlisted loopback host does not authorize a private literal.
        assert_eq!(
            policy.check("http://10.0.0.5/").await,
            Err(BrowserError::UrlBlocked)
        );
    }

    #[tokio::test]
    async fn an_allowlisted_public_host_keeps_the_scheme_rules() {
        let policy = allowlist("example.com");
        assert!(policy.check("https://example.com/").await.is_ok());
        assert_eq!(
            policy.check("file://example.com/etc").await,
            Err(BrowserError::UrlBlocked)
        );
    }

    #[tokio::test]
    async fn the_allowlist_parser_is_conservative_and_normalizes() {
        let parsed = allowlist(" Example.COM:8443 ,\n\n[::1]:9000\nnot a host\nftp://x\n");
        assert_eq!(parsed.normalized(), "example.com:8443\n::1:9000");
    }

    #[test]
    fn address_classes_are_classified_honestly() {
        for text in [
            "127.0.0.1",
            "10.1.2.3",
            "172.31.0.1",
            "192.168.0.9",
            "169.254.169.254",
            "::1",
            "fe80::1",
            "fc00::1",
            "fd12:3456::1",
            "::",
            "224.0.0.1",
            "0.0.0.0",
        ] {
            let address: IpAddr = text.parse().unwrap();
            assert!(!is_public_address(address), "{text}");
        }
        for text in ["93.184.216.34", "8.8.8.8", "2606:4700::1111"] {
            let address: IpAddr = text.parse().unwrap();
            assert!(is_public_address(address), "{text}");
        }
        // An IPv4-mapped IPv6 loopback is still loopback.
        let mapped: IpAddr = "::ffff:127.0.0.1".parse().unwrap();
        assert!(!is_public_address(mapped));
    }
}
