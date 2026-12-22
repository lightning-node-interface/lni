//! Client side of the RFC 9497 oblivious pseudorandom function, base (OPRF)
//! mode with the ristretto255-SHA512 suite.
//!
//! This module has no dependency on the rest of the crate, so it can move to a
//! package of its own.

use curve25519_dalek::{
    ristretto::{CompressedRistretto, RistrettoPoint},
    scalar::Scalar,
    traits::IsIdentity,
};
use sha2::{Digest, Sha512};
use zeroize::{Zeroize, Zeroizing};

/// `"HashToGroup-" || contextString`, where the context string is
/// `"OPRFV1-" || I2OSP(0x00, 1) || "-ristretto255-SHA512"`.
const HASH_TO_GROUP_DST: &[u8] = b"HashToGroup-OPRFV1-\x00-ristretto255-SHA512";

/// SHA-512 block size, for the zero padding of `expand_message_xmd`.
const SHA512_BLOCK_BYTES: usize = 128;

/// RFC 9497 length-prefixes inputs with two bytes.
const MAX_INPUT_BYTES: usize = u16::MAX as usize;

/// Why a batch failed. A batch fails as a whole, and `index` is the first item
/// that was rejected.
#[derive(Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum OprfError {
    #[error("item {index}: input must be at most 65535 bytes and hash to a usable element")]
    InvalidInput { index: u32 },
    #[error("item {index}: blind is not a canonical nonzero 32-byte scalar")]
    InvalidBlind { index: u32 },
    #[error(
        "item {index}: evaluated is not a canonical non-identity 32-byte ristretto255 element"
    )]
    InvalidElement { index: u32 },
    #[error("OPRF failure: {message}")]
    Internal { message: String },
}

/// A blinded input. Send only `blinded` to the server.
#[derive(Clone, uniffi::Record)]
pub struct OprfBlinded {
    /// Secret scalar, 32 bytes. Anyone holding it and `blinded` can test
    /// guesses of the input. Pass it to `oprf_finalize`, then drop it.
    pub blind: Vec<u8>,
    /// Serialized element for the server to evaluate, 32 bytes.
    pub blinded: Vec<u8>,
}

#[derive(Clone, uniffi::Record)]
pub struct OprfFinalizeItem {
    /// The input that was blinded.
    pub input: Vec<u8>,
    /// The secret `blind` returned with it.
    pub blind: Vec<u8>,
    /// The server's evaluation of the matching `blinded` element.
    pub evaluated: Vec<u8>,
}

/// Blinds each input with a fresh random scalar. Results keep the input order.
#[uniffi::export(async_runtime = "tokio")]
pub async fn oprf_blind(inputs: Vec<Vec<u8>>) -> Result<Vec<OprfBlinded>, OprfError> {
    run_blocking(move || blind_batch(&inputs)).await
}

/// Unblinds each evaluation and returns the 64-byte OPRF outputs in order.
///
/// Base mode has no proof, so a server that evaluated with a different key
/// yields a different output rather than an error.
#[uniffi::export(async_runtime = "tokio")]
pub async fn oprf_finalize(items: Vec<OprfFinalizeItem>) -> Result<Vec<Vec<u8>>, OprfError> {
    run_blocking(move || finalize_batch(items)).await
}

/// UniFFI polls an exported future on the thread that calls it, which for React
/// Native is the JavaScript thread. Batches run on tokio's blocking pool so
/// they stall neither that thread nor the runtime driving wallet requests.
async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, OprfError> + Send + 'static,
) -> Result<T, OprfError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| OprfError::Internal {
            message: error.to_string(),
        })?
}

fn blind_batch(inputs: &[Vec<u8>]) -> Result<Vec<OprfBlinded>, OprfError> {
    inputs
        .iter()
        .zip(0u32..)
        .map(|(input, index)| {
            let blind = Zeroizing::new(random_scalar()?);
            blind_with(input, &blind).ok_or(OprfError::InvalidInput { index })
        })
        .collect()
}

