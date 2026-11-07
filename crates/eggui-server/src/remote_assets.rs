use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::Arc,
    time::{Duration, Instant},
};

use bytes::Bytes;
use reqwest::{
    Client, Url,
    dns::{Addrs, Name, Resolving},
    redirect::Policy,
};
use tokio::sync::Mutex;
use url::Host;

const ICON_MAX_BYTES: usize = 256 * 1024;
const HTML_MAX_BYTES: usize = 512 * 1024;
const IMAGE_MAX_BYTES: usize = 8 * 1024 * 1024;
const ICON_CACHE_CAPACITY: usize = 128;
const IMAGE_CACHE_CAPACITY: usize = 12;
const ICON_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const FALLBACK_TTL: Duration = Duration::from_secs(60 * 60);
const IMAGE_TTL: Duration = Duration::from_secs(60 * 60);
const MAX_REDIRECTS: usize = 3;

#[derive(Clone)]
pub struct CachedAsset {
    pub data: Bytes,
    pub content_type: &'static str,
    pub max_age: u64,
}

#[derive(Clone)]
pub struct RemoteAssets {
    client: Client,
    cache: Arc<Mutex<RemoteCache>>,
}

struct RemoteCache {
    icons: HashMap<String, CacheEntry>,
    images: HashMap<String, CacheEntry>,
}

struct CacheEntry {
    asset: CachedAsset,
    expires: Instant,
}

impl RemoteAssets {
    pub fn new() -> Self {
        let client = Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(8))
            .connect_timeout(Duration::from_secs(4))
            .user_agent("EggUI/0.1 remote-assets")
            .dns_resolver(Arc::new(PublicOnlyResolver))
            .no_proxy()
            .build()
            .expect("remote asset client configuration must be valid");
        Self {
            client,
            cache: Arc::new(Mutex::new(RemoteCache {
                icons: HashMap::new(),
                images: HashMap::new(),
            })),
        }
    }

    pub async fn favicon(&self, source_url: &str) -> CachedAsset {
        let key = source_origin(source_url).unwrap_or_else(|| format!("invalid:{source_url}"));
        if let Some(asset) = self.cached_icon(&key).await {
            return asset;
        }
        let (asset, ttl) = match self.fetch_favicon(source_url).await {
            Ok(asset) => (asset, ICON_TTL),
            Err(_) => (fallback_icon(source_url), FALLBACK_TTL),
        };
        self.store_icon(key, asset.clone(), ttl).await;
        asset
    }

    pub async fn image(&self, url: &str) -> Result<CachedAsset, String> {
        if let Some(asset) = self.cached_image(url).await {
            return Ok(asset);
        }
        let fetched = self
            .fetch_follow(
                url,
                "image/png,image/jpeg,image/gif,image/webp,image/avif;q=0.9,*/*;q=0.1",
                IMAGE_MAX_BYTES,
            )
            .await?;
        let content_type =
            sniff_image(&fetched.data).ok_or("Remote image format is not supported.")?;
        let asset = CachedAsset {
            data: Bytes::from(fetched.data),
            content_type,
            max_age: IMAGE_TTL.as_secs(),
        };
        self.store_image(url.to_owned(), asset.clone(), IMAGE_TTL)
            .await;
        Ok(asset)
    }

    async fn fetch_favicon(&self, source_url: &str) -> Result<CachedAsset, String> {
        let source = parse_public_url(source_url)?;
        let origin = origin_url(&source)?;
        let favicon = origin
            .join("/favicon.ico")
            .map_err(|_| "Favicon URL is invalid.".to_owned())?;
        if let Ok(fetched) = self
            .fetch_follow(
                favicon.as_str(),
                "image/png,image/jpeg,image/gif,image/webp,image/x-icon,image/vnd.microsoft.icon,*/*;q=0.1",
                ICON_MAX_BYTES,
            )
            .await
            && let Some(content_type) = sniff_image(&fetched.data)
        {
            return Ok(CachedAsset {
                data: Bytes::from(fetched.data),
                content_type,
                max_age: ICON_TTL.as_secs(),
            });
        }

        let html = self
            .fetch_follow(
                origin.as_str(),
                "text/html,application/xhtml+xml;q=0.9,*/*;q=0.1",
                HTML_MAX_BYTES,
            )
            .await?;
        let html_type = html.content_type.to_ascii_lowercase();
        if !html_type.starts_with("text/html") && !html_type.starts_with("application/xhtml+xml") {
            return Err("Site did not return an HTML document.".into());
        }
        let text = String::from_utf8_lossy(&html.data);
        let candidates = icon_links(&text, &html.final_url);
        for candidate in candidates.into_iter().take(4) {
            let Ok(fetched) = self
                .fetch_follow(
                    candidate.as_str(),
                    "image/png,image/jpeg,image/gif,image/webp,image/x-icon,image/vnd.microsoft.icon,*/*;q=0.1",
                    ICON_MAX_BYTES,
                )
                .await
            else {
                continue;
            };
            if let Some(content_type) = sniff_image(&fetched.data) {
                return Ok(CachedAsset {
                    data: Bytes::from(fetched.data),
                    content_type,
                    max_age: ICON_TTL.as_secs(),
                });
            }
        }
        Err("No supported favicon was found.".into())
    }

    async fn fetch_follow(
        &self,
        start: &str,
        accept: &str,
        max_bytes: usize,
    ) -> Result<Fetched, String> {
        let mut url = parse_public_url(start)?;
        for _ in 0..=MAX_REDIRECTS {
            validate_url(&url)?;
            let response = self
                .client
                .get(url.clone())
                .header(reqwest::header::ACCEPT, accept)
                .send()
                .await
                .map_err(|_| "Remote asset request failed.".to_owned())?;
            if response.status().is_redirection() {
                let location = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or("Remote asset redirect has no location.")?;
                url = url
                    .join(location)
                    .map_err(|_| "Remote asset redirect is invalid.".to_owned())?;
                continue;
            }
            if !response.status().is_success() {
                return Err(format!(
                    "Remote asset request returned HTTP {}.",
                    response.status()
                ));
            }
            if response
                .content_length()
                .is_some_and(|length| length > max_bytes as u64)
            {
                return Err("Remote asset exceeds the size limit.".into());
            }
            let content_type = response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            let mut response = response;
            let mut data = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|_| "Remote asset download failed.".to_owned())?
            {
                if data.len().saturating_add(chunk.len()) > max_bytes {
                    return Err("Remote asset exceeds the size limit.".into());
                }
                data.extend_from_slice(&chunk);
            }
            return Ok(Fetched {
                data,
                content_type,
                final_url: url,
            });
        }
        Err("Remote asset redirected too many times.".into())
    }

    async fn cached_icon(&self, key: &str) -> Option<CachedAsset> {
        let mut cache = self.cache.lock().await;
        cached_entry(&mut cache.icons, key)
    }

    async fn cached_image(&self, key: &str) -> Option<CachedAsset> {
        let mut cache = self.cache.lock().await;
        cached_entry(&mut cache.images, key)
    }

    async fn store_icon(&self, key: String, asset: CachedAsset, ttl: Duration) {
        let mut cache = self.cache.lock().await;
        store_entry(&mut cache.icons, key, asset, ttl, ICON_CACHE_CAPACITY);
    }

    async fn store_image(&self, key: String, asset: CachedAsset, ttl: Duration) {
        let mut cache = self.cache.lock().await;
        store_entry(&mut cache.images, key, asset, ttl, IMAGE_CACHE_CAPACITY);
    }
}

