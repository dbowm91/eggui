//! Integration M015: `mcp.toml` — owner-managed MCP server definitions.
//!
//! One 0600 TOML file beside `plugins.toml`, parsed and validated here. The
//! module owns the *shape* and the *write path*; the client and the approval
//! store never read a secret from anywhere else.
//!
//! Redaction rules, enforced by types rather than by discipline:
//!
//! * [`ServerEntry`] implements `Debug` itself and prints `env: <n keys>` and
//!   `headers: <n values>` instead of the values. A `tracing` field or a panic
//!   message therefore cannot print a token.
//! * [`ServerSummary`] is the only serialized view of a server. It carries the
//!   command, the URL and the argument list (the command line is visible in the
//!   process table anyway) and only `has_env`/`has_headers` for the two secret
//!   maps.
//! * A TOML parse error is reported with its line and column only. The
//!   `toml` crate's full message repeats the offending source line, which could
//!   contain a header value, so it is never placed in an error string.
//!
//! Validation is deliberately narrow: stdio servers may only name one
//! executable and an array of arguments, never a shell string; HTTP servers may
//! only use `https`, or plain `http` on a loopback host. The client applies the
//! same rule again before connecting.

use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use url::{Host, Url};

pub const MAX_MCP_SERVERS: usize = 8;
pub const MAX_MCP_TOOLS_PER_SERVER: usize = 64;
pub const MAX_MCP_SERVER_ID_LEN: usize = 64;
const MAX_NAME_CHARS: usize = 80;
const MAX_URL_LEN: usize = 2_048;
const MAX_COMMAND_LEN: usize = 1_024;
const MAX_ARGS: usize = 32;
const MAX_ARG_LEN: usize = 4_096;
const MAX_ENV_KEYS: usize = 32;
const MAX_ENV_VALUE_LEN: usize = 4_096;
const MAX_HEADERS: usize = 16;
const MAX_HEADER_VALUE_LEN: usize = 4_096;

/// Header names the client owns. Configuring one would let a file rewrite the
/// protocol session or the body framing.
const RESERVED_HEADERS: [&str; 6] = [
    "host",
    "content-length",
    "transfer-encoding",
    "connection",
    "mcp-session-id",
    "mcp-protocol-version",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    Stdio,
    Http,
}

impl Transport {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stdio => "stdio",
            Self::Http => "http",
        }
    }
}

/// One configured server. The two maps are write-only secrets: they are never
/// serialized to a response and the type's `Debug` prints their lengths.
#[derive(Clone, PartialEq, Eq)]
pub struct ServerEntry {
    pub id: String,
    pub name: String,
    pub transport: Transport,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub url: Option<String>,
    pub headers: BTreeMap<String, String>,
    pub enabled: bool,
}

impl std::fmt::Debug for ServerEntry {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ServerEntry")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("transport", &self.transport)
            .field("command", &self.command)
            .field("args", &self.args)
            .field("env", &format_args!("<{} keys>", self.env.len()))
            .field("url", &self.url)
            .field("headers", &format_args!("<{} values>", self.headers.len()))
            .field("enabled", &self.enabled)
            .finish()
    }
}

impl ServerEntry {
    fn validate(&self) -> Result<(), ConfigError> {
        validate_id(&self.id)?;
        validate_name(&self.name)?;
        match self.transport {
            Transport::Stdio => {
                if self.url.is_some() || !self.headers.is_empty() {
                    return Err(invalid(
                        "transport_mismatch",
                        "A stdio server cannot have a url or headers.",
                    ));
                }
                let command = self
                    .command
                    .as_deref()
                    .ok_or_else(|| invalid("command_missing", "A stdio server needs a command."))?;
                validate_command(command)?;
                if self.args.len() > MAX_ARGS {
                    return Err(invalid(
                        "args_too_many",
                        "A stdio server accepts at most 32 arguments.",
                    ));
                }
                for argument in &self.args {
                    if argument.len() > MAX_ARG_LEN
                        || argument
                            .chars()
                            .any(|character| character.is_control() && character != '\t')
                    {
                        return Err(invalid(
                            "argument_invalid",
                            "An argument is too long or contains a control character.",
                        ));
                    }
                }
                validate_env(&self.env)?;
            }
            Transport::Http => {
                if self.command.is_some() || !self.args.is_empty() || !self.env.is_empty() {
                    return Err(invalid(
                        "transport_mismatch",
                        "An HTTP server cannot have a command, arguments or environment.",
                    ));
                }
                let url = self
                    .url
                    .as_deref()
                    .ok_or_else(|| invalid("url_missing", "An HTTP server needs a url."))?;
                validate_url(url)?;
                validate_headers(&self.headers)?;
            }
        }
        Ok(())
    }
}

