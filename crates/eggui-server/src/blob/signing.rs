//! H014: AWS Signature Version 4 for S3-compatible object storage.
//!
//! The AWS SDK for Rust currently requires a newer compiler than this
//! workspace supports, so the S3 backend signs its own requests against the
//! published Signature Version 4 specification instead of pulling a
//! dependency that cannot be built here. The specification is small and
//! fixed: a canonical request, a string to sign, a derived signing key and
//! one `Authorization` header.
//!
//! What is signed matters as much as how. The signed headers include
//! `host`, the timestamp and the payload hash, so a request cannot be
//! replayed against another host or with different bytes. The payload hash
//! is the SHA-256 of the body, so a tampered body fails the signature
//! check at the service.
//!
//! The credentials never leave this module in a message, a log or an
//! error.

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

/// The credentials a bucket is reached with.
#[derive(Clone)]
pub struct Credentials {
    /// The access key id.
    pub access_key_id: String,
    /// The secret access key.
    pub secret_access_key: String,
}

impl std::fmt::Debug for Credentials {
    /// Never prints the secret.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Credentials")
            .field("access_key_id", &self.access_key_id)
            .field("secret_access_key", &"<redacted>")
            .finish()
    }
}

/// The algorithm name in the `Authorization` header.
pub const ALGORITHM: &str = "AWS4-HMAC-SHA256";

/// The service name this module signs for.
pub const SERVICE: &str = "s3";

/// Percent-encode one value for a canonical request.
///
/// The unreserved set of RFC 3986 is kept as it is, a space becomes
/// `%20` rather than `+`, and every other byte becomes uppercase
/// percent-encoded hex.
pub fn uri_encode(value: &str, keep_slash: bool) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(*byte as char)
            }
            b'/' if keep_slash => encoded.push('/'),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// The canonical query string of a request.
///
/// The parameters are sorted by name and then by value, and each name and
/// value is percent-encoded.
pub fn canonical_query(query: &[(String, String)]) -> String {
    let mut parameters: Vec<(String, String)> = query
        .iter()
        .map(|(name, value)| (uri_encode(name, false), uri_encode(value, false)))
        .collect();
    parameters.sort();
    parameters
        .into_iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("&")
}

