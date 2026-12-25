//! Bounded OpenAI-compatible image generation adapter.
//!
//! Posts a single-image request to the explicitly configured connection and
//! accepts only base64 image data from the response. The decoded bytes are
//! sniffed for a supported image signature; provider-returned URLs are never
//! fetched. Nothing here logs the prompt, image bytes, or credentials.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use eggfetch_core::Timeout;
use serde::Serialize;

use crate::{
    catalog::ProviderConnection,
    openai::{
        ProviderError, bounded_client, check_status, classify_transport, read_bounded, secret,
    },
};

/// Maximum characters accepted in one image prompt.
pub const IMAGE_PROMPT_MAX_CHARS: usize = 2000;
/// The image sizes the tool contract exposes.
pub const IMAGE_SIZES: [&str; 3] = ["1024x1024", "1536x1024", "1024x1536"];
/// Maximum decoded image size accepted from a provider response.
pub const IMAGE_OUTPUT_MAX_BYTES: usize = 12 * 1024 * 1024;
/// Maximum response-body bytes accepted for one image response.
///
/// The body carries base64 `data[0].b64_json` inside a JSON envelope, so the
/// transport limit must cover the base64 expansion of
/// [`IMAGE_OUTPUT_MAX_BYTES`] (four encoded bytes per three decoded bytes)
/// plus room for JSON framing. A connection's ordinary text response cap
/// defaults to 2 MiB, which is smaller than a valid image response.
pub const IMAGE_RESPONSE_MAX_BYTES: usize = 4 * IMAGE_OUTPUT_MAX_BYTES.div_ceil(3) + 64 * 1024;

/// A validated generated image ready to be persisted by the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedImage {
    pub bytes: Vec<u8>,
    pub media_type: &'static str,
}

#[derive(Serialize)]
struct ImageRequest<'a> {
    model: &'a str,
    prompt: &'a str,
    n: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<&'a str>,
}

/// Generate one image through the configured connection.
///
/// The request body is bounded by the prompt validation; the response body is
/// bounded by an image-specific limit sized for [`IMAGE_OUTPUT_MAX_BYTES`]
/// base64 plus JSON framing, and the decoded image by
/// [`IMAGE_OUTPUT_MAX_BYTES`].
pub async fn generate_image(
    connection: &ProviderConnection,
    model: &str,
    prompt: &str,
    size: Option<&str>,
) -> Result<GeneratedImage, ProviderError> {
    if model.trim().is_empty() || model.len() > 512 {
        return Err(ProviderError::InvalidModel);
    }
    if prompt.trim().is_empty() {
        return Err(ProviderError::InvalidRequestOptions {
            detail: "The image prompt is empty.",
        });
    }
    if prompt.chars().count() > IMAGE_PROMPT_MAX_CHARS {
        return Err(ProviderError::InvalidRequestOptions {
            detail: "The image prompt is too long.",
        });
    }
    if let Some(size) = size
        && !IMAGE_SIZES.contains(&size)
    {
        return Err(ProviderError::InvalidRequestOptions {
            detail: "The requested image size is not supported.",
        });
    }

    let endpoint = connection
        .endpoint("images/generations")
        .map_err(|_| ProviderError::InvalidProfile)?;
    let secret_value = secret(connection)?;
    let payload = ImageRequest {
        model,
        prompt,
        n: 1,
        size,
    };
    let mut builder = bounded_client()
        .post(endpoint.as_str())
        .map_err(|_| ProviderError::InvalidProfile)?
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .timeout(Timeout::from_secs(connection.timeout_seconds))
        .json(&payload)
        .map_err(|_| ProviderError::InvalidProfile)?;
    if let Some(secret_value) = secret_value.as_deref() {
        builder = builder.header("Authorization", &format!("Bearer {secret_value}"));
    }
    let mut response = builder.send().await.map_err(classify_transport)?;
    check_status(response.status().as_u16())?;
    // Image responses carry base64 data plus JSON framing and can exceed the
    // connection's ordinary text response cap, so the image body limit is a
    // floor here.
    let body_limit = connection.max_response_bytes.max(IMAGE_RESPONSE_MAX_BYTES);
    let body = read_bounded(&mut response, body_limit).await?;
    let parsed: serde_json::Value =
        serde_json::from_slice(&body).map_err(|_| ProviderError::MalformedResponse)?;
    let encoded = parsed
        .get("data")
        .and_then(serde_json::Value::as_array)
        .and_then(|data| data.first())
        .and_then(|first| first.get("b64_json"))
        .and_then(serde_json::Value::as_str)
        .ok_or(ProviderError::MalformedResponse)?;
    let bytes = decode_base64_image(encoded, IMAGE_OUTPUT_MAX_BYTES)?;
    let media_type = sniff_image_media_type(&bytes).ok_or(ProviderError::MalformedResponse)?;
    Ok(GeneratedImage { bytes, media_type })
}

