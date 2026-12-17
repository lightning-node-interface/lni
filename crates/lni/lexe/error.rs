//! Maps Lexe SDK errors onto LNI's error variants.
//!
//! The SDK returns opaque `anyhow` errors, but the node's reply inside them is a
//! typed [`NodeApiError`] whose `kind` comes from a fixed set. The kind decides
//! the NWC code through the same normalization the HTTP providers use; only the
//! node's business failures (insufficient balance, no route), which share one
//! kind, fall back to the shared message heuristics.

use lexe::anyhow;
use lexe_api::error::{NodeApiError, NodeErrorKind, ToHttpStatus};

use crate::{
    error_normalization::{map_http_status, map_provider_message, nwc_error},
    ApiError,
};

/// A revoked or unknown client certificate fails the TLS handshake, so by kind
/// it looks like a connection failure; only the text says it is the credential.
/// The SDK also rejects stale credentials locally, with no node reply at all.
const REJECTED_CREDENTIAL_MARKERS: [&str; 3] = [
    "previously revoked",
    "unrecognized cert pk",
    "credentials are out of date",
];

/// Converts an error from any Lexe SDK call that sends no payment.
pub(crate) fn lexe_error(context: &str, error: &anyhow::Error) -> ApiError {
    let Some(reply) = node_reply(error) else {
        if is_rejected_credential(&format!("{error:#}")) {
            return nwc_error("UNAUTHORIZED", tidy(&format!("{error:#}")));
        }
        return ApiError::Api {
            reason: format!("{context}: {error:#}"),
        };
    };
    if is_rejected_credential(&reply.msg) {
        return nwc_error("UNAUTHORIZED", tidy(&reply.msg));
    }

    match reply.kind {
        NodeErrorKind::Connect | NodeErrorKind::Timeout => {
            ApiError::NetworkError(format!("{context}: {}", tidy(&reply.msg)))
        }
        _ => nwc_error(nwc_code(reply), tidy(&reply.msg)),
    }
}

/// Converts an error from a Lexe call that pays: `pay_invoice` or `pay_offer`.
///
/// `submit_context` is the context the SDK adds when the node refuses or never
/// receives the payment request ("Failed to pay invoice"). Any other error came
/// from waiting on a payment Lexe had already accepted, and a request that timed
/// out or got an unreadable reply may have been accepted too: both report an
/// unknown outcome, so callers look the payment up instead of paying again.
///
/// A connection that never opened (DNS, TCP or TLS) sent nothing, so it is a
/// plain failure the caller may retry. It is not a `NetworkError`, because
/// callers must treat a network error during a payment as an unknown outcome.
pub(crate) fn lexe_pay_error(
    context: &str,
    submit_context: &str,
    error: &anyhow::Error,
) -> ApiError {
    if error.to_string() != submit_context {
        return indeterminate_payment_error(format!("{error:#}"));
    }

    match node_reply(error) {
        Some(reply)
            if matches!(
                reply.kind,
                NodeErrorKind::Timeout | NodeErrorKind::Decode | NodeErrorKind::UnknownReqwest
            ) =>
        {
            indeterminate_payment_error(format!("{error:#}"))
        }
        Some(reply)
            if matches!(reply.kind, NodeErrorKind::Connect)
                && !is_rejected_credential(&reply.msg) =>
        {
            ApiError::Api {
                reason: format!(
                    "{context}: could not connect to the Lexe node, so the payment was not sent: {}",
                    tidy(&reply.msg)
                ),
            }
        }
        _ => lexe_error(context, error),
    }
}

pub(crate) fn indeterminate_payment_error(detail: impl std::fmt::Display) -> ApiError {
    nwc_error(
        "PAYMENT_INDETERMINATE",
        format!(
            "Lexe payment outcome is indeterminate ({detail}); \
             call lookup_invoice with the invoice payment hash before retrying"
        ),
    )
}

fn node_reply(error: &anyhow::Error) -> Option<&NodeApiError> {
    error
        .chain()
        .find_map(|cause| cause.downcast_ref::<NodeApiError>())
}

fn nwc_code(reply: &NodeApiError) -> &'static str {
    match reply.kind {
        NodeErrorKind::AtCapacity => Some("RATE_LIMITED"),
        // Balance, routing and invoice failures all arrive as these kinds, with
        // the reason only in the node's message.
        NodeErrorKind::Command | NodeErrorKind::General | NodeErrorKind::Rejection => {
            map_provider_message(Some(&reply.msg))
        }
        _ => map_http_status(Some(reply.kind.to_http_status().as_u16()))
            .or_else(|| map_provider_message(Some(&reply.msg))),
    }
    .unwrap_or("OTHER")
}

fn is_rejected_credential(message: &str) -> bool {
    let message = message.to_lowercase();
    REJECTED_CREDENTIAL_MARKERS
        .iter()
        .any(|marker| message.contains(marker))
}

