use std::{path::PathBuf, sync::Arc};

use lexe::{
    config::WalletEnvConfig,
    types::auth::{ClientCredentials, CredentialsRef},
    wallet::LexeWallet,
};
#[cfg(feature = "napi_rs")]
use napi_derive::napi;

use crate::{
    ApiError, CreateInvoiceParams, CreateOfferParams, ListTransactionsParams, LookupInvoiceParams,
    NodeInfo, Offer, PayInvoiceParams, PayInvoiceResponse, Permissions, Transaction,
};

use super::address;

/// Receiving features supported by the authenticated node, not the mobile app.
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "napi_rs", napi(object))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LexeReceivingCapabilities {
    pub node_version: String,
    pub exclusive_addresses: bool,
}

/// The result of syncing an exclusive receiving address with Lexe.
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "napi_rs", napi(object))]
#[derive(Clone, Debug)]
pub struct LexeAddressCheck {
    pub received_txids: Vec<String>,
    pub synced_block_height: u32,
}

/// Authenticated credential grants returned by the Lexe node.
/// Unlike `get_permissions`, this describes this client's authorization.
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "napi_rs", napi(object))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LexeClientInfo {
    pub kind: String,
    pub client_pubkey: Option<String>,
    pub label: Option<String>,
    pub created_at_ms: Option<i64>,
    pub expires_at_ms: Option<i64>,
    pub scopes: Vec<String>,
    pub permissions: Vec<String>,
    pub effective_permissions: Vec<String>,
}

/// Lexe's human-readable Bitcoin and Lightning receiving addresses.
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "napi_rs", napi(object))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LexeHumanBitcoinAddress {
    pub human_bitcoin_address: String,
    pub lightning_address: String,
    pub offer: String,
    pub updatable: bool,
}

/// Options for paying a BOLT 12 offer.
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "napi_rs", napi(object))]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LexePayOfferOptions {
    /// 64 lowercase hex characters that identify this payment. Lexe pays a key at
    /// most once, so use a new key for each payment and the same key, offer and
    /// amount to retry it. If Lexe already has the payment, a retry waits while
    /// it is pending, returns it if it completed and fails if it failed. This
    /// needs Lexe node v0.10.5 or later; older nodes refuse a repeated key.
    /// Without a key, every call is a new payment.
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub idempotency_key: Option<String>,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone)]
pub struct LexeConfig {
    /// Portable client credentials exported by the Lexe app.
    pub client_credentials: String,
    /// Base directory for Lexe's local payment cache.
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub data_dir: Option<String>,
    /// `mainnet` (default), `testnet`, or `testnet3`.
    #[cfg_attr(feature = "uniffi", uniffi(default = Some("mainnet")))]
    pub network: Option<String>,
}

impl Default for LexeConfig {
    fn default() -> Self {
        Self {
            client_credentials: String::new(),
            data_dir: None,
            network: Some("mainnet".to_owned()),
        }
    }
}

impl std::fmt::Debug for LexeConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LexeConfig")
            .field("client_credentials", &"<redacted>")
            .field("data_dir", &"<redacted>")
            .field("network", &self.network)
            .finish()
    }
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Object))]
#[derive(Clone)]
pub struct LexeNode {
    pub config: LexeConfig,
    wallet: Arc<LexeWallet>,
    network: String,
}

impl std::fmt::Debug for LexeNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LexeNode")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

#[cfg_attr(feature = "uniffi", uniffi::export)]
impl LexeNode {
    #[cfg_attr(feature = "uniffi", uniffi::constructor)]
    pub fn new(config: LexeConfig) -> Result<Self, ApiError> {
        Self::new_with_persistence(config, true)
    }
}

impl LexeNode {
    /// Initialize without a local payment database for short-lived server processes.
    /// Payment history operations that require the database are unavailable.
    pub fn new_stateless(config: LexeConfig) -> Result<Self, ApiError> {
        Self::new_with_persistence(config, false)
    }