fn blind_with(input: &[u8], blind: &Scalar) -> Option<OprfBlinded> {
    if input.len() > MAX_INPUT_BYTES {
        return None;
    }
    let element = hash_to_group(input);
    if element.is_identity() {
        return None;
    }
    Some(OprfBlinded {
        blind: blind.as_bytes().to_vec(),
        blinded: (element * blind).compress().as_bytes().to_vec(),
    })
}

fn finalize_batch(mut items: Vec<OprfFinalizeItem>) -> Result<Vec<Vec<u8>>, OprfError> {
    let outputs = items
        .iter()
        .zip(0u32..)
        .map(|(item, index)| finalize_one(item, index))
        .collect();
    for item in &mut items {
        item.blind.zeroize();
    }
    outputs
}

fn finalize_one(item: &OprfFinalizeItem, index: u32) -> Result<Vec<u8>, OprfError> {
    if item.input.len() > MAX_INPUT_BYTES {
        return Err(OprfError::InvalidInput { index });
    }
    let blind = parse_scalar(&item.blind).ok_or(OprfError::InvalidBlind { index })?;
    let evaluated = parse_element(&item.evaluated).ok_or(OprfError::InvalidElement { index })?;

    let inverse = Zeroizing::new(blind.invert());
    let unblinded = (evaluated * *inverse).compress();

    let mut hash = Sha512::new();
    hash.update((item.input.len() as u16).to_be_bytes());
    hash.update(&item.input);
    hash.update(32u16.to_be_bytes());
    hash.update(unblinded.as_bytes());
    hash.update(b"Finalize");
    Ok(hash.finalize().to_vec())
}

/// A uniform nonzero scalar, from 64 bytes of system randomness mod the order.
fn random_scalar() -> Result<Scalar, OprfError> {
    let mut wide = Zeroizing::new([0u8; 64]);
    loop {
        getrandom::fill(wide.as_mut_slice()).map_err(|error| OprfError::Internal {
            message: error.to_string(),
        })?;
        let scalar = Scalar::from_bytes_mod_order_wide(&wide);
        if scalar != Scalar::ZERO {
            return Ok(scalar);
        }
    }
}

fn parse_scalar(bytes: &[u8]) -> Option<Zeroizing<Scalar>> {
    let bytes = Zeroizing::new(<[u8; 32]>::try_from(bytes).ok()?);
    let scalar = Option::<Scalar>::from(Scalar::from_canonical_bytes(*bytes))?;
    (scalar != Scalar::ZERO).then(|| Zeroizing::new(scalar))
}

fn parse_element(bytes: &[u8]) -> Option<RistrettoPoint> {
    CompressedRistretto::from_slice(bytes)
        .ok()?
        .decompress()
        .filter(|element| !element.is_identity())
}

/// RFC 9380 `hash_to_ristretto255` with `expand_message_xmd` and SHA-512. The
/// 64 bytes it needs are one SHA-512 output, so the expansion is one block.
fn hash_to_group(input: &[u8]) -> RistrettoPoint {
    let dst_len = [HASH_TO_GROUP_DST.len() as u8];

    let mut b0 = Sha512::new();
    b0.update([0u8; SHA512_BLOCK_BYTES]);
    b0.update(input);
    b0.update(64u16.to_be_bytes());
    b0.update([0u8]);
    b0.update(HASH_TO_GROUP_DST);
    b0.update(dst_len);

    let mut b1 = Sha512::new();
    b1.update(b0.finalize());
    b1.update([1u8]);
    b1.update(HASH_TO_GROUP_DST);
    b1.update(dst_len);

    let mut uniform = [0u8; 64];
    uniform.copy_from_slice(&b1.finalize());
    RistrettoPoint::from_uniform_bytes(&uniform)
}

#[cfg(test)]
mod tests;
