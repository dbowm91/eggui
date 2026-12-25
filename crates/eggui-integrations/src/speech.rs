//! Bounded OpenAI-compatible text-to-speech adapter.
//!
//! Posts one synthesis request to the explicitly configured connection and
//! validates the returned audio by signature rather than trusting headers.
//! Nothing here logs the spoken text, audio bytes, or credentials.

use eggfetch_core::Timeout;
use serde::Serialize;

use crate::{
    catalog::ProviderConnection,
    openai::{
        ProviderError, bounded_client, check_status, classify_transport, read_bounded, secret,
    },
};

/// Maximum characters accepted in one speech request.
pub const SPEECH_TEXT_MAX_CHARS: usize = 4096;
/// Maximum audio bytes accepted from a provider response.
pub const SPEECH_AUDIO_MAX_BYTES: usize = 8 * 1024 * 1024;
/// The OpenAI-compatible response format requested for maximum playback support.
pub const SPEECH_RESPONSE_FORMAT: &str = "mp3";

/// Validated synthesized audio ready to be returned to the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechAudio {
    pub bytes: Vec<u8>,
    pub media_type: &'static str,
}

#[derive(Serialize)]
struct SpeechRequest<'a> {
    model: &'a str,
    input: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    voice: Option<&'a str>,
    response_format: &'static str,
}

/// Synthesize speech for bounded text through the configured connection.
///
/// Text is validated but never truncated: an empty or over-limit request is
/// refused before any provider call.
pub async fn synthesize_speech(
    connection: &ProviderConnection,
    model: &str,
    voice: Option<&str>,
    text: &str,
) -> Result<SpeechAudio, ProviderError> {
    if model.trim().is_empty() || model.len() > 512 {
        return Err(ProviderError::InvalidModel);
    }
    if text.trim().is_empty() {
        return Err(ProviderError::InvalidRequestOptions {
            detail: "The text to speak is empty.",
        });
    }
    if text.chars().count() > SPEECH_TEXT_MAX_CHARS {
        return Err(ProviderError::InvalidRequestOptions {
            detail: "The text to speak is too long.",
        });
    }
    let voice = voice.map(str::trim).filter(|value| !value.is_empty());
    if voice.is_some_and(|value| value.chars().count() > 128) {
        return Err(ProviderError::InvalidRequestOptions {
            detail: "The voice name is too long.",
        });
    }

    let endpoint = connection
        .endpoint("audio/speech")
        .map_err(|_| ProviderError::InvalidProfile)?;
    let secret_value = secret(connection)?;
    let payload = SpeechRequest {
        model,
        input: text,
        voice,
        response_format: SPEECH_RESPONSE_FORMAT,
    };
    let mut builder = bounded_client()
        .post(endpoint.as_str())
        .map_err(|_| ProviderError::InvalidProfile)?
        .header("Accept", "audio/*")
        .header("Content-Type", "application/json")
        .timeout(Timeout::from_secs(connection.timeout_seconds))
        .json(&payload)
        .map_err(|_| ProviderError::InvalidProfile)?;
    if let Some(secret_value) = secret_value.as_deref() {
        builder = builder.header("Authorization", &format!("Bearer {secret_value}"));
    }
    let mut response = builder.send().await.map_err(classify_transport)?;
    check_status(response.status().as_u16())?;
    let limit = connection.max_response_bytes.min(SPEECH_AUDIO_MAX_BYTES);
    let bytes = read_bounded(&mut response, limit).await?;
    let media_type = sniff_audio_media_type(&bytes).ok_or(ProviderError::MalformedResponse)?;
    Ok(SpeechAudio { bytes, media_type })
}

