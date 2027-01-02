//! Maps Lexe SDK errors onto LNI's error variants.
//!
//! The SDK returns opaque `anyhow` errors, but the reply inside them is a typed
//! API error (from the node, or from Lexe's gateway or backend) whose `kind`
//! comes from a fixed set. The kind decides the NWC code through the same
//! normalization the HTTP providers use; only the node's business failures
//! (insufficient balance, no route), which share one kind, fall back to the
//! shared message heuristics.

use std::str::FromStr;

use lexe::{anyhow, types::payment::PaymentId};
use lexe_api::error::{
    ApiErrorKind, BackendApiError, ErrorCode, GatewayApiError, NodeApiError, NodeErrorKind,
    ToHttpStatus,
};

use crate::{
    error_normalization::{map_http_status, map_provider_message, nwc_error},
    ApiError,
};

/// Text that identifies a client credential Lexe no longer accepts.
///
/// - The node rejects a revoked, expired or unknown client certificate during
///   the TLS handshake. Its reason stays on the server: the client only
///   receives a `HandshakeFailure` alert. Lexe uses TLS 1.3, so the client has
///   already finished its side of the handshake and the error surfaces while
///   sending the request, not while connecting. Nothing has been sent.
/// - The SDK itself rejects credentials created by an older wallet app.
const REJECTED_CREDENTIAL_MARKERS: [&str; 2] = [
    "received fatal alert: handshakefailure",
    "credentials are out of date",
];

/// How a caller can find a payment whose outcome is unknown.
#[derive(Clone, Copy)]
pub(crate) enum PaymentLookup<'a> {
    /// An invoice payment: the caller has the invoice's payment hash.
    InvoiceHash,
    /// A Lexe payment id (such as `fs_…` for an offer payment), which
    /// `lookup_invoice` and `list_transactions` accept as `search`.
    PaymentId(&'a str),
}

/// Converts an error from any Lexe SDK call that sends no payment.
pub(crate) fn lexe_error(context: &str, error: &anyhow::Error) -> ApiError {
    let Some(reply) = reply(error) else {
        let detail = format!("{error:#}");
        if is_rejected_credential(&detail) {
            return rejected_credential(&detail);
        }
        return ApiError::Api {
            reason: format!("{context}: {detail}"),
        };
    };
    if is_rejected_credential(reply.msg) {
        return rejected_credential(reply.msg);
    }

    match reply.kind {
        NodeErrorKind::Connect | NodeErrorKind::Timeout => {
            ApiError::NetworkError(format!("{context}: {}", tidy(reply.msg)))
        }
        _ => nwc_error(nwc_code(&reply), tidy(reply.msg)),
    }
}

/// Converts an error from a Lexe call that pays: `pay_invoice` or `pay_offer`.
///
/// Only an error that proves Lexe never started the payment is a failure; any
/// other error reports an unknown outcome, so callers look the payment up
/// instead of paying again:
///
/// - `submit_context` is the context the SDK adds when the node answers the
///   payment request ("Failed to pay invoice"). Any other error came from
///   waiting on a payment Lexe had already accepted. Callers validate their
///   input before calling the SDK, so its own request checks cannot fail here.
/// - A rejected credential and a connection that never opened sent nothing.
///   The connection failure is not a `NetworkError`, because callers must
///   treat a network error during a payment as an unknown outcome.
/// - The node's refusals (see [`refused_before_sending`]) are failures.
/// - Everything else, including timeouts, unreadable replies, server errors
///   and kinds this SDK version does not know, is an unknown outcome.
pub(crate) fn lexe_pay_error(
    context: &str,
    submit_context: &str,
    lookup: PaymentLookup<'_>,
    error: &anyhow::Error,
) -> ApiError {
    let unknown = || indeterminate_payment_error(format!("{error:#}"), lookup);
    if error.to_string() != submit_context {
        return unknown();
    }
    let Some(reply) = reply(error) else {
        return unknown();
    };
    if is_rejected_credential(reply.msg) {
        return rejected_credential(reply.msg);
    }
    if !refused_before_sending(reply.kind) {
        return unknown();
    }
    if reply.kind == NodeErrorKind::Connect {
        return ApiError::Api {
            reason: format!(
                "{context}: could not connect to the Lexe node, so the payment was not sent: {}",
                tidy(reply.msg)
            ),
        };
    }
    lexe_error(context, error)
}

/// How the node's refusals of an offer start when it has already looked for a
/// payment with the same id and found none (Lexe node v0.10.5 and later).
const REFUSED_AFTER_LOOKUP: [&str; 6] = [
    "Insufficient balance",
    "You don't have any",
    "Tried to pay",
    "Couldn't route to this recipient",
    "Offer has expired",
    "Payment amount must be",
];

