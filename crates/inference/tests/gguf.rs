//! GGUF header reading: the real test model, and damaged or hostile headers.

use std::path::PathBuf;

use inference::gguf::{estimate, parse, read, GgufError};

fn tiny() -> PathBuf {
    let m = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-model/tiny-llama.gguf");
    assert!(
        m.is_file(),
        "test model missing: run `python3 tools/make_test_model.py`"
    );
    m
}

#[test]
fn reads_the_test_model() {
    let i = read(&tiny()).expect("read");
    assert_eq!(i.architecture, "llama");
    assert_eq!(i.name.as_deref(), Some("folio-tiny-test"));
    assert_eq!(i.file_type.as_deref(), Some("F32"));
    assert_eq!((i.layers, i.embedding, i.heads, i.heads_kv), (2, 64, 4, 4));
    assert_eq!((i.key_length, i.value_length), (16, 16));
    assert_eq!(i.trained_context, Some(32768));
    assert_eq!(i.vocab_size, Some(32000));
    assert!(i.has_chat_template);
    // 2 × 32000×64 (embeddings, output) + 2 layers × (4×64×64 + 3×128×64 + 2×64) + 64
    assert_eq!(
        i.parameters,
        2 * 32000 * 64 + 2 * (4 * 64 * 64 + 3 * 128 * 64 + 2 * 64) + 64
    );
    // f32 weights: parameters × 4 bytes is within the file, which also holds the header.
    assert!(i.parameters * 4 < i.file_size);
}

#[test]
fn the_estimate_adds_up_and_grows_with_context() {
    let i = read(&tiny()).expect("read");
    let a = estimate(&i, 256);
    let b = estimate(&i, 4096);
    assert_eq!(
        a.total_bytes,
        a.weights_bytes + a.kv_cache_bytes + a.overhead_bytes
    );
    // layers 2 × ctx × (4 heads × (16 + 16)) × 2 bytes
    assert_eq!(a.kv_cache_bytes, 2 * 256 * 128 * 2);
    assert_eq!(b.kv_cache_bytes, 16 * a.kv_cache_bytes);
}

#[test]
fn not_a_model_is_said_plainly() {
    assert_eq!(parse(&b"%PDF-1.7 hello"[..], 14), Err(GgufError::NotGguf));
    assert_eq!(parse(&b""[..], 0), Err(GgufError::NotGguf));
}

#[test]
fn hostile_lengths_are_refused_without_allocating() {
    // magic, version 3, 0 tensors, 1 kv; key length = u64::MAX
    let mut h = b"GGUF".to_vec();
    h.extend(3u32.to_le_bytes());
    h.extend(0u64.to_le_bytes());
    h.extend(1u64.to_le_bytes());
    h.extend(u64::MAX.to_le_bytes());
    let n = h.len() as u64;
    assert!(matches!(parse(&h[..], n), Err(GgufError::Damaged(_))));
    // claims 10^18 metadata entries
    let mut h = b"GGUF".to_vec();
    h.extend(3u32.to_le_bytes());
    h.extend(0u64.to_le_bytes());
    h.extend(1_000_000_000_000_000_000u64.to_le_bytes());
    let n = h.len() as u64;
    assert!(matches!(parse(&h[..], n), Err(GgufError::Damaged(_))));
}

#[test]
fn damaged_copies_of_the_real_header_never_panic() {
    let good = std::fs::read(tiny()).expect("read");
    let header = &good[..good.len().min(600_000)];
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let (mut ok, mut refused) = (0, 0);
    for case in 0..400 {
        let mut b = header.to_vec();
        if case % 2 == 0 {
            for _ in 0..(1 + next() % 8) {
                let i = (next() as usize) % b.len();
                b[i] = (next() & 0xff) as u8;
            }
        } else {
            b.truncate((next() as usize) % b.len());
        }
        // Claim the full file size so truncation looks like damage, not a short file.
        match parse(&b[..], good.len() as u64) {
            Ok(_) => ok += 1,
            Err(_) => refused += 1,
        }
    }
    eprintln!("damaged headers: {ok} still readable, {refused} refused");
    assert_eq!(ok + refused, 400);
}
