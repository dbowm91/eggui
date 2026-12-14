//! H014: the S3-compatible blob backend.
//!
//! Requests use path-style S3 REST endpoints and the local SigV4 signer.

use std::{collections::HashSet, path::Path, time::Duration};

use tokio_util::io::ReaderStream;

use async_trait::async_trait;
use quick_xml::{Reader, events::Event};
use reqwest::{
    Method, Response, StatusCode,
    header::{CONTENT_LENGTH, CONTENT_RANGE, HOST, HeaderMap, HeaderName, HeaderValue},
};
use url::Url;

use super::{
    BlobError, BlobStore, ByteRange, ObjectStat, key_hash, key_is_valid, sha256_hex,
    signing::{self, Credentials, SignRequest},
};

/// How the S3 backend reaches its bucket.
#[derive(Clone)]
pub struct S3Config {
    /// The bucket the objects live in.
    pub bucket: String,
    /// The region the bucket lives in.
    pub region: String,
    /// The endpoint, for an S3-compatible service that is not AWS.
    pub endpoint: Option<String>,
    /// Optional static access key id.
    pub access_key_id: Option<String>,
    /// Optional static secret access key.
    pub secret_access_key: Option<String>,
}

impl std::fmt::Debug for S3Config {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("S3Config")
            .field("bucket", &self.bucket)
            .field("region", &self.region)
            .field("endpoint", &debug_endpoint(self))
            .finish_non_exhaustive()
    }
}

impl S3Config {
    /// Build a configuration for a bucket.
    pub fn new(bucket: impl Into<String>, region: impl Into<String>) -> Self {
        Self {
            bucket: bucket.into(),
            region: region.into(),
            endpoint: None,
            access_key_id: None,
            secret_access_key: None,
        }
    }
}

/// A blob store over an S3-compatible bucket.
pub struct S3BlobStore {
    config: S3Config,
    http: reqwest::Client,
}

impl std::fmt::Debug for S3BlobStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("S3BlobStore")
            .field("bucket", &self.config.bucket)
            .field("endpoint", &debug_endpoint(&self.config))
            .finish()
    }
}

impl S3BlobStore {
    /// Build a store for one bucket with an existing HTTP client.
    pub fn new(config: S3Config, http: reqwest::Client) -> Self {
        Self { config, http }
    }