fn decode_base64_image(encoded: &str, limit: usize) -> Result<Vec<u8>, ProviderError> {
    let trimmed = encoded.trim();
    if trimmed.is_empty() {
        return Err(ProviderError::MalformedResponse);
    }
    // Base64 expands three bytes into four characters. Refuse an obviously
    // oversized payload before allocating its decoded form.
    let estimated = trimmed.len() / 4 * 3;
    if estimated > limit.saturating_add(3) {
        return Err(ProviderError::ResponseTooLarge);
    }
    let bytes = STANDARD
        .decode(trimmed)
        .map_err(|_| ProviderError::MalformedResponse)?;
    if bytes.is_empty() {
        return Err(ProviderError::MalformedResponse);
    }
    if bytes.len() > limit {
        return Err(ProviderError::ResponseTooLarge);
    }
    Ok(bytes)
}

fn sniff_image_media_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Json, Router,
        body::Body,
        extract::State,
        http::{HeaderMap, StatusCode, header},
        response::Response,
        routing::post,
    };
    use serde_json::{Value, json};
    use std::{net::SocketAddr, sync::Arc, time::Duration};
    use tokio::net::TcpListener;

    const PNG_FIXTURE: &[u8] = b"\x89PNG\r\n\x1a\nfixture-image-bytes";
    /// A decoded size whose base64 + JSON body is above the 2 MiB default
    /// connection cap but within the 12 MiB decoded cap.
    const LARGE_DECODED_BYTES: usize = 1_600_000;

    #[derive(Clone, Default)]
    struct Captured {
        authorization: Option<String>,
        body: Option<Value>,
    }

    type Seen = Arc<tokio::sync::Mutex<Captured>>;

    fn connection(address: SocketAddr, secret: Option<&str>) -> ProviderConnection {
        ProviderConnection::from_input(crate::catalog::ConnectionInput {
            name: "Image fixture".into(),
            base_url: format!("http://{address}/v1"),
            models_url: None,
            api_key_env: None,
            api_key: secret.map(str::to_owned),
            clear_credentials: false,
            clear_models_url: false,
            send_opencode_session: None,
        })
        .unwrap()
    }

    async fn generate(
        State(seen): State<Seen>,
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> Response {
        let authorization = headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        *seen.lock().await = Captured {
            authorization,
            body: Some(body.clone()),
        };
        let prompt = body["prompt"].as_str().unwrap_or_default();
        let json_response = |value: Value| {
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(value.to_string()))
                .unwrap()
        };
        match prompt {
            "url-only" => json_response(json!({
                "created": 1,
                "data": [{"url": "https://example.invalid/fixture.png"}]
            })),
            "bad-base64" => json_response(json!({
                "created": 1,
                "data": [{"b64_json": "@@@not-base64@@@"}]
            })),
            "not-image" => json_response(json!({
                "created": 1,
                "data": [{"b64_json": STANDARD.encode(b"plain text, not an image")}]
            })),
            "empty-data" => json_response(json!({"created": 1, "data": []})),
            "invalid-json" => Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{not json"))
                .unwrap(),
            "large-image" => {
                let mut bytes = PNG_FIXTURE.to_vec();
                bytes.resize(LARGE_DECODED_BYTES, 0);
                json_response(json!({
                    "created": 1,
                    "data": [{"b64_json": STANDARD.encode(bytes)}]
                }))
            }
            "too-large-image" => {
                let mut bytes = PNG_FIXTURE.to_vec();
                bytes.resize(IMAGE_OUTPUT_MAX_BYTES + 1, 0);
                json_response(json!({
                    "created": 1,
                    "data": [{"b64_json": STANDARD.encode(bytes)}]
                }))
            }
            "server-error" => Response::builder()
                .status(StatusCode::SERVICE_UNAVAILABLE)
                .body(Body::empty())
                .unwrap(),
            "unauthorized" => Response::builder()
                .status(StatusCode::UNAUTHORIZED)
                .body(Body::empty())
                .unwrap(),
            "slow" => {
                tokio::time::sleep(Duration::from_secs(2)).await;
                json_response(json!({
                    "created": 1,
                    "data": [{"b64_json": STANDARD.encode(PNG_FIXTURE)}]
                }))
            }
            _ => json_response(json!({
                "created": 1,
                "data": [{"b64_json": STANDARD.encode(PNG_FIXTURE)}]
            })),
        }
    }

    async fn fixture() -> (SocketAddr, tokio::task::JoinHandle<()>, Seen) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let seen: Seen = Arc::new(tokio::sync::Mutex::new(Captured::default()));
        let app = Router::new()
            .route("/v1/images/generations", post(generate))
            .with_state(seen.clone());
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (address, server, seen)
    }

    #[test]
    fn sniffs_supported_image_signatures() {
        assert_eq!(sniff_image_media_type(PNG_FIXTURE), Some("image/png"));
        assert_eq!(
            sniff_image_media_type(&[0xFF, 0xD8, 0xFF, 0xE0, 0x00]),
            Some("image/jpeg")
        );
        assert_eq!(sniff_image_media_type(b"GIF87a...."), Some("image/gif"));
        assert_eq!(sniff_image_media_type(b"GIF89a...."), Some("image/gif"));
        assert_eq!(
            sniff_image_media_type(b"RIFF\x24\x00\x00\x00WEBPVP8 "),
            Some("image/webp")
        );
        assert_eq!(sniff_image_media_type(b"RIFF\x24\x00\x00\x00WAVE"), None);
        assert_eq!(sniff_image_media_type(b"plain text"), None);
        assert_eq!(sniff_image_media_type(b""), None);
    }

    #[test]
    fn decoded_image_bytes_are_capped_before_and_after_decode() {
        let encoded = STANDARD.encode([3u8; 16]);
        assert_eq!(
            decode_base64_image(&encoded, 8),
            Err(ProviderError::ResponseTooLarge)
        );
        assert_eq!(decode_base64_image(&encoded, 16).unwrap().len(), 16);
        assert_eq!(
            decode_base64_image("", 16),
            Err(ProviderError::MalformedResponse)
        );
        assert_eq!(
            decode_base64_image("@@@", 16),
            Err(ProviderError::MalformedResponse)
        );
        // Padding makes the conservative estimate three bytes for a one-byte
        // payload; the exact post-decode check still accepts it.
        assert_eq!(decode_base64_image("TQ==", 1).unwrap(), vec![b'M']);
        assert_eq!(
            decode_base64_image("TQ==", 1).unwrap().len(),
            1,
            "one decoded byte fits a one-byte cap"
        );
    }

    #[tokio::test]
    async fn generate_image_sends_bounded_request_and_returns_sniffed_png() {
        let (address, server, seen) = fixture().await;
        let connection = connection(address, Some("sk-fixture-image-secret"));
        let generated = generate_image(
            &connection,
            "image-generation-model",
            "a lighthouse at dusk",
            Some("1536x1024"),
        )
        .await
        .unwrap();
        assert_eq!(generated.media_type, "image/png");
        assert_eq!(generated.bytes, PNG_FIXTURE);
        let captured = seen.lock().await;
        assert_eq!(
            captured.authorization.as_deref(),
            Some("Bearer sk-fixture-image-secret")
        );
        let body = captured.body.as_ref().unwrap();
        assert_eq!(body["model"], "image-generation-model");
        assert_eq!(body["prompt"], "a lighthouse at dusk");
        assert_eq!(body["n"], 1);
        assert_eq!(body["size"], "1536x1024");
        server.abort();
    }

    #[tokio::test]
    async fn image_size_is_optional_and_omitted_when_not_chosen() {
        let (address, server, seen) = fixture().await;
        let connection = connection(address, None);
        let generated = generate_image(
            &connection,
            "image-generation-model",
            "a quiet harbor",
            None,
        )
        .await
        .unwrap();
        assert_eq!(generated.media_type, "image/png");
        let captured = seen.lock().await;
        assert!(captured.authorization.is_none());
        let body = captured.body.as_ref().unwrap();
        assert!(body.get("size").is_none(), "size is omitted when absent");
        assert_eq!(body["n"], 1);
        server.abort();
    }

    #[tokio::test]
    async fn rejects_url_only_malformed_non_image_and_empty_responses() {
        let (address, server, _seen) = fixture().await;
        let connection = connection(address, Some("sk-fixture-image-secret"));
        for prompt in [
            "url-only",
            "bad-base64",
            "not-image",
            "empty-data",
            "invalid-json",
        ] {
            let error = generate_image(&connection, "image-generation-model", prompt, None)
                .await
                .unwrap_err();
            assert_eq!(error, ProviderError::MalformedResponse, "{prompt}");
        }
        server.abort();
    }

    #[tokio::test]
    async fn maps_provider_status_and_timeout_safely() {
        let (address, server, _seen) = fixture().await;
        let connection = connection(address, Some("sk-fixture-image-secret"));
        assert_eq!(
            generate_image(&connection, "image-generation-model", "unauthorized", None)
                .await
                .unwrap_err(),
            ProviderError::Unauthorized
        );
        assert_eq!(
            generate_image(&connection, "image-generation-model", "server-error", None)
                .await
                .unwrap_err(),
            ProviderError::Upstream { status: 503 }
        );

        let mut slow = connection;
        slow.timeout_seconds = 1;
        assert_eq!(
            generate_image(&slow, "image-generation-model", "slow", None)
                .await
                .unwrap_err(),
            ProviderError::Timeout
        );
        server.abort();
    }

    #[test]
    fn image_response_cap_covers_base64_and_json_overhead() {
        let base64 = 4 * IMAGE_OUTPUT_MAX_BYTES.div_ceil(3);
        assert_eq!(IMAGE_RESPONSE_MAX_BYTES, base64 + 64 * 1024);
        assert_eq!(base64, 16 * 1024 * 1024);
        assert_eq!(IMAGE_OUTPUT_MAX_BYTES, 12 * 1024 * 1024);
    }

    #[tokio::test]
    async fn default_connection_accepts_an_image_above_the_text_response_cap() {
        let (address, server, _seen) = fixture().await;
        let connection = connection(address, Some("sk-fixture-image-secret"));
        assert_eq!(
            connection.max_response_bytes,
            2 * 1024 * 1024,
            "the default connection cap stays at 2 MiB"
        );
        let encoded = 4 * LARGE_DECODED_BYTES.div_ceil(3);
        assert!(encoded > connection.max_response_bytes);
        assert!(IMAGE_RESPONSE_MAX_BYTES > encoded);
        let generated = generate_image(&connection, "image-generation-model", "large-image", None)
            .await
            .unwrap();
        assert_eq!(generated.bytes.len(), LARGE_DECODED_BYTES);
        assert_eq!(generated.media_type, "image/png");
        server.abort();
    }

    #[tokio::test]
    async fn decoded_image_over_the_output_cap_is_refused() {
        let (address, server, _seen) = fixture().await;
        let connection = connection(address, Some("sk-fixture-image-secret"));
        assert_eq!(
            generate_image(
                &connection,
                "image-generation-model",
                "too-large-image",
                None
            )
            .await
            .unwrap_err(),
            ProviderError::ResponseTooLarge
        );
        server.abort();
    }

    #[tokio::test]
    async fn image_response_reading_stops_at_the_image_body_cap() {
        const CHUNK_BYTES: usize = 64 * 1024;
        const TOTAL_CHUNKS: usize = 512;
        let sent = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let stream_sent = sent.clone();
        let stream = futures_util::stream::unfold(0usize, move |index| {
            let sent = stream_sent.clone();
            async move {
                if index >= TOTAL_CHUNKS {
                    return None;
                }
                sent.fetch_add(CHUNK_BYTES, std::sync::atomic::Ordering::SeqCst);
                Some((
                    Ok::<_, std::convert::Infallible>(axum::body::Bytes::from(vec![
                        b'x';
                        CHUNK_BYTES
                    ])),
                    index + 1,
                ))
            }
        });
        type StreamState = Arc<std::sync::Mutex<Option<Body>>>;
        async fn oversized(State(state): State<StreamState>) -> Response {
            let body = state
                .lock()
                .unwrap()
                .take()
                .expect("stream fixture serves one request");
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "application/json")
                .body(body)
                .unwrap()
        }
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let app = Router::new()
            .route("/v1/images/generations", post(oversized))
            .with_state(Arc::new(std::sync::Mutex::new(Some(Body::from_stream(
                stream,
            )))));
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let connection = connection(address, None);
        let result = tokio::time::timeout(
            Duration::from_secs(10),
            generate_image(&connection, "image-generation-model", "a prompt", None),
        )
        .await
        .expect("the bounded reader must stop on its own");
        assert_eq!(result.unwrap_err(), ProviderError::ResponseTooLarge);
        tokio::time::sleep(Duration::from_millis(50)).await;
        let sent = sent.load(std::sync::atomic::Ordering::SeqCst);
        assert!(
            sent < TOTAL_CHUNKS * CHUNK_BYTES,
            "the response stream was drained past the cap: {sent} bytes"
        );
        server.abort();
    }

    #[tokio::test]
    async fn validates_model_prompt_size_and_secret_before_request() {
        let (address, server, seen) = fixture().await;
        let connection = connection(address, Some("sk-fixture-image-secret"));
        assert_eq!(
            generate_image(&connection, " ", "a prompt", None)
                .await
                .unwrap_err(),
            ProviderError::InvalidModel
        );
        assert!(matches!(
            generate_image(&connection, "image-generation-model", "   ", None).await,
            Err(ProviderError::InvalidRequestOptions { .. })
        ));
        let too_long = "a".repeat(IMAGE_PROMPT_MAX_CHARS + 1);
        assert!(matches!(
            generate_image(&connection, "image-generation-model", &too_long, None).await,
            Err(ProviderError::InvalidRequestOptions { .. })
        ));
        assert!(matches!(
            generate_image(
                &connection,
                "image-generation-model",
                "a prompt",
                Some("512x512")
            )
            .await,
            Err(ProviderError::InvalidRequestOptions { .. })
        ));
        assert!(
            seen.lock().await.body.is_none(),
            "invalid requests do not call the provider"
        );
        assert_eq!(
            IMAGE_PROMPT_MAX_CHARS, 2000,
            "the documented prompt cap stays in sync with the tool schema"
        );
        assert_eq!(IMAGE_SIZES, ["1024x1024", "1536x1024", "1024x1536"]);

        let missing = ProviderConnection::from_input(crate::catalog::ConnectionInput {
            name: "Missing secret".into(),
            base_url: format!("http://{address}/v1"),
            models_url: None,
            api_key_env: Some("EGGUI_TEST_MISSING_IMAGE_SECRET_KEY_XYZ".into()),
            api_key: None,
            clear_credentials: false,
            clear_models_url: false,
            send_opencode_session: None,
        })
        .unwrap();
        assert_eq!(
            generate_image(&missing, "image-generation-model", "a prompt", None)
                .await
                .unwrap_err(),
            ProviderError::MissingSecret
        );
        server.abort();
    }
}
