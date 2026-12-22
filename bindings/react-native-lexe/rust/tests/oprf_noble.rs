//! Live round trip against `@noble/curves`, with random keys, inputs and
//! blinds. It needs Node.js and a directory with the package installed:
//!
//! ```sh
//! NOBLE_CURVES_DIR=/path/to/project cargo test -p react-native-lni-lexe \
//!   --test oprf_noble -- --ignored
//! ```

use std::io::Write;
use std::process::{Command, Stdio};

use react_native_lexe::{oprf_blind, oprf_finalize, OprfFinalizeItem};

const ROUNDS: usize = 500;

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn from_hex(value: &str) -> Vec<u8> {
    (0..value.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&value[at..at + 2], 16).unwrap())
        .collect()
}

#[test]
#[ignore = "needs Node.js and NOBLE_CURVES_DIR"]
fn round_trips_with_noble_curves() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    // Random bytes of every length from 0 up.
    let inputs: Vec<Vec<u8>> = (0..ROUNDS)
        .map(|length| {
            let mut input = vec![0u8; length];
            getrandom::fill(&mut input).unwrap();
            input
        })
        .collect();
    let blinded = runtime.block_on(oprf_blind(inputs.clone())).unwrap();

    let mut node = Command::new("node")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/oprf_noble.mjs"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = node.stdin.take().unwrap();
    let request: String = inputs
        .iter()
        .zip(&blinded)
        .map(|(input, item)| {
            let fields = [input, &item.blind, &item.blinded];
            fields.map(|field| to_hex(field)).join(",") + "\n"
        })
        .collect();
    let writer = std::thread::spawn(move || stdin.write_all(request.as_bytes()).unwrap());
    let output = node.wait_with_output().unwrap();
    writer.join().unwrap();
    assert!(output.status.success());

    let replies = String::from_utf8(output.stdout).unwrap();
    let mut items = Vec::new();
    let mut expected = Vec::new();
    for ((line, input), item) in replies.lines().zip(&inputs).zip(blinded) {
        let fields: Vec<Vec<u8>> = line.split(',').map(from_hex).collect();
        let [evaluated, noble_output, noble_blind, noble_evaluated] =
            <[Vec<u8>; 4]>::try_from(fields).unwrap();
        for (blind, evaluated) in [(item.blind, evaluated), (noble_blind, noble_evaluated)] {
            items.push(OprfFinalizeItem {
                input: input.clone(),
                blind,
                evaluated,
            });
            expected.push(noble_output.clone());
        }
    }
    assert_eq!(expected.len(), 2 * ROUNDS);
    assert_eq!(runtime.block_on(oprf_finalize(items)).unwrap(), expected);
}