struct Fetched {
    data: Vec<u8>,
    content_type: String,
    final_url: Url,
}

fn cached_entry(cache: &mut HashMap<String, CacheEntry>, key: &str) -> Option<CachedAsset> {
    let now = Instant::now();
    if cache.get(key).is_some_and(|entry| entry.expires <= now) {
        cache.remove(key);
    }
    cache.get(key).map(|entry| entry.asset.clone())
}

fn store_entry(
    cache: &mut HashMap<String, CacheEntry>,
    key: String,
    asset: CachedAsset,
    ttl: Duration,
    capacity: usize,
) {
    let now = Instant::now();
    cache.retain(|_, entry| entry.expires > now);
    if cache.len() >= capacity
        && let Some(oldest) = cache
            .iter()
            .min_by_key(|(_, entry)| entry.expires)
            .map(|(key, _)| key.clone())
    {
        cache.remove(&oldest);
    }
    cache.insert(
        key,
        CacheEntry {
            asset,
            expires: now + ttl,
        },
    );
}

fn parse_public_url(value: &str) -> Result<Url, String> {
    if value.len() > 2048 {
        return Err("Remote URL is too long.".into());
    }
    let url = Url::parse(value).map_err(|_| "Remote URL is invalid.".to_owned())?;
    validate_url(&url)?;
    Ok(url)
}