    /// Build a store with a configured HTTP client.
    pub fn connect(config: S3Config) -> Result<Self, BlobError> {
        if config.access_key_id.is_some() != config.secret_access_key.is_some() {
            return Err(BlobError::Invalid(format!(
                "S3 connect configuration is invalid for bucket {}",
                config.bucket
            )));
        }
        endpoint_parts(&config).map_err(|_| {
            BlobError::Invalid(format!(
                "S3 connect endpoint is invalid for bucket {}",
                config.bucket
            ))
        })?;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| {
                BlobError::Backend(format!("S3 connect failed for bucket {}", config.bucket))
            })?;
        Ok(Self::new(config, http))
    }

    fn backend_error(&self, operation: &str) -> BlobError {
        BlobError::Backend(format!(
            "S3 {operation} failed for bucket {}",
            self.config.bucket
        ))
    }

    fn invalid_error(&self, operation: &str) -> BlobError {
        BlobError::Invalid(format!(
            "S3 {operation} request is invalid for bucket {}",
            self.config.bucket
        ))
    }

    fn not_found_error(&self, operation: &str) -> BlobError {
        BlobError::NotFound(format!(
            "S3 {operation} found no object in bucket {}",
            self.config.bucket
        ))
    }

    /// The error a failed request reports.
    ///
    /// The status and the code the service named are kept, because a
    /// signature mismatch, a missing bucket and a refused key all look the
    /// same from the outside and need different answers from an operator.
    async fn failure(&self, operation: &str, response: Response) -> BlobError {
        let status = response.status();
        if status == StatusCode::NOT_FOUND {
            return self.not_found_error(operation);
        }
        let body = response.text().await.unwrap_or_default();
        let code = error_code(&body);
        if code.is_empty() {
            BlobError::Backend(format!(
                "S3 {operation} failed for bucket {} with status {status}",
                self.config.bucket
            ))
        } else {
            BlobError::Backend(format!(
                "S3 {operation} failed for bucket {} with status {status} ({code})",
                self.config.bucket
            ))
        }
    }

    fn credentials(&self, operation: &str) -> Result<Option<Credentials>, BlobError> {
        let configured = match (
            self.config.access_key_id.as_deref(),
            self.config.secret_access_key.as_deref(),
        ) {
            (Some(access_key_id), Some(secret_access_key)) => {
                Some((access_key_id.to_owned(), secret_access_key.to_owned()))
            }
            (None, None) => {
                let access_key_id = std::env::var("AWS_ACCESS_KEY_ID")
                    .ok()
                    .filter(|value| !value.is_empty());
                let secret_access_key = std::env::var("AWS_SECRET_ACCESS_KEY")
                    .ok()
                    .filter(|value| !value.is_empty());
                match (access_key_id, secret_access_key) {
                    (Some(access_key_id), Some(secret_access_key)) => {
                        Some((access_key_id, secret_access_key))
                    }
                    (None, None) => None,
                    _ => return Err(self.invalid_error(operation)),
                }
            }
            _ => return Err(self.invalid_error(operation)),
        };
        Ok(
            configured.map(|(access_key_id, secret_access_key)| Credentials {
                access_key_id,
                secret_access_key,
            }),
        )
    }

    #[allow(clippy::too_many_arguments)]
    async fn send(
        &self,
        operation: &str,
        method: Method,
        raw_path: &str,
        encoded_path: &str,
        query: Vec<(String, String)>,
        headers: Vec<(String, String)>,
        body: &[u8],
    ) -> Result<Response, BlobError> {
        let mut headers = headers;
        // The HTTP client adds an `accept` header to every request. A
        // service that checks the signature refuses a request that carries a
        // header the signature does not cover, so the header is signed as
        // well as sent.
        if !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
        {
            headers.push(("accept".to_owned(), "*/*".to_owned()));
        }
        let endpoint = endpoint_parts(&self.config).map_err(|_| self.invalid_error(operation))?;
        let url = build_request_url(&endpoint, encoded_path, &query)
            .map_err(|_| self.invalid_error(operation))?;
        let mut request_headers = HeaderMap::new();
        request_headers.insert(
            HOST,
            HeaderValue::from_str(&endpoint.authority)
                .map_err(|_| self.invalid_error(operation))?,
        );

        if let Some(credentials) = self.credentials(operation)? {
            let request = SignRequest::new(
                method.as_str(),
                &endpoint.authority,
                raw_path,
                query,
                headers.clone(),
                body.to_vec(),
            );
            let timestamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
            let signed = signing::sign(
                &request,
                &credentials,
                &self.config.region,
                signing::SERVICE,
                &timestamp,
            )
            .map_err(|_| self.backend_error(operation))?;
            for (name, value) in signed {
                insert_header(&mut request_headers, &name, &value)
                    .map_err(|_| self.invalid_error(operation))?;
            }
        }
        for (name, value) in headers {
            insert_header(&mut request_headers, &name, &value)
                .map_err(|_| self.invalid_error(operation))?;
        }

        self.http
            .request(method, url)
            .headers(request_headers)
            .body(body.to_vec())
            .send()
            .await
            .map_err(|_| self.backend_error(operation))
    }

    #[allow(clippy::too_many_arguments)]
    async fn send_file(
        &self,
        operation: &str,
        method: Method,
        raw_path: &str,
        encoded_path: &str,
        path: &Path,
        len: u64,
        payload_hash: &str,
        mut headers: Vec<(String, String)>,
    ) -> Result<Response, BlobError> {
        if !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
        {
            headers.push(("accept".to_owned(), "*/*".to_owned()));
        }
        headers.push(("content-length".to_owned(), len.to_string()));
        let endpoint = endpoint_parts(&self.config).map_err(|_| self.invalid_error(operation))?;
        let url = build_request_url(&endpoint, encoded_path, &[])
            .map_err(|_| self.invalid_error(operation))?;
        let mut request_headers = HeaderMap::new();
        request_headers.insert(
            HOST,
            HeaderValue::from_str(&endpoint.authority)
                .map_err(|_| self.invalid_error(operation))?,
        );

        if let Some(credentials) = self.credentials(operation)? {
            let request = SignRequest::new(
                method.as_str(),
                &endpoint.authority,
                raw_path,
                Vec::new(),
                headers.clone(),
                Vec::new(),
            );
            let timestamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
            let signed = signing::sign_payload_hash(
                &request,
                &credentials,
                &self.config.region,
                signing::SERVICE,
                &timestamp,
                payload_hash,
            )
            .map_err(|_| self.backend_error(operation))?;
            for (name, value) in signed {
                insert_header(&mut request_headers, &name, &value)
                    .map_err(|_| self.invalid_error(operation))?;
            }
        }
        for (name, value) in headers {
            insert_header(&mut request_headers, &name, &value)
                .map_err(|_| self.invalid_error(operation))?;
        }
        request_headers.insert(
            CONTENT_LENGTH,
            HeaderValue::from_str(&len.to_string()).map_err(|_| self.invalid_error(operation))?,
        );

        let file = tokio::fs::File::open(path)
            .await
            .map_err(|error| BlobError::Io(error.to_string()))?;
        let body = reqwest::Body::wrap_stream(ReaderStream::new(file));
        self.http
            .request(method, url)
            .headers(request_headers)
            .body(body)
            .send()
            .await
            .map_err(|_| self.backend_error(operation))
    }

    async fn download(
        &self,
        key: &str,
        operation: &str,
        range: Option<ByteRange>,
    ) -> Result<(Vec<u8>, Option<String>), BlobError> {
        validate_key(key)?;
        if range.is_some_and(|range| range.end < range.start) {
            return Err(self.invalid_error(operation));
        }
        let raw_path = raw_object_path(&self.config.bucket, key);
        let encoded_path = object_path(&self.config.bucket, key);
        let headers = range
            .map(|range| {
                vec![(
                    "range".to_owned(),
                    format!("bytes={}-{}", range.start, range.end),
                )]
            })
            .unwrap_or_default();
        let response = self
            .send(
                operation,
                Method::GET,
                &raw_path,
                &encoded_path,
                Vec::new(),
                headers,
                &[],
            )
            .await?;
        let status = response.status();
        if range.is_some() && status == StatusCode::RANGE_NOT_SATISFIABLE {
            return Err(self.invalid_error(operation));
        }
        if status == StatusCode::NOT_FOUND {
            return Err(self.not_found_error(operation));
        }
        let expected_status = if range.is_some() {
            StatusCode::PARTIAL_CONTENT
        } else {
            StatusCode::OK
        };
        if status != expected_status {
            if range.is_some() && status.is_success() {
                return Err(self.invalid_error(operation));
            }
            return Err(self.failure(operation, response).await);
        }

        if let Some(range) = range
            && let Some(content_range) = response.headers().get(CONTENT_RANGE)
        {
            let expected = format!("bytes {}-{}/", range.start, range.end);
            if !content_range
                .to_str()
                .is_ok_and(|value| value.starts_with(&expected))
            {
                return Err(self.invalid_error(operation));
            }
        }
        let sha256 = response
            .headers()
            .get("x-amz-meta-sha256")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let bytes = response
            .bytes()
            .await
            .map_err(|_| self.backend_error(operation))?
            .to_vec();
        if let Some(range) = range
            && bytes.len() as u64 != range.len()
        {
            return Err(self.invalid_error(operation));
        }
        Ok((bytes, sha256))
    }
}

