//! TOFU suspend/resume, certificate challenge emission, and decision resolution.

use std::sync::Arc;

use emumble_core::error::EmumbleError;
use emumble_core::events::{AppEvent, ConnectionPhase, NoticeLevel, TrustedServerCertSummary};
use emumble_core::ids::ServerEndpointKey;
use mumble_client_protocol::ServerCert;
use tracing::warn;

use super::config::LiveClientCore;
use crate::tls::cert_parse::extract_cert_details;
use crate::tls::tofu::PendingTofuSlot;
use crate::traits::{MumbleConnectRequest, MumbleError, PendingTofuChallenge, TofuResolution};

impl LiveClientCore {
    pub(super) fn handle_certificate_rejected(
        self: &Arc<Self>,
        gen_id: u64,
        request: MumbleConnectRequest,
        pending_slot: &PendingTofuSlot,
        fallback_cert: Option<&ServerCert>,
    ) -> MumbleError {
        let taken = pending_slot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();

        let (challenge, san) = match taken {
            Some(pair) => pair,
            None => build_fallback_challenge(&request.endpoint, fallback_cert),
        };

        {
            let mut guard = self.lock_inner();
            if guard.generation_id != gen_id {
                return MumbleError::ConnectionFailed("connection cancelled".to_owned());
            }
            guard.state.phase = ConnectionPhase::TofuPromptRequired;
            guard.state.active_endpoint = Some(challenge.endpoint.clone());
            guard.state.username = Some(request.username.clone());
            guard.state.pending_tofu = Some(challenge.clone());
            guard.state.last_error = None;
            guard.pending_request = Some(request);
        }

        let endpoint = challenge.endpoint.clone();
        let sha256_hex = challenge.cert.sha256_hex.clone();
        self.emit_for_gen(
            gen_id,
            AppEvent::ConnectionStateChanged(ConnectionPhase::TofuPromptRequired),
        );
        self.emit_for_gen(
            gen_id,
            AppEvent::TofuChallenge {
                endpoint: endpoint.clone(),
                cert: challenge.cert,
                previous_sha256: challenge.previous_sha256,
            },
        );
        self.emit_for_gen(
            gen_id,
            AppEvent::TofuCertDetails {
                endpoint: endpoint.clone(),
                sha256_hex,
                san,
            },
        );

        MumbleError::TofuVerificationRequired(endpoint)
    }

    pub(super) async fn resolve_tofu_decision(
        self: &Arc<Self>,
        decision: TofuResolution,
    ) -> Result<(), EmumbleError> {
        let canonical_endpoint =
            ServerEndpointKey::new(decision.endpoint.host(), decision.endpoint.port())?;

        enum NextAction {
            Reject {
                gen_id: u64,
                msg: String,
                endpoint: ServerEndpointKey,
            },
            Resume(Box<(TrustedServerCertSummary, String, MumbleConnectRequest)>),
        }

        let next = {
            let mut guard = self.lock_inner();
            let Some(pending) = guard.state.pending_tofu.as_ref() else {
                return Err(MumbleError::NoPendingTofu(canonical_endpoint).into());
            };
            if pending.endpoint != canonical_endpoint {
                return Err(MumbleError::NoPendingTofu(canonical_endpoint).into());
            }

            let expected_sha256 = normalize_fingerprint_hex(&pending.cert.sha256_hex)?;
            let actual_sha256 = normalize_fingerprint_hex(&decision.sha256_hex)?;
            if actual_sha256 != expected_sha256 {
                return Err(MumbleError::TofuFingerprintMismatch {
                    endpoint: canonical_endpoint,
                    expected_sha256,
                    actual_sha256,
                }
                .into());
            }

            let pending = guard
                .state
                .pending_tofu
                .take()
                .ok_or_else(|| MumbleError::NoPendingTofu(canonical_endpoint.clone()))?;
            let pending_request = guard.pending_request.take();

            if !decision.accept {
                guard.generation_id = guard.generation_id.wrapping_add(1);
                let gen_id = guard.generation_id;
                let err = MumbleError::TofuRejected(canonical_endpoint.clone());
                let msg = err.to_string();
                guard.state.phase = ConnectionPhase::Disconnected;
                guard.state.active_endpoint = None;
                guard.state.username = None;
                guard.state.last_error = Some(msg.clone());
                NextAction::Reject {
                    gen_id,
                    msg,
                    endpoint: canonical_endpoint,
                }
            } else {
                let request = pending_request.ok_or(MumbleError::InvalidState {
                    operation: "resolve_tofu",
                    phase: guard.state.phase,
                })?;
                NextAction::Resume(Box::new((pending.cert, actual_sha256, request)))
            }
        };

        match next {
            NextAction::Reject {
                gen_id,
                msg,
                endpoint,
            } => {
                warn!(error = %msg, "mumble connection rejected");
                if self.current_generation() == gen_id {
                    self.emit_notice(NoticeLevel::Info, msg);
                    self.emit(AppEvent::ConnectionStateChanged(
                        ConnectionPhase::Disconnected,
                    ));
                }
                Err(MumbleError::TofuRejected(endpoint).into())
            }
            NextAction::Resume(boxed) => {
                let (cert, actual_sha256, request) = *boxed;
                if decision.remember {
                    self.tofu_store.trust_or_replace(&request.endpoint, &cert)?;
                } else {
                    let pin_endpoint =
                        ServerEndpointKey::new(request.endpoint.host(), request.endpoint.port())?;
                    self.session_pins
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .insert((pin_endpoint, actual_sha256));
                }
                self.connect_internal(request, false).await
            }
        }
    }
}

pub(super) fn normalize_fingerprint_hex(raw: &str) -> Result<String, MumbleError> {
    let cleaned: String = raw.trim().chars().filter(|&c| c != ':').collect();
    if cleaned.is_empty()
        || !cleaned.len().is_multiple_of(2)
        || !cleaned.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(MumbleError::InvalidRequest(
            "SHA-256 fingerprint must be non-empty even-length hexadecimal".to_owned(),
        ));
    }
    Ok(cleaned.to_ascii_lowercase())
}

fn build_fallback_challenge(
    endpoint: &ServerEndpointKey,
    server_cert: Option<&ServerCert>,
) -> (PendingTofuChallenge, Vec<String>) {
    let canonical = ServerEndpointKey::new(endpoint.host(), endpoint.port())
        .unwrap_or_else(|_| endpoint.clone());
    if let Some(cert) = server_cert {
        if let Some(leaf) = cert.chain.first()
            && let Ok(details) = extract_cert_details(leaf.as_ref())
        {
            return (
                PendingTofuChallenge {
                    endpoint: canonical,
                    cert: details.to_summary(),
                    previous_sha256: None,
                },
                details.san,
            );
        }
        return (
            PendingTofuChallenge {
                endpoint: canonical,
                cert: TrustedServerCertSummary {
                    sha256_hex: cert.sha256_hex.clone(),
                    sha1_hex: Some(cert.sha1_hex.clone()),
                    subject: None,
                    issuer: cert.issuer.clone(),
                    valid_from: cert.valid_from.clone(),
                    valid_until: cert.valid_until.clone(),
                },
                previous_sha256: None,
            },
            Vec::new(),
        );
    }

    (
        PendingTofuChallenge {
            endpoint: canonical,
            cert: TrustedServerCertSummary {
                sha256_hex: String::new(),
                sha1_hex: None,
                subject: None,
                issuer: None,
                valid_from: None,
                valid_until: None,
            },
            previous_sha256: None,
        },
        Vec::new(),
    )
}