    fn new_with_persistence(config: LexeConfig, persistent: bool) -> Result<Self, ApiError> {
        if config.client_credentials.trim().is_empty() {
            return Err(ApiError::InvalidInput(
                "client_credentials must not be empty".to_owned(),
            ));
        }

        let (env_config, network) = match config.network.as_deref() {
            None | Some("") | Some("mainnet") | Some("bitcoin") => {
                (WalletEnvConfig::mainnet(), "mainnet")
            }
            Some("testnet") | Some("testnet3") => (WalletEnvConfig::testnet3(), "testnet3"),
            Some(network) => {
                return Err(ApiError::InvalidInput(format!(
                    "Unsupported Lexe network: {network}"
                )));
            }
        };

        let credentials =
            ClientCredentials::from_string(&config.client_credentials).map_err(|error| {
                ApiError::InvalidInput(format!("Invalid Lexe client credentials: {error}"))
            })?;
        let data_dir = config
            .data_dir
            .as_deref()
            .filter(|path| !path.is_empty())
            .map(PathBuf::from);
        let wallet = if persistent {
            LexeWallet::load_or_fresh(env_config, CredentialsRef::from(&credentials), data_dir)
        } else {
            LexeWallet::without_db(env_config, CredentialsRef::from(&credentials))
        }
        .map_err(|error| super::error::lexe_error("Failed to initialize Lexe wallet", &error))?;

        Ok(Self {
            config,
            wallet: Arc::new(wallet),
            network: network.to_owned(),
        })
    }
}

#[cfg_attr(feature = "uniffi", uniffi::export(async_runtime = "tokio"))]
impl LexeNode {
    pub async fn get_permissions(&self) -> Result<Permissions, ApiError> {
        Ok(crate::lexe::api::permissions())
    }

    pub async fn get_client_info(&self) -> Result<LexeClientInfo, ApiError> {
        crate::lexe::api::get_client_info(&self.wallet).await
    }

    pub async fn get_info(&self) -> Result<NodeInfo, ApiError> {
        crate::lexe::api::get_info(&self.wallet, &self.network).await
    }

    /// Inspect receiving support without allocating an address. Requires read_info.
    pub async fn get_receiving_capabilities(&self) -> Result<LexeReceivingCapabilities, ApiError> {
        address::get_receiving_capabilities(&self.wallet).await
    }

    pub async fn get_human_bitcoin_address(&self) -> Result<LexeHumanBitcoinAddress, ApiError> {
        crate::lexe::api::get_human_bitcoin_address(&self.wallet).await
    }

    pub async fn get_next_unused_address(&self) -> Result<String, ApiError> {
        let response = self
            .wallet
            .get_next_unused_address()
            .await
            .map_err(|error| {
                super::error::lexe_error("Failed to get Lexe receiving address", &error)
            })?;
        let network = if self.network == "mainnet" {
            "bitcoin"
        } else {
            "testnet"
        }
        .parse()
        .map_err(|_| ApiError::Api {
            reason: "Invalid Lexe Bitcoin network".to_owned(),
        })?;
        let address = response
            .address
            .require_network(network)
            .map_err(|_| ApiError::Api {
                reason: "Lexe receiving address has the wrong network".to_owned(),
            })?;
        Ok(address.to_string())
    }

    /// Return an address that is never issued to another caller or checkout.
    /// Requires node v0.10.9; incoming funds must be synced with `check_address`.
    pub async fn get_exclusive_address(&self) -> Result<String, ApiError> {
        address::get_exclusive_address(&self.wallet, &self.network).await
    }

    /// Record incoming funds to an exclusive address in the Lexe wallet.
    /// The synced chain height may be supplied on the next check.
    pub async fn check_address(
        &self,
        address: String,
        synced_block_height: Option<u32>,
    ) -> Result<LexeAddressCheck, ApiError> {
        address::check_address(&self.wallet, &self.network, &address, synced_block_height).await
    }

    pub async fn create_invoice(
        &self,
        params: CreateInvoiceParams,
    ) -> Result<Transaction, ApiError> {
        crate::lexe::api::create_invoice(&self.wallet, params).await
    }

    pub async fn pay_invoice(
        &self,
        params: PayInvoiceParams,
    ) -> Result<PayInvoiceResponse, ApiError> {
        crate::lexe::api::pay_invoice(&self.wallet, params).await
    }

