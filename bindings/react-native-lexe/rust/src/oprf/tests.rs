use super::*;

/// Order of the ristretto255 group, little endian.
const GROUP_ORDER: &str = "edd3f55c1a631258d69cf7a2def9de1400000000000000000000000000000010";

struct Vector {
    input: Vec<u8>,
    blind: &'static str,
    blinded: &'static str,
    evaluated: &'static str,
    output: &'static str,
}

/// RFC 9497 appendix A.1.1, ristretto255-SHA512 in OPRF mode.
fn rfc_9497_vectors() -> Vec<Vector> {
    vec![
        Vector {
            input: vec![0x00],
            blind: "64d37aed22a27f5191de1c1d69fadb899d8862b58eb4220029e036ec4c1f6706",
            blinded: "609a0ae68c15a3cf6903766461307e5c8bb2f95e7e6550e1ffa2dc99e412803c",
            evaluated: "7ec6578ae5120958eb2db1745758ff379e77cb64fe77b0b2d8cc917ea0869c7e",
            output: "527759c3d9366f277d8c6020418d96bb393ba2afb20ff90df23fb7708264e2f3\
                     ab9135e3bd69955851de4b1f9fe8a0973396719b7912ba9ee8aa7d0b5e24bcf6",
        },
        Vector {
            input: vec![0x5a; 17],
            blind: "64d37aed22a27f5191de1c1d69fadb899d8862b58eb4220029e036ec4c1f6706",
            blinded: "da27ef466870f5f15296299850aa088629945a17d1f5b7f5ff043f76b3c06418",
            evaluated: "b4cbf5a4f1eeda5a63ce7b77c7d23f461db3fcab0dd28e4e17cecb5c90d02c25",
            output: "f4a74c9c592497375e796aa837e907b1a045d34306a749db9f34221f7e750cb4\
                     f2a6413a6bf6fa5e19ba6348eb673934a722a7ede2e7621306d18951e7cf2c73",
        },
    ]
}

/// Generated with `ristretto255_oprf.oprf` from `@noble/curves` 2.5.0, with the
/// key `deriveKeyPair(seed = 32 * 0x07, info = "fixture")`.
fn noble_vectors() -> Vec<Vector> {
    vec![
        Vector {
            input: Vec::new(),
            blind: "2ed69a324a61eaaec7c0a11d6fece1c973b20fdf84b6dc5dc3900a3a24c2b10f",
            blinded: "28a7e236d8e9a03a7abed2dacf72ac1c910cf285d40e18d39a582d33009f595e",
            evaluated: "105d5aeb883df49ec2a7a8d5e52c25a55e03283ee8abb19f3199361db6f94c38",
            output: "c611986401984c8787e0628bb14621deb816e64c98b3552f5840818c616aa06d\
                     c890fa2b07fe0c44df0b286ff4f8f098913ff05f23fe380e13b185810ffa25a3",
        },
        Vector {
            input: b"hello noble".to_vec(),
            blind: "6fd83f087a5fc205b9e44b98ffdee47ee7641fbe096db9bb862115744884630f",
            blinded: "7c251753597f902f5ce0240893f004f33fb5b2608a5def7a650f01564386af19",
            evaluated: "92d3cd4898feadf1c9d11b58244ad6b19146add036e3099ff957b85cf1753c14",
            output: "a5169d0addaf5c4ad114966978d9e93132857e3f12a7ac5a862fc7dcb681e151\
                     fb72c0930bbe85baacf5aa8fa9f6c18cf36fa002456be3be866df30f35fff857",
        },
        Vector {
            input: b"0123456789abcdef".repeat(4),
            blind: "b0dae4dda95d9a5caa08f61290d1e7335b172f9d8e2396194ab21fae6c46150f",
            blinded: "fcf5bd76e629d24b5a3a5721380b2075b3b718b1a3dbe48e5398dea267670f7c",
            evaluated: "5489ee07e69f62cde4ebb346077fcd5edbcafc359d9bae3ab39bfe7ba5f6f313",
            output: "66e2e70d8a6375581d24ebcf6c5e11ad0b3ce6da4452f741882d9f6d00db837a\
                     6e6a40300293f06b1f694fb0c50424179f68f1c485baf3cd72fbd08c1149cab7",
        },
        Vector {
            input: vec![b'a'; MAX_INPUT_BYTES],
            blind: "f1dc89b3d95b72b39b2ca08d20c4eae8cec93e7c13da72770d432ae89008c70e",
            blinded: "bc7cfe931682348dde453a23ce9818c284a1ca47931b72d11b366e6e2f9edd41",
            evaluated: "7e66e0fb23ca208ad36f0731aeb014d9ba4fbba6257da82bded0575718f72449",
            output: "7025e73ca0b54fd1327cb33cf063db4034bf01ee2c068052aca1aea20be88e5c\
                     4aa068ffb6a37a068898b8e2590e1337b07ee7364af9e1bab6a080a84cd38ca4",
        },
    ]
}

fn hex(value: &str) -> Vec<u8> {
    (0..value.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&value[at..at + 2], 16).unwrap())
        .collect()
}

