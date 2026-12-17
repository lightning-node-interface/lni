//! Sends real requests through the Lexe SDK's TLS configuration and HTTP
//! client to a local stand-in for a user node, so the errors classified here
//! are the ones the SDK produces rather than hand-built values.
//!
//! The stand-in uses the node's own mTLS server config, which checks client
//! certificates the way a real node does (revoked, unknown, valid). It speaks
//! HTTP/1.1 rather than the node's HTTP/2; the error kinds the client reports
//! are the same.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use lexe::anyhow;
use lexe_api::{
    error::{ApiError as LexeApiError, GatewayApiError, NodeApiError},
    rest::RestClient,
};
use lexe_common::{
    api::revocable_clients::{GetRevocableClientStatus, RevocableClientStatus},
    env::DeployEnv,
    root_seed::RootSeed,
    time::TimestampMs,
};
use lexe_crypto::{ed25519, rng::SysRng};
use lexe_tls::shared_seed::{
    certs::{EphemeralIssuingCaCert, RevocableClientCert, RevocableIssuingCaCert},
    node_run_server_config, user_node_run_revocable_client_config,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

use super::{lexe_error, lexe_pay_error, PaymentLookup};
use crate::ApiError;

/// Whether the node still accepts the client's certificate.
#[derive(Clone, Copy, Debug)]
enum Client {
    Valid,
    Revoked,
    /// Never issued by this node, or deleted from it.
    Unknown,
}

/// What the stand-in node does with a request it accepted.
#[derive(Clone, Copy, Debug)]
enum Node {
    /// Answers with this HTTP status and body.
    Reply(u16, &'static str),
    /// Reads the request, then closes the connection without answering.
    HangUp,
    /// Reads the request and never answers.
    Stall,
    /// Nothing listens on the port.
    Closed,
}

#[derive(Debug)]
struct ClientStatus(Client);

impl GetRevocableClientStatus for ClientStatus {
    fn get_client_status(
        &self,
        _client_pk: &ed25519::PublicKey,
        _now: TimestampMs,
    ) -> Option<RevocableClientStatus> {
        match self.0 {
            Client::Valid => Some(RevocableClientStatus::Valid),
            Client::Revoked => Some(RevocableClientStatus::Revoked),
            Client::Unknown => None,
        }
    }
}

/// Sends one request from an SDK client to the stand-in node and returns the
/// SDK's error, typed as `E` the way the SDK's node or gateway client types it.
async fn request<E>(client: Client, node: Node) -> anyhow::Error
where
    E: LexeApiError + Send + Sync + 'static,
{
    let seed = RootSeed::new(secrecy::Secret::new([0x42; 32]));
    let mut rng = SysRng::new();
    let eph_ca = EphemeralIssuingCaCert::from_root_seed(&seed);
    let eph_ca_der = eph_ca.serialize_der_self_signed().unwrap();
    let rev_ca = RevocableIssuingCaCert::from_root_seed(&seed);
    let client_cert = RevocableClientCert::generate_from_rng(&mut rng);
    let client_config = user_node_run_revocable_client_config(
        DeployEnv::Dev,
        &eph_ca_der,
        client_cert.serialize_der_ca_signed(&rev_ca).unwrap(),
        client_cert.serialize_key_der(),
    )
    .unwrap();
    let (mut server_config, dns_name) = node_run_server_config(
        &mut rng,
        &eph_ca,
        &eph_ca_der,
        &rev_ca,
        Arc::new(ClientStatus(client)),
    )
    .unwrap();
    // Serve HTTP/1.1 so the stand-in can answer with a plain response.
    Arc::make_mut(&mut server_config).alpn_protocols.clear();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    if matches!(node, Node::Closed) {
        drop(listener);
    } else {
        let acceptor = tokio_rustls::TlsAcceptor::from(server_config);
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            // A rejected client certificate fails here, as on a real node.
            let Ok(mut stream) = acceptor.accept(tcp).await else {
                return;
            };
            let mut buffer = [0u8; 4096];
            let _ = stream.read(&mut buffer).await;
            match node {
                Node::Reply(status, body) => {
                    let response = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\n\
                         content-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(response.as_bytes()).await;
                    let _ = stream.shutdown().await;
                }
                Node::HangUp => drop(stream),
                Node::Stall => tokio::time::sleep(Duration::from_secs(30)).await,
                Node::Closed => unreachable!(),
            }
        });
    }

    // `resolve` only changes DNS, so a proxy from the environment would still
    // take the request away from the local listener.
    let builder = RestClient::client_builder("lni-test")
        .use_preconfigured_tls(client_config)
        .resolve(&dns_name, address)
        .no_proxy();
    let rest =
        RestClient::from_builder(builder, "lni-test", "node", Duration::from_secs(2)).unwrap();
    let url = format!("https://{dns_name}:{}/user/v1/pay_invoice", address.port());
    let started = Instant::now();
    let result = rest
        .send::<serde_json::Value, E>(rest.post(url, &serde_json::json!({})))
        .await;
    assert!(started.elapsed() < Duration::from_secs(10));
    anyhow::Error::new(result.expect_err("the stand-in node never succeeds"))
}