/// Collapses whitespace: some of Lexe's messages carry stray line breaks.
fn tidy(message: &str) -> String {
    message.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(kind: NodeErrorKind, msg: &str) -> anyhow::Error {
        anyhow::Error::new(NodeApiError {
            kind,
            msg: msg.to_owned(),
            ..Default::default()
        })
    }

    fn submitted(kind: NodeErrorKind, msg: &str) -> anyhow::Error {
        reply(kind, msg).context("Failed to pay invoice")
    }

    fn pay(error: anyhow::Error) -> ApiError {
        lexe_pay_error(
            "Failed to pay Lexe invoice",
            "Failed to pay invoice",
            &error,
        )
    }

    fn nwc(error: ApiError) -> (String, String) {
        match error {
            ApiError::Nwc { code, message } => (code, message),
            other => panic!("expected an NWC error, got {other:?}"),
        }
    }

    #[test]
    fn insufficient_balance_keeps_lexes_explanation() {
        let (code, message) = nwc(pay(submitted(
            NodeErrorKind::Command,
            "Insufficient balance: Tried to pay 5000 sats, but the maximum amount you \
             can send is 1200 sats, after \n                 accounting for the channel reserve.",
        )));
        assert_eq!(code, "INSUFFICIENT_BALANCE");
        assert_eq!(
            message,
            "Insufficient balance: Tried to pay 5000 sats, but the maximum amount you can send \
             is 1200 sats, after accounting for the channel reserve."
        );
    }

    #[test]
    fn routing_failure_is_a_failed_payment() {
        let (code, _) = nwc(pay(submitted(
            NodeErrorKind::Command,
            "Couldn't route to this recipient with any amount: no path found",
        )));
        assert_eq!(code, "PAYMENT_FAILED");
    }

    #[test]
    fn unexplained_command_failure_is_other() {
        let (code, message) = nwc(pay(submitted(
            NodeErrorKind::Command,
            "Invoice is for a different network",
        )));
        assert_eq!(code, "OTHER");
        assert_eq!(message, "Invoice is for a different network");
    }

    #[test]
    fn kinds_map_to_nwc_codes() {
        for (kind, expected) in [
            (NodeErrorKind::ClientAuth, "UNAUTHORIZED"),
            (NodeErrorKind::BadAuth, "UNAUTHORIZED"),
            (NodeErrorKind::InsufficientScope, "RESTRICTED"),
            (NodeErrorKind::NotFound, "NOT_FOUND"),
            (NodeErrorKind::AtCapacity, "RATE_LIMITED"),
            (NodeErrorKind::Server, "INTERNAL"),
            (NodeErrorKind::Proxy, "INTERNAL"),
            (NodeErrorKind::Provision, "INTERNAL"),
            (NodeErrorKind::WrongUserPk, "OTHER"),
        ] {
            let (code, _) = nwc(lexe_error(
                "Failed to get Lexe node info",
                &reply(kind, "detail"),
            ));
            assert_eq!(code, expected, "{kind:?}");
        }
    }

    #[test]
    fn the_kind_outranks_the_message_heuristics() {
        let (code, _) = nwc(lexe_error(
            "Failed to get Lexe node info",
            &reply(
                NodeErrorKind::InsufficientScope,
                "Insufficient scope: read_info",
            ),
        ));
        assert_eq!(code, "RESTRICTED");
    }

    #[test]
    fn a_revoked_client_certificate_is_unauthorized_not_a_network_error() {
        let (code, _) = nwc(pay(submitted(
            NodeErrorKind::Connect,
            "error sending request: client error (Connect): Client was previously revoked",
        )));
        assert_eq!(code, "UNAUTHORIZED");
    }

    #[test]
    fn stale_credentials_rejected_by_the_sdk_are_unauthorized() {
        let error = anyhow::anyhow!(
            "Client credentials are out of date. Please create a new one from within the Lexe wallet app."
        );
        let (code, _) = nwc(lexe_error("Failed to initialize Lexe wallet", &error));
        assert_eq!(code, "UNAUTHORIZED");
    }

    #[test]
    fn an_unreachable_node_is_a_network_error() {
        let error = lexe_error(
            "Failed to get Lexe node info",
            &reply(
                NodeErrorKind::Connect,
                "error sending request: connection refused",
            ),
        );
        assert!(matches!(error, ApiError::NetworkError(_)), "{error:?}");
    }

    #[test]
    fn a_payment_that_never_connected_is_a_plain_failure() {
        let error = pay(submitted(
            NodeErrorKind::Connect,
            "error sending request: connection refused",
        ));
        let ApiError::Api { reason } = error else {
            panic!("expected an API error, got {error:?}");
        };
        assert_eq!(
            reason,
            "Failed to pay Lexe invoice: could not connect to the Lexe node, \
             so the payment was not sent: error sending request: connection refused"
        );
    }

    #[test]
    fn a_payment_request_that_may_have_arrived_is_indeterminate() {
        for kind in [
            NodeErrorKind::Timeout,
            NodeErrorKind::Decode,
            NodeErrorKind::UnknownReqwest,
        ] {
            let (code, message) = nwc(pay(submitted(kind, "request failed")));
            assert_eq!(code, "PAYMENT_INDETERMINATE", "{kind:?}");
            assert!(message.contains("lookup_invoice"));
        }
    }

    #[test]
    fn failures_after_lexe_accepted_the_payment_are_indeterminate() {
        let error =
            reply(NodeErrorKind::Connect, "connection reset").context("Failed to poll payments");
        let (code, _) = nwc(pay(error));
        assert_eq!(code, "PAYMENT_INDETERMINATE");
    }

    #[test]
    fn errors_without_a_node_reply_keep_the_cause_chain() {
        let error = anyhow::anyhow!("disk full").context("Failed to open payments db");
        let ApiError::Api { reason } = lexe_error("Failed to sync Lexe payments", &error) else {
            panic!("expected an API error");
        };
        assert_eq!(
            reason,
            "Failed to sync Lexe payments: Failed to open payments db: disk full"
        );
    }
}