    /// Fetch a wallet-specific miner fee estimate without submitting a payment.
    /// Reuse the same idempotency key when refreshing before submission.
    pub async fn prepare_onchain_transaction(
        &self,
        params: crate::PrepareOnchainTransactionParams,
    ) -> Result<crate::OnchainTransaction, ApiError> {
        super::onchain::prepare(&self.wallet, params, &self.network).await
    }

    pub async fn pay_onchain(
        &self,
        transaction: crate::OnchainTransaction,
    ) -> Result<crate::PayOnchainResponse, ApiError> {
        self.pay_onchain_with_options(transaction, crate::PayOnchainOptions::default())
            .await
    }

    pub async fn pay_onchain_with_options(
        &self,
        transaction: crate::OnchainTransaction,
        options: crate::PayOnchainOptions,
    ) -> Result<crate::PayOnchainResponse, ApiError> {
        super::onchain::pay(&self.wallet, transaction, options, &self.network).await
    }

    pub async fn create_offer(&self, params: CreateOfferParams) -> Result<Offer, ApiError> {
        crate::lexe::api::create_offer(&self.wallet, params).await
    }

    pub async fn get_offer(&self, _search: Option<String>) -> Result<Offer, ApiError> {
        Err(ApiError::Api {
            reason: "get_offer is not available in the Lexe Rust SDK".to_owned(),
        })
    }

    pub async fn list_offers(&self, _search: Option<String>) -> Result<Vec<Offer>, ApiError> {
        Err(ApiError::Api {
            reason: "list_offers is not available in the Lexe Rust SDK".to_owned(),
        })
    }

    pub async fn pay_offer(
        &self,
        offer: String,
        amount_msats: i64,
        payer_note: Option<String>,
    ) -> Result<PayInvoiceResponse, ApiError> {
        crate::lexe::api::pay_offer(&self.wallet, offer, amount_msats, payer_note).await
    }

    /// Like `pay_offer`, but a payment with an idempotency key is safe to retry.
    /// With a key, `PAYMENT_FAILED` means that Lexe stored the payment as failed.
    /// Every other error after the input checks is `PAYMENT_INDETERMINATE`, even
    /// if this call sent nothing: retry with the same key.
    pub async fn pay_offer_with_options(
        &self,
        offer: String,
        amount_msats: i64,
        payer_note: Option<String>,
        options: LexePayOfferOptions,
    ) -> Result<PayInvoiceResponse, ApiError> {
        crate::lexe::api::pay_offer_with_options(
            &self.wallet,
            offer,
            amount_msats,
            payer_note,
            options,
        )
        .await
    }

    pub async fn lookup_invoice(
        &self,
        params: LookupInvoiceParams,
    ) -> Result<Transaction, ApiError> {
        crate::lexe::api::lookup_invoice(&self.wallet, params).await
    }

    pub async fn list_transactions(
        &self,
        params: ListTransactionsParams,
    ) -> Result<Vec<Transaction>, ApiError> {
        crate::lexe::api::list_transactions(&self.wallet, params).await
    }

    pub async fn decode(&self, value: String) -> Result<String, ApiError> {
        crate::utils::decode_bolt11(value)
    }

    pub async fn decode_offer(&self, offer: String) -> Result<String, ApiError> {
        crate::utils::decode_offer(offer)
    }

    pub async fn on_invoice_events(
        &self,
        params: crate::OnInvoiceEventParams,
        callback: Arc<dyn crate::OnInvoiceEventCallback>,
    ) {
        crate::lexe::api::on_invoice_events(self.wallet.clone(), params, callback).await
    }
}

crate::impl_lightning_node!(LexeNode);

#[cfg(test)]
mod tests {
    use sha2::Digest;

    use super::*;