#[async_trait]
impl BlobStore for S3BlobStore {
    async fn put(&self, key: &str, bytes: &[u8], sha256: &str) -> Result<ObjectStat, BlobError> {
        validate_key(key)?;
        let actual = sha256_hex(bytes);
        let expected_key_hash = key_hash(key).expect("validated S3 key has a hash");
        if sha256 != actual {
            return Err(BlobError::HashMismatch {
                key: key.to_owned(),
                expected: sha256.to_owned(),
                actual,
            });
        }
        if expected_key_hash != actual {
            return Err(BlobError::HashMismatch {
                key: key.to_owned(),
                expected: expected_key_hash.to_owned(),
                actual,
            });
        }

        let response = self
            .send(
                "put",
                Method::PUT,
                &raw_object_path(&self.config.bucket, key),
                &object_path(&self.config.bucket, key),
                Vec::new(),
                vec![("x-amz-meta-sha256".to_owned(), actual.clone())],
                bytes,
            )
            .await?;
        if response.status() != StatusCode::OK {
            return Err(self.failure("put", response).await);
        }
        Ok(ObjectStat {
            key: key.to_owned(),
            bytes: bytes.len() as u64,
            sha256: Some(actual),
        })
    }

    async fn put_file(
        &self,
        key: &str,
        path: &Path,
        sha256: &str,
        len: u64,
    ) -> Result<ObjectStat, BlobError> {
        validate_key(key)?;
        let expected_key_hash = key_hash(key).expect("validated S3 key has a hash");
        if expected_key_hash != sha256 {
            return Err(BlobError::HashMismatch {
                key: key.to_owned(),
                expected: expected_key_hash.to_owned(),
                actual: sha256.to_owned(),
            });
        }
        let (actual, actual_len) = super::sha256_file(path).await?;
        if actual_len != len {
            return Err(BlobError::Invalid("staged blob length changed".to_owned()));
        }
        if actual != sha256 {
            return Err(BlobError::HashMismatch {
                key: key.to_owned(),
                expected: sha256.to_owned(),
                actual,
            });
        }
        let response = self
            .send_file(
                "put",
                Method::PUT,
                &raw_object_path(&self.config.bucket, key),
                &object_path(&self.config.bucket, key),
                path,
                len,
                sha256,
                vec![("x-amz-meta-sha256".to_owned(), sha256.to_owned())],
            )
            .await?;
        if response.status() != StatusCode::OK {
            return Err(self.failure("put", response).await);
        }
        Ok(ObjectStat {
            key: key.to_owned(),
            bytes: len,
            sha256: Some(sha256.to_owned()),
        })
    }