fn validate_url(url: &Url) -> Result<(), String> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only HTTP and HTTPS remote assets are supported.".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Remote URLs must not contain credentials.".into());
    }
    match url.host().ok_or("Remote URL has no host.")? {
        Host::Ipv4(address) => {
            if !is_public_ipv4(address) {
                return Err("Private and local remote addresses are blocked.".into());
            }
        }
        Host::Ipv6(address) => {
            if !is_public_ipv6(address) {
                return Err("Private and local remote addresses are blocked.".into());
            }
        }
        Host::Domain(domain) => {
            let domain = domain.to_ascii_lowercase();
            if domain == "localhost"
                || domain.ends_with(".localhost")
                || domain.ends_with(".local")
                || domain.ends_with(".internal")
                || !domain.contains('.')
            {
                return Err("Private and local remote addresses are blocked.".into());
            }
        }
    }
    Ok(())
}

fn source_origin(value: &str) -> Option<String> {
    let url = Url::parse(value).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?;
    let port = url
        .port()
        .map(|port| format!(":{port}"))
        .unwrap_or_default();
    Some(format!("{}://{host}{port}", url.scheme()))
}

fn origin_url(url: &Url) -> Result<Url, String> {
    let host = url.host_str().ok_or("Remote URL has no host.")?;
    let port = url
        .port()
        .map(|port| format!(":{port}"))
        .unwrap_or_default();
    Url::parse(&format!("{}://{host}{port}/", url.scheme()))
        .map_err(|_| "Remote origin is invalid.".to_owned())
}

fn icon_links(html: &str, base: &Url) -> Vec<Url> {
    let lower = html.to_ascii_lowercase();
    let mut links = Vec::new();
    let mut cursor = 0;
    while let Some(start) = lower[cursor..].find("<link") {
        let start = cursor + start;
        let Some(end) = lower[start..].find('>') else {
            break;
        };
        let end = start + end;
        let tag = &html[start..=end];
        cursor = end + 1;
        let Some(rel) = html_attribute(tag, "rel") else {
            continue;
        };
        let rel = rel.to_ascii_lowercase();
        if !rel
            .split_whitespace()
            .any(|token| token == "icon" || token == "apple-touch-icon")
        {
            continue;
        }
        let Some(href) = html_attribute(tag, "href") else {
            continue;
        };
        let href = href
            .replace("&amp;", "&")
            .replace("&#38;", "&")
            .replace("&#x26;", "&");
        let Ok(url) = base.join(href.trim()) else {
            continue;
        };
        if validate_url(&url).is_ok() && !links.iter().any(|item: &Url| item == &url) {
            links.push(url);
        }
    }
    links
}

fn html_attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let target = name.as_bytes();
    let mut cursor = 0;
    while cursor + target.len() <= bytes.len() {
        let found = lower[cursor..].find(name)?;
        let start = cursor + found;
        let before_ok = start == 0 || bytes[start - 1].is_ascii_whitespace();
        let after = start + target.len();
        if before_ok {
            let mut cursor_after = after;
            while cursor_after < bytes.len() && bytes[cursor_after].is_ascii_whitespace() {
                cursor_after += 1;
            }
            if cursor_after < bytes.len() && bytes[cursor_after] == b'=' {
                cursor_after += 1;
                while cursor_after < bytes.len() && bytes[cursor_after].is_ascii_whitespace() {
                    cursor_after += 1;
                }
                if cursor_after >= bytes.len() {
                    return None;
                }
                let quote = bytes[cursor_after];
                if quote == b'"' || quote == b'\'' {
                    let value_start = cursor_after + 1;
                    let value_end = tag[value_start..].find(quote as char)? + value_start;
                    return Some(tag[value_start..value_end].to_owned());
                }
                let value_end = tag[cursor_after..]
                    .find(|character: char| character.is_ascii_whitespace() || character == '>')
                    .map(|offset| cursor_after + offset)
                    .unwrap_or(tag.len());
                return Some(tag[cursor_after..value_end].to_owned());
            }
        }
        cursor = after;
    }
    None
}

fn sniff_image(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if data.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Some("image/webp")
    } else if data.len() >= 12
        && &data[4..8] == b"ftyp"
        && matches!(&data[8..12], b"avif" | b"avis")
    {
        Some("image/avif")
    } else if data.starts_with(b"\x00\x00\x01\x00") || data.starts_with(b"\x00\x00\x02\x00") {
        Some("image/x-icon")
    } else {
        None
    }
}