    /// Sends real funds only when explicitly invoked with --ignored and confirmed.
    #[tokio::test]
    #[ignore = "broadcasts an on-chain bitcoin payment"]
    async fn test_pay_onchain_e2e() {
        assert_eq!(
            std::env::var("LEXE_ONCHAIN_SEND_CONFIRM").as_deref(),
            Ok("YES")
        );
        let (_data_dir, node) = integration_node().expect("LEXE_CLIENT_CREDENTIALS is required");
        let amount_sats = std::env::var("LEXE_ONCHAIN_AMOUNT_SATS")
            .expect("LEXE_ONCHAIN_AMOUNT_SATS is required")
            .parse()
            .expect("integer amount");
        let transaction = node
            .prepare_onchain_transaction(crate::PrepareOnchainTransactionParams {
                address: std::env::var("LEXE_ONCHAIN_ADDRESS")
                    .expect("LEXE_ONCHAIN_ADDRESS is required"),
                amount_sats,
                fee: None,
                fee_payer: None,
                description: Some("LNI Lexe on-chain integration".to_owned()),
                idempotency_key: Some(
                    std::env::var("LEXE_ONCHAIN_IDEMPOTENCY_KEY").expect(
                        "LEXE_ONCHAIN_IDEMPOTENCY_KEY is required to safely retry this test",
                    ),
                ),
            })
            .await
            .expect("prepare on-chain payment");
        let fee = transaction.fee_sats.expect("preflight fee estimate");
        assert_eq!(transaction.total_amount_sats, amount_sats.checked_add(fee));
        assert_eq!(transaction.recipient_amount_sats, Some(amount_sats));
        assert_eq!(transaction.fee_limit_supported, Some(false));
        let payment = node
            .pay_onchain(transaction)
            .await
            .expect("execute on-chain payment");
        assert!(payment.payment_id.is_some());
        assert_eq!(payment.amount_sats, amount_sats);
        assert!(matches!(payment.state.as_str(), "pending" | "completed"));
    }

    fn optional_test_env_var(name: &str) -> Option<String> {
        dotenv::dotenv().ok();
        std::env::var(name).ok().filter(|value| !value.is_empty())
    }

    fn test_env_var(name: &str) -> Option<String> {
        let value = optional_test_env_var(name);
        if value.is_none() {
            eprintln!("Skipping Lexe integration test: {name} is not set");
        }
        value
    }

    fn integration_node() -> Option<(tempfile::TempDir, LexeNode)> {
        let client_credentials = test_env_var("LEXE_CLIENT_CREDENTIALS")?;
        let data_dir = tempfile::tempdir().expect("tempdir");
        let node = LexeNode::new(LexeConfig {
            client_credentials,
            data_dir: Some(data_dir.path().display().to_string()),
            network: Some("mainnet".to_owned()),
        })
        .expect("valid Lexe credentials should initialize");

        Some((data_dir, node))
    }

    fn integration_payment_hash() -> Option<String> {
        if let Some(payment_hash) = optional_test_env_var("LEXE_TEST_PAYMENT_HASH") {
            return Some(payment_hash);
        }

        let Some(invoice) = optional_test_env_var("LEXE_TEST_PAYMENT_REQUEST") else {
            eprintln!(
                "Skipping Lexe integration test: LEXE_TEST_PAYMENT_HASH or \
                 LEXE_TEST_PAYMENT_REQUEST is not set"
            );
            return None;
        };
        let invoice = invoice
            .parse::<lexe::types::bitcoin::Invoice>()
            .expect("LEXE_TEST_PAYMENT_REQUEST must be a valid BOLT 11 invoice");
        Some(invoice.payment_hash().to_string())
    }

    fn assert_preimage_matches_hash(preimage: &str, payment_hash: &str) {
        let preimage = hex::decode(preimage).expect("preimage must be hex encoded");
        assert_eq!(preimage.len(), 32, "preimage must contain 32 bytes");
        let actual_hash = hex::encode(sha2::Sha256::digest(preimage));
        assert_eq!(actual_hash, payment_hash.to_ascii_lowercase());
    }

    #[test]
    fn config_debug_redacts_credentials_and_path() {
        let config = LexeConfig {
            client_credentials: "secret-client-credential".to_owned(),
            data_dir: Some("/private/wallet/path".to_owned()),
            network: Some("mainnet".to_owned()),
        };
        let debug = format!("{config:?}");

        assert!(!debug.contains("secret-client-credential"));
        assert!(!debug.contains("/private/wallet/path"));
        assert!(debug.contains("<redacted>"));
    }

