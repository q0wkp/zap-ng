// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

fn http_error(status: http::StatusCode) -> genai::Error {
    genai::Error::HttpError {
        status,
        canonical_reason: status.canonical_reason().unwrap_or_default().to_owned(),
        body: "{\"error\":\"nope\"}".to_owned(),
    }
}

/// The streamers hand over a rejected request as a stream error boxing the HTTP error.
fn streamed(err: genai::Error) -> genai::Error {
    genai::Error::WebStream {
        model_iden: ModelIden::new(AdapterKind::OpenAI, "test-model"),
        cause: err.to_string(),
        error: Box::new(err),
    }
}

fn api_error(err: genai::Error) -> AIApiError {
    byop_api_error("stream", map_genai_error(err))
}

#[test]
fn rejected_request_keeps_its_status_and_is_not_retried() {
    for status in [
        http::StatusCode::BAD_REQUEST,
        http::StatusCode::UNAUTHORIZED,
        http::StatusCode::NOT_FOUND,
        http::StatusCode::UNPROCESSABLE_ENTITY,
    ] {
        for err in [http_error(status), streamed(http_error(status))] {
            let mapped = api_error(err);
            assert!(
                matches!(&mapped, AIApiError::ErrorStatus(got, body)
                        if *got == status && body.contains("nope")),
                "{status}: {mapped:?}"
            );
            assert!(!mapped.is_retryable(), "{status} must not be retried");
        }
    }
}

#[test]
fn transient_statuses_are_retried() {
    for status in [
        http::StatusCode::REQUEST_TIMEOUT,
        http::StatusCode::TOO_MANY_REQUESTS,
        http::StatusCode::INTERNAL_SERVER_ERROR,
        http::StatusCode::BAD_GATEWAY,
        http::StatusCode::SERVICE_UNAVAILABLE,
    ] {
        let mapped = api_error(streamed(http_error(status)));
        assert!(
            matches!(&mapped, AIApiError::ErrorStatus(got, _) if *got == status),
            "{status}: {mapped:?}"
        );
        assert!(mapped.is_retryable(), "{status} must be retried");
    }
}

#[test]
fn interrupted_stream_is_a_retryable_stream_error() {
    let interrupted = genai::Error::WebStream {
        model_iden: ModelIden::new(AdapterKind::OpenAI, "test-model"),
        cause: "connection reset".to_owned(),
        error: "connection reset".into(),
    };
    let mapped = api_error(interrupted);
    assert!(
        matches!(
            &mapped,
            AIApiError::Stream {
                stream_type: "BYOP",
                ..
            }
        ),
        "{mapped:?}"
    );
    assert!(mapped.is_retryable());
}

#[test]
fn requests_have_connect_and_read_idle_deadlines() {
    let mut web_config = WebConfig::default();
    assert_eq!(web_config.connect_timeout, None);
    assert_eq!(web_config.read_timeout, None);

    apply_byop_timeouts(&mut web_config);

    assert_eq!(web_config.connect_timeout, Some(Duration::from_secs(20)));
    assert_eq!(web_config.read_timeout, Some(Duration::from_secs(300)));
    // The whole response has no deadline: a long generation must not be cut off.
    assert_eq!(web_config.timeout, None);
}

#[test]
fn other_failures_stay_generic() {
    // The message wraps the error in a localized sentence.
    crate::i18n::init(Some("en"));
    let mapped = api_error(genai::Error::Internal("boom".to_owned()));
    assert!(matches!(&mapped, AIApiError::Other(_)), "{mapped:?}");
    assert!(mapped.to_string().contains("boom"));
}