    async fn get(&self, key: &str) -> Result<Vec<u8>, BlobError> {
        self.download(key, "get", None)
            .await
            .map(|(bytes, _)| bytes)
    }

    async fn get_verified(&self, key: &str) -> Result<Vec<u8>, BlobError> {
        let (bytes, metadata_hash) = self.download(key, "get_verified", None).await?;
        let expected = key_hash(key).expect("validated S3 key has a hash");
        let actual = sha256_hex(&bytes);
        if actual != expected {
            return Err(BlobError::HashMismatch {
                key: key.to_owned(),
                expected: expected.to_owned(),
                actual,
            });
        }
        if let Some(metadata_hash) = metadata_hash
            && metadata_hash != actual
        {
            return Err(BlobError::HashMismatch {
                key: key.to_owned(),
                expected: metadata_hash,
                actual,
            });
        }
        Ok(bytes)
    }

    async fn get_range(&self, key: &str, range: ByteRange) -> Result<Vec<u8>, BlobError> {
        self.download(key, "get_range", Some(range))
            .await
            .map(|(bytes, _)| bytes)
    }

    async fn delete(&self, key: &str) -> Result<bool, BlobError> {
        validate_key(key)?;
        let raw_path = raw_object_path(&self.config.bucket, key);
        let encoded_path = object_path(&self.config.bucket, key);
        let head = self
            .send(
                "delete",
                Method::HEAD,
                &raw_path,
                &encoded_path,
                Vec::new(),
                Vec::new(),
                &[],
            )
            .await?;
        if head.status() == StatusCode::NOT_FOUND {
            return Ok(false);
        }
        if head.status() != StatusCode::OK {
            return Err(self.failure("delete", head).await);
        }
        let response = self
            .send(
                "delete",
                Method::DELETE,
                &raw_path,
                &encoded_path,
                Vec::new(),
                Vec::new(),
                &[],
            )
            .await?;
        let status = response.status();
        match status {
            StatusCode::NO_CONTENT => Ok(true),
            StatusCode::NOT_FOUND => Ok(false),
            _ => Err(self.failure("delete", response).await),
        }
    }