fn sniff_audio_media_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return Some("audio/wav");
    }
    if bytes.starts_with(b"OggS") {
        return Some("audio/ogg");
    }
    if bytes.starts_with(b"fLaC") {
        return Some("audio/flac");
    }
    if bytes.starts_with(b"ID3")
        || (bytes.len() >= 2 && bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0)
    {
        return Some("audio/mpeg");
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
    use serde_json::Value;
    use std::{net::SocketAddr, sync::Arc, time::Duration};
    use tokio::net::TcpListener;

    const WAV_FIXTURE: &[u8] = b"RIFF\x24\x00\x00\x00WAVEfmt \x10\x00\x00\x00fixture";

    #[derive(Clone, Default)]
    struct Captured {
        authorization: Option<String>,
        body: Option<Value>,
    }

    type Seen = Arc<tokio::sync::Mutex<Captured>>;

    fn connection(address: SocketAddr, secret: Option<&str>) -> ProviderConnection {
        ProviderConnection::from_input(crate::catalog::ConnectionInput {
            name: "Speech fixture".into(),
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

    fn audio_response(status: StatusCode, content_type: &str, bytes: Vec<u8>) -> Response {
        Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, content_type)
            .body(Body::from(bytes))
            .unwrap()
    }

    async fn speak(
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
        let input = body["input"].as_str().unwrap_or_default();
        match input {
            "error" => audio_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "application/json",
                b"{}".to_vec(),
            ),
            "unauthorized" => {
                audio_response(StatusCode::UNAUTHORIZED, "application/json", b"{}".to_vec())
            }
            "html" => audio_response(
                StatusCode::OK,
                "text/html",
                b"<html><body>not audio</body></html>".to_vec(),
            ),
            "empty" => audio_response(StatusCode::OK, "audio/wav", Vec::new()),
            "oversized" => {
                let mut bytes = WAV_FIXTURE.to_vec();
                bytes.extend(std::iter::repeat_n(7u8, 2048));
                audio_response(StatusCode::OK, "audio/wav", bytes)
            }
            "mp3" => audio_response(StatusCode::OK, "audio/mpeg", b"ID3\x04\x00fixture".to_vec()),
            "ogg" => audio_response(StatusCode::OK, "audio/ogg", b"OggSfixture".to_vec()),
            "flac" => audio_response(StatusCode::OK, "audio/flac", b"fLaCfixture".to_vec()),
            "slow" => {
                tokio::time::sleep(Duration::from_secs(2)).await;
                // Deliberately mislabeled: the adapter must sniff, not trust headers.
                audio_response(StatusCode::OK, "text/plain", WAV_FIXTURE.to_vec())
            }
            _ => audio_response(StatusCode::OK, "text/plain", WAV_FIXTURE.to_vec()),
        }
    }

    async fn fixture() -> (SocketAddr, tokio::task::JoinHandle<()>, Seen) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let seen: Seen = Arc::new(tokio::sync::Mutex::new(Captured::default()));
        let app = Router::new()
            .route("/v1/audio/speech", post(speak))
            .with_state(seen.clone());
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (address, server, seen)
    }

    #[test]
    fn sniffs_supported_audio_signatures() {
        assert_eq!(sniff_audio_media_type(WAV_FIXTURE), Some("audio/wav"));
        assert_eq!(sniff_audio_media_type(b"OggS...."), Some("audio/ogg"));
        assert_eq!(sniff_audio_media_type(b"fLaC...."), Some("audio/flac"));
        assert_eq!(sniff_audio_media_type(b"ID3\x04\x00"), Some("audio/mpeg"));
        assert_eq!(
            sniff_audio_media_type(&[0xFF, 0xFB, 0x90]),
            Some("audio/mpeg")
        );
        assert_eq!(
            sniff_audio_media_type(b"RIFF\x24\x00\x00\x00AVI "),
            None,
            "other RIFF containers are not audio"
        );
        assert_eq!(sniff_audio_media_type(b"<html>not audio</html>"), None);
        assert_eq!(sniff_audio_media_type(b""), None);
    }

    #[tokio::test]
    async fn synthesize_speech_sends_bounded_request_and_returns_sniffed_wav() {
        let (address, server, seen) = fixture().await;
        let connection = connection(address, Some("sk-fixture-tts-secret"));
        let audio = synthesize_speech(
            &connection,
            "tts-model",
            Some("alloy"),
            "hello from the fixture",
        )
        .await
        .unwrap();
        assert_eq!(audio.media_type, "audio/wav");
        assert_eq!(audio.bytes, WAV_FIXTURE);
        let captured = seen.lock().await;
        assert_eq!(
            captured.authorization.as_deref(),
            Some("Bearer sk-fixture-tts-secret")
        );
        let body = captured.body.as_ref().unwrap();
        assert_eq!(body["model"], "tts-model");
        assert_eq!(body["input"], "hello from the fixture");
        assert_eq!(body["voice"], "alloy");
        assert_eq!(body["response_format"], "mp3");
        server.abort();
    }

    #[tokio::test]
    async fn voice_is_optional_in_the_provider_body() {
        let (address, server, seen) = fixture().await;
        let connection = connection(address, None);
        let audio = synthesize_speech(&connection, "tts-model", None, "no voice chosen")
            .await
            .unwrap();
        assert_eq!(audio.media_type, "audio/wav");
        {
            let captured = seen.lock().await;
            assert!(captured.authorization.is_none());
            let body = captured.body.as_ref().unwrap();
            assert!(
                body.get("voice").is_none(),
                "voice is omitted when no voice is configured"
            );
        }

        let blank = synthesize_speech(&connection, "tts-model", Some("   "), "blank voice")
            .await
            .unwrap();
        assert_eq!(blank.media_type, "audio/wav");
        assert!(
            seen.lock()
                .await
                .body
                .as_ref()
                .unwrap()
                .get("voice")
                .is_none(),
            "a whitespace voice is treated as absent"
        );
        server.abort();
    }

    #[tokio::test]
    async fn returns_each_sniffed_audio_format() {
        let (address, server, _seen) = fixture().await;
        let connection = connection(address, Some("sk-fixture-tts-secret"));
        for (input, media_type) in [
            ("mp3", "audio/mpeg"),
            ("ogg", "audio/ogg"),
            ("flac", "audio/flac"),
            ("plain", "audio/wav"),
        ] {
            let audio = synthesize_speech(&connection, "tts-model", Some("alloy"), input)
                .await
                .unwrap();
            assert_eq!(audio.media_type, media_type, "{input}");
        }
        server.abort();
    }

    #[tokio::test]
    async fn rejects_html_empty_oversized_timeout_and_provider_errors() {
        let (address, server, _seen) = fixture().await;
        let connection = connection(address, Some("sk-fixture-tts-secret"));
        for input in ["html", "empty"] {
            assert_eq!(
                synthesize_speech(&connection, "tts-model", Some("alloy"), input)
                    .await
                    .unwrap_err(),
                ProviderError::MalformedResponse,
                "{input}"
            );
        }
        assert_eq!(
            synthesize_speech(&connection, "tts-model", Some("alloy"), "error")
                .await
                .unwrap_err(),
            ProviderError::Upstream { status: 500 }
        );
        assert_eq!(
            synthesize_speech(&connection, "tts-model", Some("alloy"), "unauthorized")
                .await
                .unwrap_err(),
            ProviderError::Unauthorized
        );

        let mut bounded = connection.clone();
        bounded.max_response_bytes = 512;
        assert_eq!(
            synthesize_speech(&bounded, "tts-model", Some("alloy"), "oversized")
                .await
                .unwrap_err(),
            ProviderError::ResponseTooLarge
        );

        let mut slow = connection;
        slow.timeout_seconds = 1;
        assert_eq!(
            synthesize_speech(&slow, "tts-model", Some("alloy"), "slow")
                .await
                .unwrap_err(),
            ProviderError::Timeout
        );
        server.abort();
    }

    #[tokio::test]
    async fn validates_text_model_voice_and_secret_without_truncating() {
        let (address, server, seen) = fixture().await;
        let connection = connection(address, Some("sk-fixture-tts-secret"));
        assert_eq!(
            synthesize_speech(&connection, "tts-model", Some("alloy"), "   ")
                .await
                .unwrap_err(),
            ProviderError::InvalidRequestOptions {
                detail: "The text to speak is empty."
            }
        );
        let too_long = "a".repeat(SPEECH_TEXT_MAX_CHARS + 1);
        assert_eq!(
            synthesize_speech(&connection, "tts-model", Some("alloy"), &too_long)
                .await
                .unwrap_err(),
            ProviderError::InvalidRequestOptions {
                detail: "The text to speak is too long."
            }
        );
        assert!(
            seen.lock().await.body.is_none(),
            "invalid requests do not call the provider"
        );

        let exact = "a".repeat(SPEECH_TEXT_MAX_CHARS);
        let audio = synthesize_speech(&connection, "tts-model", Some("alloy"), &exact)
            .await
            .unwrap();
        assert_eq!(audio.media_type, "audio/wav");
        assert_eq!(
            seen.lock().await.body.as_ref().unwrap()["input"]
                .as_str()
                .unwrap()
                .chars()
                .count(),
            SPEECH_TEXT_MAX_CHARS,
            "the full text is sent without truncation"
        );

        assert_eq!(
            synthesize_speech(&connection, "", Some("alloy"), "hello")
                .await
                .unwrap_err(),
            ProviderError::InvalidModel
        );
        assert!(matches!(
            synthesize_speech(&connection, "tts-model", Some(&"v".repeat(129)), "hello").await,
            Err(ProviderError::InvalidRequestOptions { .. })
        ));

        let missing = ProviderConnection::from_input(crate::catalog::ConnectionInput {
            name: "Missing secret".into(),
            base_url: format!("http://{address}/v1"),
            models_url: None,
            api_key_env: Some("EGGUI_TEST_MISSING_TTS_SECRET_KEY_XYZ".into()),
            api_key: None,
            clear_credentials: false,
            clear_models_url: false,
            send_opencode_session: None,
        })
        .unwrap();
        assert_eq!(
            synthesize_speech(&missing, "tts-model", Some("alloy"), "hello")
                .await
                .unwrap_err(),
            ProviderError::MissingSecret
        );
        assert_eq!(SPEECH_TEXT_MAX_CHARS, 4096);
        server.abort();
    }
}