/// A validated server set. Reads and writes the 0600 file and keeps the last
/// successfully parsed list in memory.
#[derive(Debug, Clone)]
pub struct McpConfig {
    path: PathBuf,
    servers: Vec<ServerEntry>,
}

impl McpConfig {
    pub fn load(path: PathBuf) -> Result<Self, ConfigError> {
        let servers = read_config(&path)?;
        Ok(Self { path, servers })
    }

    /// An empty configuration that never reads a file. Used by the default
    /// `AppState` and by the dispatch tests.
    pub fn empty(path: PathBuf) -> Self {
        Self {
            path,
            servers: Vec::new(),
        }
    }

    pub fn servers(&self) -> &[ServerEntry] {
        &self.servers
    }

    pub fn get(&self, id: &str) -> Option<&ServerEntry> {
        self.servers.iter().find(|server| server.id == id)
    }

    /// Inserts or replaces one server, validates the whole set, then writes the
    /// file atomically. A failed validation leaves both the in-memory list and
    /// the file untouched.
    pub fn upsert(&mut self, entry: ServerEntry) -> Result<(), ConfigError> {
        entry.validate()?;
        let mut next = self.servers.clone();
        match next.iter_mut().find(|server| server.id == entry.id) {
            Some(existing) => *existing = entry,
            None => next.push(entry),
        }
        if next.len() > MAX_MCP_SERVERS {
            return Err(invalid(
                "too_many_servers",
                "At most 8 MCP servers can be configured.",
            ));
        }
        let mut ids = HashSet::new();
        for server in &next {
            if !ids.insert(server.id.clone()) {
                return Err(invalid("duplicate_id", "Two servers share an id."));
            }
        }
        write_config(&self.path, &next)?;
        self.servers = next;
        Ok(())
    }

    pub fn remove(&mut self, id: &str) -> Result<bool, ConfigError> {
        let before = self.servers.len();
        let mut next = self.servers.clone();
        next.retain(|server| server.id != id);
        if next.len() == before {
            return Ok(false);
        }
        write_config(&self.path, &next)?;
        self.servers = next;
        Ok(true)
    }

    /// Test-only insert that bypasses the file write. The dispatch tests never
    /// touch `mcp.toml`; the transport tests build an entry directly.
    #[cfg(test)]
    pub fn test_push(&mut self, entry: ServerEntry) {
        self.servers.push(entry);
    }
}

/// The only view of a server a route may return. `tool_count` and the approval
/// counts are filled by the host from the metadata store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServerSummary {
    pub id: String,
    pub name: String,
    pub transport: &'static str,
    pub enabled: bool,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub url: Option<String>,
    pub has_env: bool,
    pub has_headers: bool,
    pub status: &'static str,
    pub last_error: Option<&'static str>,
    pub tool_count: usize,
    pub approved_count: usize,
}