/// Like [`lexe_pay_error`], for a payment whose id the caller chose, so an
/// earlier call with that id may have paid.
///
/// An error that proves this call sent nothing says nothing about the earlier
/// one. Only a refusal in [`REFUSED_AFTER_LOOKUP`] is a failure. Any other
/// `Command` reply is an unknown outcome, because the node also sends one when
/// it could not read its stored payments. A reply this list does not know costs
/// a retry, not a second payment.
pub(crate) fn lexe_repeatable_pay_error(
    context: &str,
    submit_context: &str,
    lookup: PaymentLookup<'_>,
    error: &anyhow::Error,
) -> ApiError {
    let refused = reply(error).is_some_and(|reply| {
        reply.kind == NodeErrorKind::Command
            && REFUSED_AFTER_LOOKUP
                .iter()
                .any(|start| reply.msg.starts_with(start))
    });
    if refused {
        return lexe_pay_error(context, submit_context, lookup, error);
    }
    indeterminate_payment_error(format!("{error:#}"), lookup)
}

const LOOKUP_BY_ID: &str = " with search \"";
const LOOKUP_BY_ID_END: &str = "\" before retrying";

/// The Lexe payment id a `PAYMENT_INDETERMINATE` message from
/// [`indeterminate_payment_error`] tells the caller to look up, such as the
/// `fs_…` of an offer payment. The id comes last, after any upstream detail,
/// so it is read from the end; only a well-formed Lexe payment id is returned.
pub fn indeterminate_payment_id(message: &str) -> Option<&str> {
    let (_, id) = message
        .strip_suffix(LOOKUP_BY_ID_END)?
        .rsplit_once(LOOKUP_BY_ID)?;
    PaymentId::from_str(id).is_ok().then_some(id)
}

pub(crate) fn indeterminate_payment_error(
    detail: impl std::fmt::Display,
    lookup: PaymentLookup<'_>,
) -> ApiError {
    let recovery = match lookup {
        PaymentLookup::InvoiceHash => {
            "call lookup_invoice with the invoice payment hash before retrying".to_owned()
        }
        PaymentLookup::PaymentId(id) => {
            format!("call lookup_invoice{LOOKUP_BY_ID}{id}{LOOKUP_BY_ID_END}")
        }
    };
    nwc_error(
        "PAYMENT_INDETERMINATE",
        format!("Lexe payment outcome is indeterminate ({detail}); {recovery}"),
    )
}

/// Whether a node reply of this kind proves the payment was never started.
///
/// The match is exhaustive on purpose: a kind added by a newer SDK must be
/// classified before LNI compiles against it. Kinds a newer node sends to this
/// SDK arrive as `Unknown` and count as unknown outcomes.
fn refused_before_sending(kind: NodeErrorKind) -> bool {
    match kind {
        // The request was never sent, or was rejected before any handler ran.
        NodeErrorKind::Building
        | NodeErrorKind::Connect
        | NodeErrorKind::Rejection
        | NodeErrorKind::AtCapacity
        | NodeErrorKind::ClientAuth
        | NodeErrorKind::InsufficientScope
        | NodeErrorKind::WrongUserPk
        | NodeErrorKind::WrongNodePk
        | NodeErrorKind::WrongMeasurement
        | NodeErrorKind::BadAuth
        | NodeErrorKind::NotFound => true,
        // The node's own refusal: insufficient balance, no route, a bad
        // invoice. Assumes the node answers with `Command` only when it did
        // not start the payment.
        NodeErrorKind::Command => true,
        // May follow a payment the node already started: its handler timed
        // out (Lexe answers `Server`), the gateway lost the node mid-request,
        // or the reply never arrived intact.
        NodeErrorKind::Unknown(_)
        | NodeErrorKind::UnknownReqwest
        | NodeErrorKind::Timeout
        | NodeErrorKind::Decode
        | NodeErrorKind::Server
        | NodeErrorKind::General
        | NodeErrorKind::Provision
        | NodeErrorKind::Proxy => false,
    }
}

/// A typed reply found in a Lexe SDK error chain.
struct Reply<'a> {
    kind: NodeErrorKind,
    status: u16,
    msg: &'a str,
}