/// The SHA-256 of some bytes, lowercase hex.
pub fn hex_sha256(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Trim a header value and collapse the runs of spaces inside it.
fn normalize_header_value(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The canonical headers and the list of signed header names.
///
/// Every header name is lowercased, the values are trimmed, and the whole
/// set is sorted by name, which is what the specification asks for.
fn canonical_headers(headers: &[(String, String)]) -> (String, String) {
    let mut normalized: Vec<(String, String)> = headers
        .iter()
        .map(|(name, value)| (name.to_ascii_lowercase(), normalize_header_value(value)))
        .collect();
    normalized.sort_by(|left, right| left.0.cmp(&right.0));
    let names = normalized
        .iter()
        .map(|(name, _)| name.clone())
        .collect::<Vec<_>>()
        .join(";");
    let body = normalized
        .iter()
        .map(|(name, value)| format!("{name}:{value}\n"))
        .collect::<Vec<_>>()
        .join("");
    (body, names)
}

/// The signing key for one day, region and service.
fn signing_key(secret: &str, stamp: &str, region: &str, service: &str) -> Vec<u8> {
    // The secret is prefixed with "AWS4" before the first HMAC. That prefix
    // is part of the specification, not a detail: the service derives the
    // same key, so a signature made without it never matches.
    let mut key = HmacSha256::new_from_slice(format!("AWS4{secret}").as_bytes())
        .expect("an HMAC accepts any key");
    key.update(stamp.as_bytes());
    let dated = key.finalize().into_bytes();
    let mut key = HmacSha256::new_from_slice(&dated).expect("an HMAC accepts any key");
    key.update(region.as_bytes());
    let regional = key.finalize().into_bytes();
    let mut key = HmacSha256::new_from_slice(&regional).expect("an HMAC accepts any key");
    key.update(service.as_bytes());
    let service_key = key.finalize().into_bytes();
    let mut key = HmacSha256::new_from_slice(&service_key).expect("an HMAC accepts any key");
    key.update(b"aws4_request");
    key.finalize().into_bytes().to_vec()
}

/// The hex HMAC-SHA256 of one message under one key.
fn hex_hmac(key: &[u8], message: &str) -> String {
    let mut mac = HmacSha256::new_from_slice(key).expect("an HMAC accepts any key");
    mac.update(message.as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// One request to sign.
#[derive(Debug, Clone)]
pub struct SignRequest {
    /// The HTTP method, upper case.
    pub method: String,
    /// The host the request goes to, without a scheme.
    pub host: String,
    /// The path, starting with a slash and not yet encoded.
    pub path: String,
    /// The query parameters, in any order.
    pub query: Vec<(String, String)>,
    /// The headers to sign, besides the ones added here.
    pub headers: Vec<(String, String)>,
    /// The body, which may be empty.
    pub body: Vec<u8>,
}

impl SignRequest {
    /// Build a request.
    pub fn new(
        method: &str,
        host: &str,
        path: &str,
        query: Vec<(String, String)>,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    ) -> Self {
        Self {
            method: method.to_ascii_uppercase(),
            host: host.to_owned(),
            path: path.to_owned(),
            query,
            headers,
            body,
        }
    }
}

/// Sign a request whose in-memory body is available to hash.
pub fn sign(
    request: &SignRequest,
    credentials: &Credentials,
    region: &str,
    service: &str,
    timestamp: &str,
) -> Result<Vec<(String, String)>, String> {
    let payload_hash = hex_sha256(&request.body);
    sign_with_payload_hash(
        request,
        credentials,
        region,
        service,
        timestamp,
        &payload_hash,
    )
}

/// Sign a request using a digest computed incrementally from a staged file.
pub fn sign_payload_hash(
    request: &SignRequest,
    credentials: &Credentials,
    region: &str,
    service: &str,
    timestamp: &str,
    payload_hash: &str,
) -> Result<Vec<(String, String)>, String> {
    if payload_hash.len() != 64
        || !payload_hash
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err("the signing payload hash is not lowercase SHA-256 hex".into());
    }
    sign_with_payload_hash(
        request,
        credentials,
        region,
        service,
        timestamp,
        payload_hash,
    )
}

fn sign_with_payload_hash(
    request: &SignRequest,
    credentials: &Credentials,
    region: &str,
    service: &str,
    timestamp: &str,
    payload_hash: &str,
) -> Result<Vec<(String, String)>, String> {
    // The timestamp is "YYYYMMDDTHHMMSSZ" and the day is its first eight
    // characters.
    if timestamp.len() != 16 || !timestamp.ends_with('Z') {
        return Err("the signing timestamp is not an ISO 8601 basic instant".into());
    }
    let stamp = &timestamp[..8];

    let payload_hash = payload_hash.to_owned();

    let mut headers = request.headers.clone();
    headers.push(("host".to_owned(), request.host.clone()));
    headers.push(("x-amz-date".to_owned(), timestamp.to_owned()));
    headers.push(("x-amz-content-sha256".to_owned(), payload_hash.clone()));

    let (canonical_header_block, signed_headers) = canonical_headers(&headers);

    // The canonical URI is the path encoded once, with the slashes kept.
    let canonical_uri = uri_encode(&request.path, true);
    let canonical_request = format!(
        "{}\n{}\n{}\n{}\n{}\n{}",
        request.method,
        canonical_uri,
        canonical_query(&request.query),
        canonical_header_block,
        signed_headers,
        payload_hash
    );

    let scope = format!("{stamp}/{region}/{service}/aws4_request");
    let string_to_sign = format!(
        "{ALGORITHM}\n{timestamp}\n{scope}\n{}",
        hex_sha256(canonical_request.as_bytes())
    );

    let key = signing_key(&credentials.secret_access_key, stamp, region, service);
    let signature = hex_hmac(&key, &string_to_sign);

    let authorization = format!(
        "{ALGORITHM} Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
        credentials.access_key_id
    );

    Ok(vec![
        ("x-amz-date".to_owned(), timestamp.to_owned()),
        ("x-amz-content-sha256".to_owned(), payload_hash),
        ("authorization".to_owned(), authorization),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn credentials() -> Credentials {
        Credentials {
            access_key_id: "AKIAIOSFODNN7EXAMPLE".to_owned(),
            secret_access_key: "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY".to_owned(),
        }
    }

    #[test]
    fn the_signing_key_matches_the_published_aws_vector() {
        // The "AWS4" prefix on the secret is the step a service repeats, so a
        // key derived without it produces a signature no service accepts.
        // This is the key the AWS documentation publishes for its example
        // credentials, date, region and service.
        let key = super::signing_key(
            "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY",
            "20150830",
            "us-east-1",
            "iam",
        );
        let hex = key
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        assert_eq!(
            hex,
            "c4afb1cc5771d871763a393e44b703571b55cc28424d1a5e86da6ed3c154a4b9"
        );
    }

    #[test]
    fn a_signed_request_matches_the_reference_signature() {
        // The signature an independent implementation of the specification
        // produces for this request. It pins the canonical request layout
        // and the key derivation together.
        let request = SignRequest::new(
            "PUT",
            "examplebucket.s3.amazonaws.com",
            "/bucket/accounts/a/attachments/abc",
            Vec::new(),
            vec![(
                "content-type".to_owned(),
                "application/octet-stream".to_owned(),
            )],
            b"hello".to_vec(),
        );
        let signed = sign(
            &request,
            &credentials(),
            "us-east-1",
            SERVICE,
            "20261212T000000Z",
        )
        .unwrap();
        let authorization = signed
            .iter()
            .find(|(name, _)| name == "authorization")
            .unwrap();
        assert_eq!(
            authorization.1,
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20261212/us-east-1/s3/aws4_request, SignedHeaders=content-type;host;x-amz-content-sha256;x-amz-date, Signature=57fb361a5706150ec151c2e9a8a2c9551330d66eab1adb605b96daeaff8bfb42"
        );
    }

    #[test]
    fn the_secret_is_never_printed() {
        let text = format!("{:?}", credentials());
        assert!(text.contains("AKIAIOSFODNN7EXAMPLE"));
        assert!(!text.contains("wJalrXUtnFEMI"));
        assert!(text.contains("redacted"));
    }

    #[test]
    fn a_value_is_encoded_once_with_the_unreserved_set_kept() {
        assert_eq!(uri_encode("a b", false), "a%20b");
        assert_eq!(uri_encode("a/b", false), "a%2Fb");
        assert_eq!(uri_encode("a/b", true), "a/b");
        assert_eq!(uri_encode("~-._", false), "~-._");
        assert_eq!(uri_encode("/", false), "%2F");
    }

    #[test]
    fn the_query_is_sorted_by_name_and_then_value() {
        let query = vec![
            ("prefix".to_owned(), "accounts/a/".to_owned()),
            ("continuation-token".to_owned(), "abc".to_owned()),
            ("max-keys".to_owned(), "100".to_owned()),
        ];
        assert_eq!(
            canonical_query(&query),
            "continuation-token=abc&max-keys=100&prefix=accounts%2Fa%2F"
        );
    }

    #[test]
    fn the_headers_are_lower_cased_trimmed_and_sorted() {
        let headers = vec![
            ("Range".to_owned(), " bytes=0-9 ".to_owned()),
            ("Host".to_owned(), "example.test".to_owned()),
        ];
        let (block, names) = canonical_headers(&headers);
        assert_eq!(names, "host;range");
        assert_eq!(block, "host:example.test\nrange:bytes=0-9\n");
    }

    #[test]
    fn the_signature_is_stable_for_the_same_request() {
        let request = SignRequest::new(
            "PUT",
            "127.0.0.1:9000",
            "/bucket/accounts/a/attachments/abc",
            Vec::new(),
            vec![(
                "content-type".to_owned(),
                "application/octet-stream".to_owned(),
            )],
            b"hello".to_vec(),
        );
        let first = sign(
            &request,
            &credentials(),
            "us-east-1",
            SERVICE,
            "20261212T000000Z",
        )
        .unwrap();
        let second = sign(
            &request,
            &credentials(),
            "us-east-1",
            SERVICE,
            "20261212T000000Z",
        )
        .unwrap();
        assert_eq!(first, second);
        let authorization = first
            .iter()
            .find(|(name, _)| name == "authorization")
            .unwrap();
        assert!(authorization.1.starts_with(
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20261212/us-east-1/s3/aws4_request"
        ));
        assert!(
            authorization
                .1
                .contains("SignedHeaders=content-type;host;x-amz-content-sha256;x-amz-date")
        );
    }

    #[test]
    fn a_changed_body_changes_the_signature() {
        let mut request = SignRequest::new(
            "PUT",
            "127.0.0.1:9000",
            "/bucket/accounts/a/attachments/abc",
            Vec::new(),
            Vec::new(),
            b"hello".to_vec(),
        );
        let before = sign(
            &request,
            &credentials(),
            "us-east-1",
            SERVICE,
            "20261212T000000Z",
        )
        .unwrap();
        request.body = b"hello!".to_vec();
        let after = sign(
            &request,
            &credentials(),
            "us-east-1",
            SERVICE,
            "20261212T000000Z",
        )
        .unwrap();
        assert_ne!(before, after);
    }

    #[test]
    fn a_malformed_timestamp_is_refused() {
        let request = SignRequest::new(
            "GET",
            "127.0.0.1:9000",
            "/bucket",
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        assert!(sign(&request, &credentials(), "us-east-1", SERVICE, "2026-12-12").is_err());
    }
}