impl ServerSummary {
    pub fn new(entry: &ServerEntry) -> Self {
        Self {
            id: entry.id.clone(),
            name: entry.name.clone(),
            transport: entry.transport.as_str(),
            enabled: entry.enabled,
            command: entry.command.clone(),
            args: entry.args.clone(),
            url: entry.url.clone(),
            has_env: !entry.env.is_empty(),
            has_headers: !entry.headers.is_empty(),
            status: "disconnected",
            last_error: None,
            tool_count: 0,
            approved_count: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    pub code: &'static str,
    pub message: String,
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ConfigError {}

fn invalid(code: &'static str, message: &'static str) -> ConfigError {
    ConfigError {
        code,
        message: message.to_owned(),
    }
}

fn validate_id(id: &str) -> Result<(), ConfigError> {
    if !id.is_empty()
        && id.len() <= MAX_MCP_SERVER_ID_LEN
        && id.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
    {
        return Ok(());
    }
    Err(invalid(
        "invalid_id",
        "A server id must be 1 to 64 lowercase letters, digits, '-' or '_'.",
    ))
}

fn validate_name(name: &str) -> Result<(), ConfigError> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_NAME_CHARS
        || name.chars().any(char::is_control)
    {
        return Err(invalid(
            "invalid_name",
            "A server name must be 1 to 80 printable characters.",
        ));
    }
    Ok(())
}

fn validate_command(command: &str) -> Result<(), ConfigError> {
    if command.trim().is_empty()
        || command.len() > MAX_COMMAND_LEN
        || command.chars().any(char::is_control)
    {
        return Err(invalid(
            "invalid_command",
            "A command must be one executable path of at most 1024 bytes.",
        ));
    }
    Ok(())
}

fn validate_env(env: &BTreeMap<String, String>) -> Result<(), ConfigError> {
    if env.len() > MAX_ENV_KEYS {
        return Err(invalid(
            "env_too_many",
            "A stdio server accepts at most 32 environment keys.",
        ));
    }
    for (key, value) in env {
        let mut bytes = key.bytes();
        let first = bytes.next();
        let key_ok = matches!(first, Some(byte) if byte.is_ascii_uppercase() || byte == b'_')
            && bytes.all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_');
        if !key_ok {
            return Err(invalid(
                "env_key_invalid",
                "Environment keys must match [A-Z_][A-Z0-9_]*.",
            ));
        }
        if value.len() > MAX_ENV_VALUE_LEN
            || value
                .chars()
                .any(|character| matches!(character, '\0' | '\n' | '\r'))
        {
            return Err(invalid(
                "env_value_invalid",
                "An environment value is too long or contains a newline.",
            ));
        }
    }
    Ok(())
}

fn validate_url(raw: &str) -> Result<Url, ConfigError> {
    if raw.len() > MAX_URL_LEN || raw.chars().any(char::is_control) {
        return Err(invalid("url_invalid", "The url is too long or malformed."));
    }
    let url = Url::parse(raw).map_err(|_| invalid("url_invalid", "The url is not valid."))?;
    match url.scheme() {
        "https" => {}
        "http" => {
            // Plain HTTP is only allowed when every packet stays on this
            // machine. A public `http://` endpoint would send an auth header in
            // clear text.
            let loopback = match url.host() {
                Some(Host::Ipv4(address)) => address.is_loopback(),
                Some(Host::Ipv6(address)) => address.is_loopback(),
                Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
                None => false,
            };
            if !loopback {
                return Err(invalid(
                    "url_insecure",
                    "Plain http is allowed only for a loopback endpoint; use https.",
                ));
            }
            if url.port().is_none() {
                return Err(invalid(
                    "url_invalid",
                    "A loopback http url must name an explicit port.",
                ));
            }
        }
        _ => {
            return Err(invalid(
                "url_scheme",
                "The url must use https, or http on a loopback host.",
            ));
        }
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(invalid(
            "url_credentials",
            "The url must not contain credentials; use a header.",
        ));
    }
    if url.query().is_some() {
        return Err(invalid(
            "url_query",
            "The url must not contain a query string; a token in a url is not redactable.",
        ));
    }
    if url.fragment().is_some() {
        return Err(invalid(
            "url_fragment",
            "The url must not contain a fragment.",
        ));
    }
    Ok(url)
}

fn validate_headers(headers: &BTreeMap<String, String>) -> Result<(), ConfigError> {
    if headers.len() > MAX_HEADERS {
        return Err(invalid(
            "headers_too_many",
            "At most 16 headers can be configured.",
        ));
    }
    for (name, value) in headers {
        let lower = name.to_ascii_lowercase();
        if RESERVED_HEADERS.contains(&lower.as_str()) {
            return Err(invalid(
                "header_reserved",
                "That header is managed by the MCP client.",
            ));
        }
        if http::header::HeaderName::from_bytes(name.as_bytes()).is_err() {
            return Err(invalid("header_name_invalid", "A header name is invalid."));
        }
        if value.len() > MAX_HEADER_VALUE_LEN
            || value
                .chars()
                .any(|character| matches!(character, '\0' | '\n' | '\r'))
        {
            return Err(invalid(
                "header_value_invalid",
                "A header value is too long or contains a newline.",
            ));
        }
    }
    Ok(())
}

#[derive(Debug, Serialize, Deserialize, Default)]
struct McpFile {
    #[serde(default)]
    server: Vec<ServerFileEntry>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ServerFileEntry {
    id: String,
    name: String,
    transport: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    command: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    args: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    enabled: bool,
}

impl From<&ServerEntry> for ServerFileEntry {
    fn from(entry: &ServerEntry) -> Self {
        Self {
            id: entry.id.clone(),
            name: entry.name.clone(),
            transport: entry.transport.as_str().to_owned(),
            command: entry.command.clone(),
            args: entry.args.clone(),
            env: entry.env.clone(),
            url: entry.url.clone(),
            headers: entry.headers.clone(),
            enabled: entry.enabled,
        }
    }
}

fn read_config(path: &Path) -> Result<Vec<ServerEntry>, ConfigError> {
    let raw = match std::fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => {
            return Err(invalid("config_unreadable", "mcp.toml could not be read."));
        }
    };
    // A hand-created file is tightened on load, exactly like plugins.toml.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(|_| {
            invalid(
                "config_unreadable",
                "mcp.toml could not be secured to 0600.",
            )
        })?;
    }
    let file: McpFile = toml::from_str(&raw).map_err(|error| {
        // Never include `error` itself: the toml crate quotes the source line,
        // which may hold a header value.
        let line = error.span().map(|span| span.start);
        ConfigError {
            code: "config_invalid",
            message: match line {
                Some(offset) => {
                    format!("mcp.toml is not valid TOML (offset {offset}); no value is shown here.")
                }
                None => "mcp.toml is not valid TOML; no value is shown here.".to_owned(),
            },
        }
    })?;
    if file.server.len() > MAX_MCP_SERVERS {
        return Err(invalid(
            "too_many_servers",
            "At most 8 MCP servers can be configured.",
        ));
    }
    let mut servers = Vec::with_capacity(file.server.len());
    let mut ids = HashSet::new();
    for entry in file.server {
        let transport = match entry.transport.trim().to_ascii_lowercase().as_str() {
            "stdio" => Transport::Stdio,
            "http" => Transport::Http,
            _ => {
                return Err(invalid(
                    "transport_invalid",
                    "The transport must be stdio or http.",
                ));
            }
        };
        let server = ServerEntry {
            id: entry.id,
            name: entry.name,
            transport,
            command: entry.command,
            args: entry.args,
            env: entry.env,
            url: entry.url,
            headers: entry.headers,
            enabled: entry.enabled,
        };
        server.validate()?;
        if !ids.insert(server.id.clone()) {
            return Err(invalid("duplicate_id", "Two servers share an id."));
        }
        servers.push(server);
    }
    Ok(servers)
}