fn check_vectors(vectors: Vec<Vector>) {
    for vector in vectors {
        let blind = parse_scalar(&hex(vector.blind)).unwrap();
        let blinded = blind_with(&vector.input, &blind).unwrap();
        assert_eq!(blinded.blind, hex(vector.blind));
        assert_eq!(blinded.blinded, hex(vector.blinded));

        let outputs = finalize_batch(vec![OprfFinalizeItem {
            input: vector.input,
            blind: blinded.blind,
            evaluated: hex(vector.evaluated),
        }]);
        assert_eq!(outputs, Ok(vec![hex(vector.output)]));
    }
}

/// The server's half of the protocol.
fn evaluate(key: &Scalar, blinded: &[u8]) -> Vec<u8> {
    let element = parse_element(blinded).unwrap();
    (element * key).compress().as_bytes().to_vec()
}

fn valid_item() -> OprfFinalizeItem {
    let vector = rfc_9497_vectors().remove(0);
    OprfFinalizeItem {
        input: vector.input,
        blind: hex(vector.blind),
        evaluated: hex(vector.evaluated),
    }
}

#[test]
fn matches_rfc_9497_vectors() {
    check_vectors(rfc_9497_vectors());
}

#[test]
fn matches_noble_curves() {
    check_vectors(noble_vectors());
}

#[test]
fn output_does_not_depend_on_the_blind() {
    let key = random_scalar().unwrap();
    let inputs: Vec<Vec<u8>> = (0..50u8).map(|n| vec![n; usize::from(n)]).collect();
    let run = || {
        let blinded = blind_batch(&inputs).unwrap();
        let items = inputs
            .iter()
            .zip(&blinded)
            .map(|(input, item)| OprfFinalizeItem {
                input: input.clone(),
                blind: item.blind.clone(),
                evaluated: evaluate(&key, &item.blinded),
            })
            .collect();
        (blinded, finalize_batch(items).unwrap())
    };

    let (first_blinded, first) = run();
    let (second_blinded, second) = run();
    assert_eq!(first, second);
    for (a, b) in first_blinded.iter().zip(&second_blinded) {
        assert_ne!(a.blind, b.blind);
        assert_ne!(a.blinded, b.blinded);
    }
    // Direct evaluation, without blinding, gives the same output.
    let direct = (hash_to_group(&inputs[3]) * key).compress();
    let mut hash = Sha512::new();
    hash.update([0, 3, 3, 3, 3, 0, 32]);
    hash.update(direct.as_bytes());
    hash.update(b"Finalize");
    assert_eq!(first[3], hash.finalize().to_vec());
}

#[test]
fn accepts_empty_batches() {
    assert!(blind_batch(&[]).unwrap().is_empty());
    assert_eq!(finalize_batch(Vec::new()), Ok(Vec::new()));
}

#[test]
fn rejects_oversized_inputs() {
    let long = vec![0u8; MAX_INPUT_BYTES + 1];
    assert_eq!(
        blind_batch(&[vec![1], long.clone()]).err(),
        Some(OprfError::InvalidInput { index: 1 })
    );
    let item = OprfFinalizeItem {
        input: long,
        ..valid_item()
    };
    assert_eq!(
        finalize_batch(vec![valid_item(), item]),
        Err(OprfError::InvalidInput { index: 1 })
    );
}

#[test]
fn rejects_malformed_blinds() {
    let mut above_order = hex(GROUP_ORDER);
    above_order[0] += 1;
    for blind in [
        vec![],
        vec![1; 31],
        vec![1; 33],
        vec![0; 32],
        vec![0xff; 32],
        hex(GROUP_ORDER),
        above_order,
    ] {
        let item = OprfFinalizeItem {
            blind,
            ..valid_item()
        };
        assert_eq!(
            finalize_batch(vec![valid_item(), item]),
            Err(OprfError::InvalidBlind { index: 1 })
        );
    }
}

#[test]
fn rejects_malformed_elements() {
    // Bad encodings from RFC 9496 appendix A.2, one per failure class.
    let non_canonical = "edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f";
    let negative = "0100000000000000000000000000000000000000000000000000000000000000";
    let non_square = "26948d35ca62e643e26a83177332e6b6afeb9d08e4268b650f1f5bbd8d81d371";
    let mut trailing = valid_item().evaluated;
    trailing.push(0);
    for evaluated in [
        vec![],
        vec![0; 31],
        trailing,
        vec![0; 32], // identity
        vec![0xff; 32],
        hex(non_canonical),
        hex(negative),
        hex(non_square),
    ] {
        let item = OprfFinalizeItem {
            evaluated,
            ..valid_item()
        };
        assert_eq!(
            finalize_batch(vec![valid_item(), item]),
            Err(OprfError::InvalidElement { index: 1 })
        );
    }
}

#[test]
fn batches_run_off_the_calling_thread() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let worker = runtime.block_on(run_blocking(|| Ok(std::thread::current().id())));
    assert_ne!(worker.unwrap(), std::thread::current().id());
}