async fn pay(client: Client, node: Node) -> ApiError {
    let error = request::<NodeApiError>(client, node)
        .await
        .context("Failed to pay invoice");
    lexe_pay_error(
        "Failed to pay Lexe invoice",
        "Failed to pay invoice",
        PaymentLookup::InvoiceHash,
        &error,
    )
}

fn nwc_code(error: &ApiError) -> &str {
    match error {
        ApiError::Nwc { code, .. } => code,
        other => panic!("expected an NWC error, got {other:?}"),
    }
}

const INSUFFICIENT_BALANCE: &str = r#"{"code":106,"msg":"Insufficient balance: Tried to pay 5000 sats, but the maximum amount you can send is 1200 sats."}"#;
const HANDLER_TIMED_OUT: &str =
    r#"{"code":6,"msg":"Server timed out handling request: request timed out"}"#;
const AT_CAPACITY: &str = r#"{"code":8,"msg":"Service is at capacity; retry later"}"#;
const UNKNOWN_KIND: &str = r#"{"code":999,"msg":"Something new"}"#;
const CLIENT_AUTH: &str = r#"{"code":9,"msg":"Bearer token expired"}"#;

#[tokio::test]
async fn a_rejected_client_certificate_is_unauthorized_and_sends_nothing() {
    for client in [Client::Revoked, Client::Unknown] {
        let error = pay(client, Node::Reply(200, "{}")).await;
        assert_eq!(nwc_code(&error), "UNAUTHORIZED", "{client:?}: {error:?}");

        let error = lexe_error(
            "Failed to get Lexe node info",
            &request::<NodeApiError>(client, Node::Reply(200, "{}")).await,
        );
        assert_eq!(nwc_code(&error), "UNAUTHORIZED", "{client:?}: {error:?}");
    }
}

#[tokio::test]
async fn the_nodes_refusals_are_failures() {
    let error = pay(Client::Valid, Node::Reply(500, INSUFFICIENT_BALANCE)).await;
    assert_eq!(nwc_code(&error), "INSUFFICIENT_BALANCE", "{error:?}");
    let ApiError::Nwc { message, .. } = error else {
        unreachable!()
    };
    assert!(message.starts_with("Insufficient balance: Tried to pay 5000 sats"));

    let error = pay(Client::Valid, Node::Reply(503, AT_CAPACITY)).await;
    assert_eq!(nwc_code(&error), "RATE_LIMITED", "{error:?}");
}

#[tokio::test]
async fn a_payment_that_may_have_started_is_indeterminate() {
    for node in [
        // The node's handler timed out: Lexe answers `Server`, not `Timeout`.
        Node::Reply(500, HANDLER_TIMED_OUT),
        // A kind this SDK version does not know.
        Node::Reply(500, UNKNOWN_KIND),
        // An unreadable reply, such as a proxy's HTML error page.
        Node::Reply(502, "<html>Bad Gateway</html>"),
        Node::HangUp,
        Node::Stall,
    ] {
        let error = pay(Client::Valid, node).await;
        assert_eq!(
            nwc_code(&error),
            "PAYMENT_INDETERMINATE",
            "{node:?}: {error:?}"
        );
    }
}

#[tokio::test]
async fn a_payment_that_never_connected_is_a_plain_failure() {
    let error = pay(Client::Valid, Node::Closed).await;
    let ApiError::Api { reason } = &error else {
        panic!("expected an API error, got {error:?}");
    };
    assert!(
        reason.starts_with(
            "Failed to pay Lexe invoice: could not connect to the Lexe node, so the payment was \
             not sent"
        ),
        "{reason}"
    );
}

#[tokio::test]
async fn an_unreachable_service_is_a_network_error_outside_payments() {
    let error = lexe_error(
        "Failed to get Lexe node info",
        &request::<NodeApiError>(Client::Valid, Node::Closed).await,
    );
    assert!(matches!(error, ApiError::NetworkError(_)), "{error:?}");

    // Payment lookups ask the gateway first.
    let error = lexe_error(
        "Failed to sync Lexe payments",
        &request::<GatewayApiError>(Client::Valid, Node::Closed)
            .await
            .context("Failed to sync payments"),
    );
    assert!(matches!(error, ApiError::NetworkError(_)), "{error:?}");

    let error = lexe_error(
        "Failed to sync Lexe payments",
        &request::<GatewayApiError>(Client::Valid, Node::Reply(401, CLIENT_AUTH)).await,
    );
    assert_eq!(nwc_code(&error), "UNAUTHORIZED", "{error:?}");
}