fn write_config(path: &Path, servers: &[ServerEntry]) -> Result<(), ConfigError> {
    let file = McpFile {
        server: servers.iter().map(ServerFileEntry::from).collect(),
    };
    let encoded = toml::to_string_pretty(&file)
        .map_err(|_| invalid("config_write", "mcp.toml could not be encoded."))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| {
            invalid(
                "config_write",
                "The config directory could not be prepared.",
            )
        })?;
    }
    let temporary = path.with_extension("toml.tmp");
    std::fs::write(&temporary, encoded.as_bytes())
        .map_err(|_| invalid("config_write", "mcp.toml could not be written."))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600))
            .map_err(|_| invalid("config_write", "mcp.toml could not be secured to 0600."))?;
    }
    std::fs::rename(&temporary, path)
        .map_err(|_| invalid("config_write", "mcp.toml could not be replaced."))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stdio_entry(id: &str) -> ServerEntry {
        ServerEntry {
            id: id.into(),
            name: "Local notes".into(),
            transport: Transport::Stdio,
            command: Some("uvx".into()),
            args: vec!["mcp-server-notes".into()],
            env: BTreeMap::from([("NOTES_DIR".into(), "/Users/me/notes".into())]),
            url: None,
            headers: BTreeMap::new(),
            enabled: true,
        }
    }

    fn http_entry(id: &str) -> ServerEntry {
        ServerEntry {
            id: id.into(),
            name: "Issue tracker".into(),
            transport: Transport::Http,
            command: None,
            args: Vec::new(),
            env: BTreeMap::new(),
            url: Some("https://mcp.example.com/mcp".into()),
            headers: BTreeMap::from([("Authorization".into(), "Bearer secret-token".into())]),
            enabled: false,
        }
    }

    #[test]
    fn valid_stdio_and_http_servers_round_trip() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("mcp.toml");
        let mut config = McpConfig::load(path.clone()).unwrap();
        config.upsert(stdio_entry("local-notes")).unwrap();
        config.upsert(http_entry("issues")).unwrap();
        assert_eq!(config.servers().len(), 2);

        let reloaded = McpConfig::load(path.clone()).unwrap();
        assert_eq!(reloaded.servers(), config.servers());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "mcp.toml is private");
        }
    }

    #[test]
    fn duplicate_and_malformed_ids_are_refused() {
        let directory = tempfile::tempdir().unwrap();
        let mut config = McpConfig::load(directory.path().join("mcp.toml")).unwrap();
        config.upsert(stdio_entry("notes")).unwrap();
        // A second entry with the same id replaces; uniqueness is checked when
        // the file itself is read.
        let duplicate = "[[server]]\nid='notes'\nname='A'\ntransport='stdio'\ncommand='uvx'\nenabled=true\n\
             [[server]]\nid='notes'\nname='B'\ntransport='stdio'\ncommand='uvx'\nenabled=true\n";
        std::fs::write(directory.path().join("mcp.toml"), duplicate).unwrap();
        let error = McpConfig::load(directory.path().join("mcp.toml")).unwrap_err();
        assert_eq!(error.code, "duplicate_id");

        for id in ["", "Notes", "a.b", "a/b", &"a".repeat(65)] {
            let mut entry = stdio_entry("ok");
            entry.id = id.into();
            assert!(entry.validate().is_err(), "{id} should be refused");
        }
    }

    #[test]
    fn a_stdio_server_needs_a_command_and_a_valid_environment() {
        let mut entry = stdio_entry("notes");
        entry.command = None;
        assert_eq!(entry.validate().unwrap_err().code, "command_missing");
        entry.command = Some("   ".into());
        assert_eq!(entry.validate().unwrap_err().code, "invalid_command");
        entry.command = Some("uvx".into());
        for key in ["notes_dir", "9NOTES", "NOTES-DIR", ""] {
            let mut bad = entry.clone();
            bad.env = BTreeMap::from([(key.into(), "x".into())]);
            assert!(bad.validate().is_err(), "{key} should be refused");
        }
        let mut bad = entry.clone();
        bad.args = vec!["a".repeat(MAX_ARG_LEN + 1)];
        assert!(bad.validate().is_err());
        let mut bad = entry.clone();
        bad.url = Some("https://example.com/mcp".into());
        assert_eq!(bad.validate().unwrap_err().code, "transport_mismatch");
    }

    #[test]
    fn plain_http_is_loopback_only_and_urls_carry_no_secrets() {
        let mut entry = http_entry("issues");
        for url in [
            "http://mcp.example.com/mcp",
            "http://192.168.1.5:8080/mcp",
            "ftp://127.0.0.1:8080/mcp",
            "http://127.0.0.1/mcp",
            "https://user:pass@example.com/mcp",
            "https://example.com/mcp?token=abc",
        ] {
            entry.url = Some(url.into());
            assert!(entry.validate().is_err(), "{url} should be refused");
        }
        entry.url = Some("http://127.0.0.1:8080/mcp".into());
        entry.validate().unwrap();
        entry.url = Some("https://mcp.example.com/mcp".into());
        entry.validate().unwrap();
        entry.headers = BTreeMap::from([("Host".into(), "evil".into())]);
        assert_eq!(entry.validate().unwrap_err().code, "header_reserved");
        entry.headers = BTreeMap::from([("Authorization".into(), "bad\r\nvalue".into())]);
        assert!(entry.validate().is_err());
        entry.headers = BTreeMap::from([("Authorization".into(), "Bearer ok".into())]);
        entry.validate().unwrap();
    }

    #[test]
    fn eight_servers_are_the_ceiling() {
        let directory = tempfile::tempdir().unwrap();
        let mut config = McpConfig::load(directory.path().join("mcp.toml")).unwrap();
        for index in 0..MAX_MCP_SERVERS {
            config
                .upsert(stdio_entry(&format!("server-{index}")))
                .unwrap();
        }
        let error = config.upsert(stdio_entry("server-8")).unwrap_err();
        assert_eq!(error.code, "too_many_servers");
        assert_eq!(config.servers().len(), MAX_MCP_SERVERS);
    }

    #[test]
    fn one_server_can_be_toggled_and_removed() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("mcp.toml");
        let mut config = McpConfig::load(path.clone()).unwrap();
        config.upsert(http_entry("issues")).unwrap();
        let mut enabled = http_entry("issues");
        enabled.enabled = true;
        config.upsert(enabled).unwrap();
        assert!(
            McpConfig::load(path.clone())
                .unwrap()
                .get("issues")
                .unwrap()
                .enabled
        );
        assert!(config.remove("issues").unwrap());
        assert!(!config.remove("issues").unwrap());
        assert!(McpConfig::load(path).unwrap().servers().is_empty());
    }

    #[test]
    fn secrets_are_redacted_in_every_representation() {
        let entry = http_entry("issues");
        let debug = format!("{entry:?}");
        assert!(!debug.contains("secret-token"), "{debug}");
        let summary = serde_json::to_string(&ServerSummary::new(&entry)).unwrap();
        assert!(!summary.contains("secret-token"), "{summary}");
        assert!(summary.contains("\"has_headers\":true"));
        assert!(!summary.contains("Authorization"));
        let stdio = stdio_entry("notes");
        let debug = format!("{stdio:?}");
        assert!(!debug.contains("/Users/me/notes"), "{debug}");
        let summary = serde_json::to_string(&ServerSummary::new(&stdio)).unwrap();
        assert!(!summary.contains("/Users/me/notes"), "{summary}");
        assert!(summary.contains("\"has_env\":true"));
    }

    #[test]
    fn a_toml_parse_error_never_echoes_the_source_line() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("mcp.toml");
        std::fs::write(
            &path,
            "[[server]]\nid = 'notes'\nheaders = { Authorization = \"Bearer hidden-secret\" }\n---",
        )
        .unwrap();
        let error = McpConfig::load(path).unwrap_err();
        assert_eq!(error.code, "config_invalid");
        assert!(
            !error.message.contains("hidden-secret"),
            "{}",
            error.message
        );
    }

    #[test]
    fn a_missing_file_is_an_empty_configuration() {
        let directory = tempfile::tempdir().unwrap();
        let config = McpConfig::load(directory.path().join("absent.toml")).unwrap();
        assert!(config.servers().is_empty());
    }
}
