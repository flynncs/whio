use std::fmt;

use aws_lc_rs::{hmac, rand};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    features::music_library::domain::TrackId,
    features::playback::transcode::{DeliveryProtocol, TranscodeSpec},
    platform::clock::Clock,
};

pub const DEFAULT_TRANSCODE_TOKEN_TTL_SECONDS: i64 = 86_400;
const TOKEN_VERSION: u8 = 1;
const KEY_LEN: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscodeTokenClaims {
    pub v: u8,
    pub user_id: Uuid,
    pub track_id: Uuid,
    pub source_tag: String,
    pub spec: TranscodeSpec,
    pub protocol: DeliveryProtocol,
    pub exp: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TokenError {
    #[error("transcode token is malformed")]
    Malformed,

    #[error("transcode token signature is invalid")]
    InvalidSignature,

    #[error("transcode token has expired")]
    Expired,

    #[error("transcode token does not match caller or media")]
    ScopeMismatch,
}

#[derive(Clone)]
pub struct TranscodeSigner {
    secret: [u8; KEY_LEN],
    ttl_seconds: i64,
    clock: Clock,
}

impl fmt::Debug for TranscodeSigner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TranscodeSigner")
            .field("ttl_seconds", &self.ttl_seconds)
            .finish_non_exhaustive()
    }
}

impl TranscodeSigner {
    pub fn from_key(secret: [u8; KEY_LEN]) -> Self {
        Self {
            secret,
            ttl_seconds: DEFAULT_TRANSCODE_TOKEN_TTL_SECONDS,
            clock: Clock::system(),
        }
    }

    pub fn ephemeral() -> Self {
        let mut secret = [0u8; KEY_LEN];
        rand::fill(&mut secret).expect("system rng");
        Self::from_key(secret)
    }

    pub fn with_clock_and_ttl(mut self, clock: Clock, ttl_seconds: i64) -> Self {
        self.clock = clock;
        self.ttl_seconds = ttl_seconds.max(1);
        self
    }

    pub fn issue(
        &self,
        user_id: Uuid,
        track_id: &TrackId,
        source_tag: &str,
        spec: TranscodeSpec,
        protocol: DeliveryProtocol,
    ) -> String {
        let exp = self
            .clock
            .now()
            .timestamp()
            .saturating_add(self.ttl_seconds);
        let claims = TranscodeTokenClaims {
            v: TOKEN_VERSION,
            user_id,
            track_id: *track_id.as_uuid(),
            source_tag: source_tag.to_owned(),
            spec,
            protocol,
            exp,
        };
        let payload = serde_json::to_vec(&claims).expect("transcode token claims serialize");
        let payload_b64 = URL_SAFE_NO_PAD.encode(payload);
        let key = hmac::Key::new(hmac::HMAC_SHA256, &self.secret);
        let signature = hmac::sign(&key, payload_b64.as_bytes());
        format!(
            "{payload_b64}.{}",
            URL_SAFE_NO_PAD.encode(signature.as_ref())
        )
    }

    pub fn verify(
        &self,
        token: &str,
        expected_user: Uuid,
        expected_track: &TrackId,
    ) -> Result<TranscodeTokenClaims, TokenError> {
        let (payload_b64, sig_b64) = token.split_once('.').ok_or(TokenError::Malformed)?;
        if sig_b64.contains('.') || payload_b64.is_empty() || sig_b64.is_empty() {
            return Err(TokenError::Malformed);
        }

        let signature = URL_SAFE_NO_PAD
            .decode(sig_b64)
            .map_err(|_| TokenError::Malformed)?;
        let key = hmac::Key::new(hmac::HMAC_SHA256, &self.secret);
        hmac::verify(&key, payload_b64.as_bytes(), &signature)
            .map_err(|_| TokenError::InvalidSignature)?;

        let payload = URL_SAFE_NO_PAD
            .decode(payload_b64)
            .map_err(|_| TokenError::Malformed)?;
        let claims: TranscodeTokenClaims =
            serde_json::from_slice(&payload).map_err(|_| TokenError::Malformed)?;

        if claims.v != TOKEN_VERSION || claims.source_tag.is_empty() {
            return Err(TokenError::Malformed);
        }
        if claims.user_id != expected_user || claims.track_id != *expected_track.as_uuid() {
            return Err(TokenError::ScopeMismatch);
        }
        if self.clock.now().timestamp() > claims.exp {
            return Err(TokenError::Expired);
        }

        Ok(claims)
    }
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Utc};
    use parking_lot::Mutex;
    use std::sync::Arc;

    use super::*;
    use crate::features::playback::{AudioCodec, Container};

    fn manual_clock(start: DateTime<Utc>) -> (Clock, Arc<Mutex<DateTime<Utc>>>) {
        let now = Arc::new(Mutex::new(start));
        let handle = Arc::clone(&now);
        (Clock::from_fn(move || *handle.lock()), now)
    }

    #[test]
    fn roundtrip_issue_and_verify() {
        let signer = TranscodeSigner::from_key([7u8; 32]);
        let user = Uuid::from_u128(10);
        let track = TrackId::new();
        let spec = TranscodeSpec::new(Container::Mp4, AudioCodec::Aac, Some(256));

        let token = signer.issue(user, &track, "abc123", spec, DeliveryProtocol::Http);
        let claims = signer.verify(&token, user, &track).unwrap();
        assert_eq!(claims.spec, spec);
        assert_eq!(claims.source_tag, "abc123");
        assert_eq!(claims.protocol, DeliveryProtocol::Http);
    }

    #[test]
    fn rejects_wrong_user_track_tamper_and_expiry() {
        let (clock, now) = manual_clock(DateTime::from_timestamp(1_700_000_000, 0).unwrap());
        let signer = TranscodeSigner::from_key([9u8; 32]).with_clock_and_ttl(clock, 60);
        let user = Uuid::from_u128(1);
        let other_user = Uuid::from_u128(2);
        let track = TrackId::new();
        let other_track = TrackId::new();
        let spec = TranscodeSpec::aac_encode(128);

        let token = signer.issue(user, &track, "tag1", spec, DeliveryProtocol::Http);

        assert_eq!(
            signer.verify(&token, other_user, &track),
            Err(TokenError::ScopeMismatch)
        );
        assert_eq!(
            signer.verify(&token, user, &other_track),
            Err(TokenError::ScopeMismatch)
        );

        let mut tampered = token.as_bytes().to_vec();
        tampered[0] = if tampered[0] == b'A' { b'B' } else { b'A' };
        let tampered = String::from_utf8(tampered).unwrap();
        assert_eq!(
            signer.verify(&tampered, user, &track),
            Err(TokenError::InvalidSignature)
        );

        *now.lock() += chrono::Duration::seconds(61);
        assert_eq!(
            signer.verify(&token, user, &track),
            Err(TokenError::Expired)
        );
    }
}