    async fn stat(&self, key: &str) -> Result<ObjectStat, BlobError> {
        validate_key(key)?;
        let response = self
            .send(
                "stat",
                Method::HEAD,
                &raw_object_path(&self.config.bucket, key),
                &object_path(&self.config.bucket, key),
                Vec::new(),
                Vec::new(),
                &[],
            )
            .await?;
        if response.status() != StatusCode::OK {
            return Err(self.failure("stat", response).await);
        }
        let bytes = response
            .headers()
            .get(CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok())
            .ok_or_else(|| self.backend_error("stat"))?;
        let sha256 = response
            .headers()
            .get("x-amz-meta-sha256")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        Ok(ObjectStat {
            key: key.to_owned(),
            bytes,
            sha256,
        })
    }

    async fn list_prefix(&self, prefix: &str) -> Result<Vec<ObjectStat>, BlobError> {
        validate_prefix(prefix).map_err(|_| self.invalid_error("list_prefix"))?;
        let raw_path = raw_bucket_path(&self.config.bucket);
        let encoded_path = bucket_path(&self.config.bucket);
        let mut continuation: Option<String> = None;
        let mut seen_tokens = HashSet::new();
        let mut objects = Vec::new();

        loop {
            let mut query = vec![
                ("list-type".to_owned(), "2".to_owned()),
                ("prefix".to_owned(), prefix.to_owned()),
            ];
            if let Some(token) = &continuation {
                query.push(("continuation-token".to_owned(), token.clone()));
            }
            let response = self
                .send(
                    "list_prefix",
                    Method::GET,
                    &raw_path,
                    &encoded_path,
                    query,
                    Vec::new(),
                    &[],
                )
                .await?;
            if response.status() != StatusCode::OK {
                return Err(self.failure("list_prefix", response).await);
            }
            let body = response
                .bytes()
                .await
                .map_err(|_| self.backend_error("list_prefix"))?;
            let page = parse_list_page(&body).map_err(|_| self.backend_error("list_prefix"))?;
            for object in page.objects {
                if !is_safe_key(&object.key) || !object.key.starts_with(prefix) {
                    return Err(self.backend_error("list_prefix"));
                }
                objects.push(object);
            }
            if !page.truncated {
                break;
            }
            let token = page
                .next_continuation_token
                .filter(|token| !token.is_empty())
                .ok_or_else(|| self.backend_error("list_prefix"))?;
            if !seen_tokens.insert(token.clone()) {
                return Err(self.backend_error("list_prefix"));
            }
            continuation = Some(token);
        }

        objects.sort_by(|left, right| left.key.cmp(&right.key));
        Ok(objects)
    }
}

#[derive(Debug)]
struct EndpointParts {
    scheme: String,
    authority: String,
}

fn endpoint_parts(config: &S3Config) -> Result<EndpointParts, ()> {
    let default_endpoint = format!("https://s3.{}.amazonaws.com", config.region);
    let endpoint = config.endpoint.as_deref().unwrap_or(&default_endpoint);
    let parsed = Url::parse(endpoint).map_err(|_| ())?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || parsed.path() != "/"
    {
        return Err(());
    }
    let mut authority = parsed.host_str().ok_or(())?.to_owned();
    if let Some(port) = parsed.port() {
        authority.push(':');
        authority.push_str(&port.to_string());
    }
    Ok(EndpointParts {
        scheme: parsed.scheme().to_owned(),
        authority,
    })
}

fn debug_endpoint(config: &S3Config) -> Option<String> {
    config.endpoint.as_ref().map(|_| {
        endpoint_parts(config)
            .map(|parts| format!("{}://{}", parts.scheme, parts.authority))
            .unwrap_or_else(|_| "<invalid endpoint>".to_owned())
    })
}

fn build_request_url(
    endpoint: &EndpointParts,
    encoded_path: &str,
    query: &[(String, String)],
) -> Result<Url, ()> {
    let mut target = format!(
        "{}://{}{}",
        endpoint.scheme, endpoint.authority, encoded_path
    );
    let query = signing::canonical_query(query);
    if !query.is_empty() {
        target.push('?');
        target.push_str(&query);
    }
    Url::parse(&target).map_err(|_| ())
}