    #[test]
    fn empty_credentials_are_rejected() {
        let error = LexeNode::new(LexeConfig::default()).unwrap_err();
        assert!(matches!(error, ApiError::InvalidInput(_)));
    }

    #[tokio::test]
    async fn integration_get_client_info_with_client_credentials() {
        let Some((_data_dir, node)) = integration_node() else {
            return;
        };
        let info = node
            .get_client_info()
            .await
            .expect("client-info should succeed");
        assert_eq!(info.kind, "client_credentials");
        assert!(info.client_pubkey.is_some());
        assert!(info.created_at_ms.is_some());
        assert!(!info.scopes.is_empty() || !info.permissions.is_empty());
    }

    #[tokio::test]
    async fn integration_get_info_with_client_credentials() {
        let Some((_data_dir, node)) = integration_node() else {
            return;
        };

        let info = node.get_info().await.expect("Lexe get_info should succeed");
        assert!(!info.pubkey.is_empty());
        assert_eq!(info.network, "mainnet");
    }

    #[tokio::test]
    async fn integration_get_human_bitcoin_address_with_client_credentials() {
        let Some((_data_dir, node)) = integration_node() else {
            return;
        };

        let address = node
            .get_human_bitcoin_address()
            .await
            .expect("Lexe get_human_bitcoin_address should succeed");
        assert!(!address.human_bitcoin_address.is_empty());
        assert!(!address.lightning_address.is_empty());
        assert!(!address.offer.is_empty());
    }

    /// Requires a fresh `LEXE_TEST_PAYMENT_REQUEST` and sends a real payment.
    #[tokio::test]
    #[ignore = "sends a real Lightning payment"]
    async fn integration_pay_invoice_with_client_credentials() {
        let Some(invoice) = test_env_var("LEXE_TEST_PAYMENT_REQUEST") else {
            return;
        };
        let Some((_data_dir, node)) = integration_node() else {
            return;
        };
        dotenv::dotenv().ok();
        let amount_msats = std::env::var("LEXE_TEST_AMOUNT_MSATS")
            .ok()
            .filter(|amount| !amount.is_empty())
            .map(|amount| {
                amount
                    .parse::<i64>()
                    .expect("LEXE_TEST_AMOUNT_MSATS must be a signed integer")
            });

        let payment = node
            .pay_invoice(PayInvoiceParams {
                invoice,
                amount_msats,
                ..Default::default()
            })
            .await
            .expect("Lexe pay_invoice should pay the configured test invoice");
        println!("Lexe payment preimage: {}", payment.preimage);
        dbg!(&payment);
        assert!(!payment.payment_hash.is_empty());
        assert!(!payment.preimage.is_empty());
        assert!(payment.fee_msats >= 0);
        assert_preimage_matches_hash(&payment.preimage, &payment.payment_hash);
    }

    #[tokio::test]
    async fn integration_lookup_invoice_returns_preimage() {
        let Some(payment_hash) = integration_payment_hash() else {
            return;
        };
        let Some((_data_dir, node)) = integration_node() else {
            return;
        };
        let lookup = node
            .lookup_invoice(LookupInvoiceParams {
                payment_hash: Some(payment_hash.clone()),
                search: None,
            })
            .await
            .expect("Lexe lookup_invoice should find the completed payment");
        dbg!(&lookup);
        assert_eq!(lookup.payment_hash, payment_hash);
        assert_preimage_matches_hash(&lookup.preimage, &lookup.payment_hash);
    }

    #[tokio::test]
    async fn integration_list_transactions_returns_preimage() {
        let Some(payment_hash) = integration_payment_hash() else {
            return;
        };
        let Some((_data_dir, node)) = integration_node() else {
            return;
        };
        let transactions = node
            .list_transactions(ListTransactionsParams {
                from: 0,
                limit: 10,
                payment_hash: Some(payment_hash.clone()),
                search: None,
                created_after: None,
                created_before: None,
            })
            .await
            .expect("Lexe list_transactions should find the completed payment");
        let listed = transactions
            .into_iter()
            .find(|transaction| transaction.payment_hash == payment_hash)
            .expect("completed payment should be present in Lexe transactions");
        dbg!(&listed);
        assert_preimage_matches_hash(&listed.preimage, &listed.payment_hash);
    }
}