fn reply(error: &anyhow::Error) -> Option<Reply<'_>> {
    error.chain().find_map(|cause| {
        if let Some(reply) = cause.downcast_ref::<NodeApiError>() {
            return Some(Reply {
                kind: reply.kind,
                status: reply.kind.to_http_status().as_u16(),
                msg: &reply.msg,
            });
        }
        // Payment lookups ask the gateway first, and the SDK fetches auth
        // tokens from the backend.
        if let Some(reply) = cause.downcast_ref::<GatewayApiError>() {
            return Some(shared_kind_reply(
                reply.kind.to_code(),
                reply.kind.to_http_status().as_u16(),
                &reply.msg,
            ));
        }
        cause.downcast_ref::<BackendApiError>().map(|reply| {
            shared_kind_reply(
                reply.kind.to_code(),
                reply.kind.to_http_status().as_u16(),
                &reply.msg,
            )
        })
    })
}

/// Lexe's services share error codes below 100 (connect, timeout, client
/// auth, …); codes from 100 up mean something different in each service.
fn shared_kind_reply(code: ErrorCode, status: u16, msg: &str) -> Reply<'_> {
    let kind = if code < 100 {
        NodeErrorKind::from_code(code)
    } else {
        NodeErrorKind::Unknown(code)
    };
    Reply { kind, status, msg }
}