fn insert_header(headers: &mut HeaderMap, name: &str, value: &str) -> Result<(), ()> {
    let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| ())?;
    let value = HeaderValue::from_str(value).map_err(|_| ())?;
    headers.insert(name, value);
    Ok(())
}

/// The error code the service named in its response body, if any.
///
/// The body is an XML error document whose `Code` element names the
/// failure, for example `SignatureDoesNotMatch` or `NoSuchBucket`.
fn error_code(body: &str) -> String {
    const OPEN: &str = "<Code>";
    const CLOSE: &str = "</Code>";
    let Some(start) = body.find(OPEN) else {
        return String::new();
    };
    let Some(end) = body[start + OPEN.len()..].find(CLOSE) else {
        return String::new();
    };
    body[start + OPEN.len()..start + end].trim().to_owned()
}

fn is_safe_key(key: &str) -> bool {
    !key.is_empty()
        && !key.starts_with('/')
        && !key.contains("..")
        && !key.contains('\\')
        && key_is_valid(key)
}

fn validate_key(key: &str) -> Result<(), BlobError> {
    if is_safe_key(key) {
        Ok(())
    } else {
        Err(BlobError::Invalid("S3 object key is invalid".to_owned()))
    }
}

fn validate_prefix(prefix: &str) -> Result<(), ()> {
    let attachment_root = prefix
        .strip_prefix("accounts/")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(account, rest)| !account.is_empty() && rest == "attachments/");
    if !prefix.is_empty()
        && !prefix.starts_with('/')
        && !prefix.contains("..")
        && !prefix.contains('\\')
        && (key_is_valid(prefix) || attachment_root)
    {
        Ok(())
    } else {
        Err(())
    }
}

fn encode_path_segments(path: &str) -> String {
    path.split('/')
        .map(|segment| signing::uri_encode(segment, false))
        .collect::<Vec<_>>()
        .join("/")
}

fn raw_object_path(bucket: &str, key: &str) -> String {
    format!("/{bucket}/{key}")
}

fn object_path(bucket: &str, key: &str) -> String {
    format!("/{}", encode_path_segments(&format!("{bucket}/{key}")))
}

fn raw_bucket_path(bucket: &str) -> String {
    format!("/{bucket}")
}

fn bucket_path(bucket: &str) -> String {
    format!("/{}", encode_path_segments(bucket))
}

#[derive(Debug)]
struct ListPage {
    objects: Vec<ObjectStat>,
    truncated: bool,
    next_continuation_token: Option<String>,
}

#[derive(Default)]
struct ParsedObject {
    key: String,
    size: Option<String>,
    sha256: String,
    metadata_text: String,
}