fn fallback_icon(source_url: &str) -> CachedAsset {
    let domain = Url::parse(source_url)
        .ok()
        .and_then(|url| url.host_str().map(ToOwned::to_owned))
        .unwrap_or_else(|| "source".into());
    let initial = domain
        .chars()
        .find(|character| character.is_ascii_alphanumeric())
        .unwrap_or('?')
        .to_ascii_uppercase();
    let palettes = [
        ("#e8e3ff", "#4b31b8"),
        ("#dff3ff", "#075985"),
        ("#e7f8ed", "#166534"),
        ("#fff3d6", "#92400e"),
        ("#ffe6e6", "#991b1b"),
        ("#eceff3", "#334155"),
    ];
    let tone = palette_index(&domain);
    let (background, foreground) = palettes[tone];
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" rx="16" fill="{background}"/><text x="16" y="21.5" text-anchor="middle" font-family="ui-sans-serif,system-ui,sans-serif" font-size="16" font-weight="700" fill="{foreground}">{initial}</text></svg>"#
    );
    CachedAsset {
        data: Bytes::from(svg),
        content_type: "image/svg+xml",
        max_age: FALLBACK_TTL.as_secs(),
    }
}

fn palette_index(value: &str) -> usize {
    let mut hash = 0i32;
    for byte in value.bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(i32::from(byte));
    }
    hash.unsigned_abs() as usize % 6
}

fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    !(a == 0
        || a == 10
        || a == 127
        || (a == 100 && (64..=127).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 0)
        || (a == 192 && b == 168)
        || (a == 192 && b == 2)
        || (a == 198 && (b == 18 || b == 19))
        || (a == 198 && b == 51 && ip.octets()[2] == 100)
        || (a == 203 && b == 0 && ip.octets()[2] == 113)
        || a >= 224)
}

fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return is_public_ipv4(mapped);
    }
    let segments = ip.segments();
    let first = segments[0];
    first & 0xe000 == 0x2000
        && !(first == 0x2001 && matches!(segments[1], 0x0000 | 0x0db8))
        && first != 0x2002
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(address) => is_public_ipv4(address),
        IpAddr::V6(address) => is_public_ipv6(address),
    }
}

struct PublicOnlyResolver;

impl reqwest::dns::Resolve for PublicOnlyResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addresses = tokio::net::lookup_host((host.as_str(), 0))
                .await
                .map_err(|error| -> Box<dyn std::error::Error + Send + Sync> { Box::new(error) })?;
            let allowed = addresses
                .filter(|address: &SocketAddr| is_public_ip(address.ip()))
                .collect::<Vec<_>>();
            if allowed.is_empty() {
                return Err(Box::new(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "remote host resolves only to private addresses",
                ))
                    as Box<dyn std::error::Error + Send + Sync>);
            }
            Ok(Box::new(allowed.into_iter()) as Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_local_and_private_networks() {
        for address in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.1.1",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "192.0.2.1",
            "198.51.100.1",
            "203.0.113.1",
            "::1",
            "fc00::1",
            "fe80::1",
            "ff02::1",
            "64:ff9b::7f00:1",
            "2002:7f00:1::1",
            "2001:0:1::1",
        ] {
            let parsed = address.parse::<IpAddr>().unwrap();
            assert!(!is_public_ip(parsed), "{address} should be blocked");
        }
        for address in ["1.1.1.1", "8.8.8.8", "2606:4700:4700::1111"] {
            let parsed = address.parse::<IpAddr>().unwrap();
            assert!(is_public_ip(parsed), "{address} should be public");
        }
        assert!(parse_public_url("http://127.0.0.1:8080/favicon.ico").is_err());
        assert!(parse_public_url("http://localhost/favicon.ico").is_err());
        assert!(parse_public_url("file:///etc/passwd").is_err());
    }

    #[test]
    fn parses_relative_and_absolute_icon_links() {
        let base = Url::parse("https://example.com/articles/one").unwrap();
        let links = icon_links(
            r#"<link rel="shortcut icon" href="/assets/icon.png"><link rel="apple-touch-icon" href="https://cdn.example.com/touch.png"><link rel="stylesheet" href="/site.css">"#,
            &base,
        );
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].as_str(), "https://example.com/assets/icon.png");
        assert_eq!(links[1].as_str(), "https://cdn.example.com/touch.png");
    }

    #[test]
    fn fallback_icons_are_local_svg_assets() {
        let icon = fallback_icon("https://example.com/page");
        assert_eq!(icon.content_type, "image/svg+xml");
        assert!(icon.data.starts_with(b"<svg"));
        assert!(!icon.data.windows(7).any(|window| window == b"<script"));
    }

    #[test]
    fn sniffs_only_supported_raster_images() {
        assert_eq!(sniff_image(b"\x89PNG\r\n\x1a\nrest"), Some("image/png"));
        assert_eq!(sniff_image(b"\x00\x00\x01\x00rest"), Some("image/x-icon"));
        assert_eq!(
            sniff_image(b"<svg xmlns=\"http://www.w3.org/2000/svg\">"),
            None
        );
        assert_eq!(sniff_image(b"<html>"), None);
    }
}