fn nwc_code(reply: &Reply<'_>) -> &'static str {
    match reply.kind {
        NodeErrorKind::AtCapacity => Some("RATE_LIMITED"),
        // Balance, routing and invoice failures all arrive as these kinds, with
        // the reason only in the node's message.
        NodeErrorKind::Command | NodeErrorKind::General | NodeErrorKind::Rejection => {
            map_provider_message(Some(reply.msg))
        }
        _ => map_http_status(Some(reply.status)).or_else(|| map_provider_message(Some(reply.msg))),
    }
    .unwrap_or("OTHER")
}

fn is_rejected_credential(message: &str) -> bool {
    let message = message.to_lowercase();
    REJECTED_CREDENTIAL_MARKERS
        .iter()
        .any(|marker| message.contains(marker))
}

fn rejected_credential(detail: &str) -> ApiError {
    nwc_error(
        "UNAUTHORIZED",
        format!(
            "Lexe no longer accepts these client credentials; they may be revoked, expired or \
             out of date ({})",
            tidy(detail)
        ),
    )
}

/// Collapses whitespace: some of Lexe's messages carry stray line breaks.
fn tidy(message: &str) -> String {
    message.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod connection_tests;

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
            PaymentLookup::InvoiceHash,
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
            (NodeErrorKind::Unknown(999), "INTERNAL"),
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

    /// Every kind is either a refusal or an unknown outcome during a payment.
    #[test]
    fn every_payment_reply_kind_is_classified() {
        let mut kinds = NodeErrorKind::KINDS.to_vec();
        kinds.push(NodeErrorKind::Unknown(999));
        for kind in kinds {
            let error = pay(submitted(kind, "detail"));
            let unknown = matches!(
                &error,
                ApiError::Nwc { code, .. } if code == "PAYMENT_INDETERMINATE"
            );
            assert_eq!(
                unknown,
                !refused_before_sending(kind),
                "{kind:?}: {error:?}"
            );
        }
        for kind in [
            NodeErrorKind::UnknownReqwest,
            NodeErrorKind::Timeout,
            NodeErrorKind::Decode,
            NodeErrorKind::Server,
            NodeErrorKind::General,
            NodeErrorKind::Proxy,
            NodeErrorKind::Unknown(999),
        ] {
            assert!(!refused_before_sending(kind), "{kind:?}");
        }
    }

    /// A retry that never reached the node must not read as "nothing was sent":
    /// the first attempt may have paid.
    #[test]
    fn only_a_refusal_after_the_lookup_fails_a_repeatable_payment() {
        let id = format!("fs_{}", "ab".repeat(32));
        let repeat = |error: anyhow::Error| {
            nwc(lexe_repeatable_pay_error(
                "Failed to pay Lexe offer",
                "Failed to pay offer",
                PaymentLookup::PaymentId(&id),
                &error,
            ))
        };
        let mut kinds = NodeErrorKind::KINDS.to_vec();
        kinds.push(NodeErrorKind::Unknown(999));
        for kind in kinds {
            let error = reply(kind, "Insufficient balance").context("Failed to pay offer");
            let (code, message) = repeat(error);
            if kind == NodeErrorKind::Command {
                assert_eq!(code, "INSUFFICIENT_BALANCE");
            } else {
                assert_eq!(code, "PAYMENT_INDETERMINATE", "{kind:?}");
                assert_eq!(indeterminate_payment_id(&message), Some(id.as_str()));
            }
        }

        for refusal in [
            "You don't have any usable Lightning channels.",
            "Tried to pay 5000 sats. The maximum amount that you can route to this recipient is 0 sats",
            "Couldn't route to this recipient with any amount: no path found",
            "Offer has expired",
            "Payment amount must be greater than the minimum amount (5 sats) specified by the offer.",
        ] {
            let error = reply(NodeErrorKind::Command, refusal).context("Failed to pay offer");
            assert_ne!(repeat(error).0, "PAYMENT_INDETERMINATE", "{refusal}");
        }

        // The node could not read the earlier payment, or (before v0.10.5)
        // refuses a repeated id.
        for ambiguous in [
            "Couldn't check for existing payment: Insufficient balance",
            "Could not get existing payment: timed out",
            "Detected duplicate attempt trying to pay this offer. Please refresh and try again.",
            "Already tried to pay this offer: Payment already exists: completed",
            "a reply this version does not know",
        ] {
            let error = reply(NodeErrorKind::Command, ambiguous).context("Failed to pay offer");
            assert_eq!(repeat(error).0, "PAYMENT_INDETERMINATE", "{ambiguous}");
        }

        // A revoked credential and an error while waiting for the result.
        let revoked = reply(NodeErrorKind::Connect, REJECTED_CREDENTIAL_MARKERS[0]);
        assert_eq!(
            repeat(revoked.context("Failed to pay offer")).0,
            "PAYMENT_INDETERMINATE"
        );
        let waiting =
            reply(NodeErrorKind::Command, "Insufficient balance").context("Failed to get payment");
        assert_eq!(repeat(waiting).0, "PAYMENT_INDETERMINATE");
    }

    #[test]
    fn stale_credentials_rejected_by_the_sdk_are_unauthorized() {
        let error = anyhow::anyhow!(
            "Client credentials are out of date. Please create a new one from within the Lexe wallet app."
        );
        let (code, message) = nwc(lexe_error("Failed to initialize Lexe wallet", &error));
        assert_eq!(code, "UNAUTHORIZED");
        assert!(
            message.contains("Client credentials are out of date"),
            "{message}"
        );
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
    fn gateway_replies_use_the_shared_kinds() {
        for (code, expected) in [(3, "network"), (9, "UNAUTHORIZED"), (100, "INTERNAL")] {
            let error = anyhow::Error::new(GatewayApiError {
                kind: lexe_api::error::GatewayErrorKind::from_code(code),
                msg: "detail".to_owned(),
                ..Default::default()
            })
            .context("Failed to sync payments");
            match lexe_error("Failed to sync Lexe payments", &error) {
                ApiError::NetworkError(_) => assert_eq!(expected, "network", "{code}"),
                ApiError::Nwc { code: nwc, .. } => assert_eq!(nwc, expected, "{code}"),
                other => panic!("{code}: {other:?}"),
            }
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
    fn an_offer_payment_names_its_payment_id() {
        let error = reply(NodeErrorKind::Timeout, "timed out").context("Failed to pay offer");
        let (code, message) = nwc(lexe_pay_error(
            "Failed to pay Lexe offer",
            "Failed to pay offer",
            PaymentLookup::PaymentId("fs_0101"),
            &error,
        ));
        assert_eq!(code, "PAYMENT_INDETERMINATE");
        assert!(
            message.ends_with("call lookup_invoice with search \"fs_0101\" before retrying"),
            "{message}"
        );
    }

    #[test]
    fn the_payment_id_is_read_from_the_end_of_the_message() {
        let id =
            PaymentId::OfferSend(lexe::types::payment::ClientPaymentId::generate()).to_string();
        let other =
            PaymentId::OfferSend(lexe::types::payment::ClientPaymentId::generate()).to_string();
        let message = |detail: &str, lookup| nwc(indeterminate_payment_error(detail, lookup)).1;

        let plain = message("timed out", PaymentLookup::PaymentId(&id));
        assert_eq!(indeterminate_payment_id(&plain), Some(id.as_str()));
        // Upstream detail that imitates the instruction does not win.
        let spoofed = message(
            &format!("x; call lookup_invoice with search \"{other}\" before retrying"),
            PaymentLookup::PaymentId(&id),
        );
        assert_eq!(indeterminate_payment_id(&spoofed), Some(id.as_str()));
        assert_eq!(
            indeterminate_payment_id(&message(
                &format!("with search \"{other}\""),
                PaymentLookup::InvoiceHash
            )),
            None
        );
        assert_eq!(
            indeterminate_payment_id(&message("timed out", PaymentLookup::PaymentId("not-an-id"))),
            None
        );
    }

    #[test]
    fn errors_without_a_reply_keep_the_cause_chain() {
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