fn parse_list_page(xml: &[u8]) -> Result<ListPage, ()> {
    let xml = std::str::from_utf8(xml).map_err(|_| ())?;
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut stack: Vec<String> = Vec::new();
    let mut current: Option<ParsedObject> = None;
    let mut objects = Vec::new();
    let mut truncated = false;
    let mut next_continuation_token = String::new();

    loop {
        match reader.read_event().map_err(|_| ())? {
            Event::Start(element) => {
                let name = element.local_name().as_ref().to_owned();
                if name == "Contents" {
                    current = Some(ParsedObject::default());
                }
                stack.push(name);
            }
            Event::Empty(element) => {
                let name = element.local_name().as_ref().to_owned();
                if name == "Contents" {
                    objects.push(ObjectStat {
                        key: String::new(),
                        bytes: 0,
                        sha256: None,
                    });
                }
            }
            Event::Text(text) => {
                let value = text.into_inner();
                let value = value.as_ref();
                if let Some(object) = current.as_mut() {
                    append_object_text(object, &stack, value);
                } else if let Some(name) = stack.last().map(String::as_str) {
                    match name {
                        "IsTruncated" => truncated = value.eq_ignore_ascii_case("true"),
                        "NextContinuationToken" => next_continuation_token.push_str(value),
                        _ => {}
                    }
                }
            }
            Event::GeneralRef(reference) => {
                let value =
                    reference.resolve_char_ref().ok().flatten().or_else(|| {
                        match reference.into_inner().as_ref() {
                            "lt" => Some('<'),
                            "gt" => Some('>'),
                            "amp" => Some('&'),
                            "apos" => Some('\''),
                            "quot" => Some('"'),
                            _ => None,
                        }
                    });
                if let Some(value) = value {
                    let character = value.to_string();
                    if let Some(object) = current.as_mut() {
                        append_object_text(object, &stack, &character);
                    } else if stack
                        .last()
                        .is_some_and(|name| name == "NextContinuationToken")
                    {
                        next_continuation_token.push(value);
                    }
                }
            }
            Event::End(element) => {
                let name = element.local_name().as_ref().to_owned();
                if name == "Contents" {
                    let object = current.take().ok_or(())?;
                    let key = object.key;
                    let size = object.size.ok_or(())?.parse::<u64>().map_err(|_| ())?;
                    if key.is_empty() {
                        return Err(());
                    }
                    let sha256 = if object.sha256.is_empty() {
                        metadata_hash(&object.metadata_text)
                    } else {
                        Some(object.sha256)
                    };
                    objects.push(ObjectStat {
                        key,
                        bytes: size,
                        sha256,
                    });
                }
                stack.pop();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(ListPage {
        objects,
        truncated,
        next_continuation_token: (!next_continuation_token.is_empty())
            .then_some(next_continuation_token),
    })
}

fn append_object_text(object: &mut ParsedObject, stack: &[String], value: &str) {
    match stack.last().map(String::as_str) {
        Some("Key") => object.key.push_str(value),
        Some("Size") => {
            object.size.get_or_insert_with(String::new).push_str(value);
        }
        Some("sha256") if stack.iter().any(|tag| tag == "UserMetadata") => {
            object.sha256.push_str(value);
        }
        Some("UserMetadata") => object.metadata_text.push_str(value),
        _ => {}
    }
}

fn metadata_hash(metadata: &str) -> Option<String> {
    let metadata = metadata.trim();
    if metadata.is_empty() {
        return None;
    }
    if let Some(index) = metadata.find(['=', ':']) {
        let (name, value) = metadata.split_at(index);
        if name.trim().eq_ignore_ascii_case("sha256") {
            return Some(value[1..].trim().to_owned());
        }
    }
    if metadata.len() == 64 && metadata.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Some(metadata.to_owned());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal_absolute_and_malformed_keys() {
        for key in [
            "accounts/user/../attachments/hash",
            "/accounts/user/attachments/hash",
            "not-an-attachment-key",
            "accounts/user/attachments/",
            "accounts/user\\attachments/hash",
            "",
        ] {
            assert!(
                matches!(validate_key(key), Err(BlobError::Invalid(_))),
                "{key:?}"
            );
        }
        assert!(validate_key("accounts/user/attachments/hash").is_ok());
    }

    #[test]
    fn configuration_defaults_are_empty_and_secret_safe() {
        let config = S3Config::new("bucket", "us-east-1");
        assert_eq!(config.bucket, "bucket");
        assert_eq!(config.region, "us-east-1");
        assert!(config.endpoint.is_none());
        assert!(config.access_key_id.is_none());
        assert!(config.secret_access_key.is_none());
    }

    #[test]
    fn debug_output_never_contains_credentials_or_endpoint_userinfo() {
        let mut config = S3Config::new("bucket", "us-east-1");
        config.endpoint = Some(
            "http://access-secret:secret-value@example.test:9000/?token=secret-value".to_owned(),
        );
        config.access_key_id = Some("ACCESS-KEY-TEST".to_owned());
        config.secret_access_key = Some("SECRET-KEY-TEST".to_owned());
        let config_debug = format!("{config:?}");
        let store = S3BlobStore::new(config, reqwest::Client::new());
        let store_debug = format!("{store:?}");
        for debug in [config_debug, store_debug] {
            assert!(!debug.contains("ACCESS-KEY-TEST"));
            assert!(!debug.contains("SECRET-KEY-TEST"));
            assert!(!debug.contains("access-secret"));
            assert!(!debug.contains("secret-value"));
        }
    }

    #[test]
    fn object_path_encodes_each_segment_once_and_keeps_slashes() {
        let key = "accounts/acct/attachments/a b%2f";
        assert_eq!(
            object_path("eggui-test", key),
            "/eggui-test/accounts/acct/attachments/a%20b%252f"
        );
        assert_eq!(
            raw_object_path("eggui-test", key),
            "/eggui-test/accounts/acct/attachments/a b%2f"
        );
    }

    #[test]
    fn byte_ranges_and_error_codes_match_the_contract() {
        let range = ByteRange::new(4, 8);
        assert_eq!(range.len(), 5);
        assert!(!range.is_empty());
        assert_eq!(
            BlobError::NotFound("x".to_owned()).code(),
            "attachment_not_found"
        );
        assert_eq!(
            BlobError::Invalid("x".to_owned()).code(),
            "attachment_invalid"
        );
        assert_eq!(
            BlobError::Backend("x".to_owned()).code(),
            "attachment_backend_unavailable"
        );
    }

    #[tokio::test]
    async fn live_s3_round_trip_when_enabled() {
        if std::env::var_os("EGGUI_TEST_S3").is_none() {
            println!("skipping live S3 round trip: EGGUI_TEST_S3 is unset");
            return;
        }

        let endpoint = std::env::var("EGGUI_TEST_S3_ENDPOINT")
            .unwrap_or_else(|_| "http://127.0.0.1:9000".to_owned());
        let bucket =
            std::env::var("EGGUI_TEST_S3_BUCKET").unwrap_or_else(|_| "eggui-test".to_owned());
        let access_key_id =
            std::env::var("EGGUI_TEST_S3_ACCESS_KEY").unwrap_or_else(|_| "minioadmin".to_owned());
        let secret_access_key =
            std::env::var("EGGUI_TEST_S3_SECRET_KEY").unwrap_or_else(|_| "minioadmin".to_owned());
        let mut config = S3Config::new(bucket, "us-east-1");
        config.endpoint = Some(endpoint);
        config.access_key_id = Some(access_key_id);
        config.secret_access_key = Some(secret_access_key);
        let store = S3BlobStore::connect(config).expect("S3 client configuration");

        let bytes = b"a MinIO-compatible attachment";
        let hash = sha256_hex(bytes);
        let staged_dir = tempfile::tempdir().expect("staging directory");
        let staged_path = staged_dir.path().join("attachment.part");
        std::fs::write(&staged_path, bytes).expect("write staged attachment");
        let account = format!("s3-test-{}", uuid::Uuid::new_v4());
        let key = super::super::object_key(&account, &hash);
        let prefix = format!("accounts/{account}/attachments/");
        let exercise = async {
            let put = store
                .put_file(&key, &staged_path, &hash, bytes.len() as u64)
                .await?;
            let get = store.get(&key).await?;
            let verified = store.get_verified(&key).await?;
            let range = store.get_range(&key, ByteRange::new(2, 7)).await?;
            let stat = store.stat(&key).await?;
            let list = store.list_prefix(&prefix).await?;
            let deleted = store.delete(&key).await?;
            let deleted_again = store.delete(&key).await?;
            Ok::<_, BlobError>((
                put,
                get,
                verified,
                range,
                stat,
                list,
                deleted,
                deleted_again,
            ))
        }
        .await;
        let _ = store.delete(&key).await;
        let (put, get, verified, range, stat, list, deleted, deleted_again) =
            exercise.unwrap_or_else(|error| panic!("live S3 test failed: {error:?}"));
        assert_eq!(put.key, key);
        assert_eq!(put.bytes, bytes.len() as u64);
        assert_eq!(put.sha256.as_deref(), Some(hash.as_str()));
        assert_eq!(get.as_slice(), bytes);
        assert_eq!(verified.as_slice(), bytes);
        assert_eq!(range.as_slice(), &bytes[2..=7]);
        assert_eq!(stat.bytes, bytes.len() as u64);
        assert_eq!(stat.sha256.as_deref(), Some(hash.as_str()));
        assert!(
            list.iter()
                .any(|object| object.key == key && object.bytes == bytes.len() as u64)
        );
        assert!(deleted);
        assert!(!deleted_again);
    }
}
