//! Per-item cost of the RFC 9497 OPRF helpers, on one thread:
//!
//! ```sh
//! cargo run --release -p react-native-lni-lexe --example oprf_bench
//! ```

use std::time::Instant;

use react_native_lexe::{oprf_blind, oprf_finalize, OprfFinalizeItem};

fn main() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    for size in [1usize, 100, 1_000, 10_000] {
        let batches = (20_000 / size).clamp(5, 500);
        let inputs: Vec<Vec<u8>> = (0..size)
            .map(|n| format!("{n:064x}").into_bytes())
            .collect();
        let mut blind_us = Vec::new();
        let mut finalize_us = Vec::new();
        for _ in 0..batches {
            let batch = inputs.clone();
            let start = Instant::now();
            let blinded = runtime.block_on(oprf_blind(batch)).unwrap();
            blind_us.push(start.elapsed().as_secs_f64() * 1e6 / size as f64);

            // Any valid element costs the same to finalize, so the blinded one
            // stands in for the server's evaluation.
            let items = inputs
                .iter()
                .zip(blinded)
                .map(|(input, item)| OprfFinalizeItem {
                    input: input.clone(),
                    blind: item.blind,
                    evaluated: item.blinded,
                })
                .collect();
            let start = Instant::now();
            runtime.block_on(oprf_finalize(items)).unwrap();
            finalize_us.push(start.elapsed().as_secs_f64() * 1e6 / size as f64);
        }
        println!(
            "batch {size:>6}: blind {:>6.1} us/item, finalize {:>6.1} us/item (median of {batches})",
            median(blind_us),
            median(finalize_us),
        );
    }
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}
