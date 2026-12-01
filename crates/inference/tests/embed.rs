//! Embeddings against the real pinned server in embedding mode (G2), with the tiny random-weight
//! nomic-bert test model: its vectors mean nothing, but they are real, and the same text must
//! always give the same vector.

use std::path::PathBuf;
use std::time::Duration;

use inference::embed::{embed, MAX_BATCH};
use inference::{LlamaServer, Manifest, ServerConfig};
use runtime::RestartPolicy;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn server(embedding: bool) -> LlamaServer {
    let dir =
        std::env::var_os("FOLIO_LLAMA").map_or_else(|| root().join("app/resources/llama"), PathBuf::from);
    let manifest = Manifest::parse(
        &std::fs::read_to_string(dir.join("manifest.json")).expect("run tools/build_llama_server.py"),
    )
    .expect("manifest");
    let model = root().join("target/test-model/tiny-embed.gguf");
    assert!(model.is_file(), "run tools/make_test_model.py");
    let s = LlamaServer::start(ServerConfig {
        dir,
        manifest,
        model,
        context_tokens: 512,
        threads: 1,
        memory_limit_bytes: 1 << 30,
        log_file: None,
        restart: RestartPolicy {
            initial_backoff: Duration::from_millis(50),
            max_backoff: Duration::from_millis(400),
            max_consecutive_failures: 4,
            healthy_after: Duration::from_secs(5),
        },
        embedding,
        projector: None,
    });
    s.wait_ready(Duration::from_secs(60)).expect("ready");
    s
}

#[test]
fn passages_become_unit_vectors_in_order_and_the_same_text_gives_the_same_vector() {
    let s = server(true);
    let ep = s.endpoint().expect("endpoint");
    let texts: Vec<String> = ["river sediment", "the permit allows coring", "river sediment"]
        .iter()
        .map(|t| t.to_string())
        .collect();
    let v = embed(&ep, &texts, None).expect("embed");
    assert_eq!(v.len(), 3);
    let dim = v[0].len();
    assert!(dim > 0 && v.iter().all(|x| x.len() == dim));
    for x in &v {
        let norm: f32 = x.iter().map(|a| a * a).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-4, "unit length: {norm}");
    }
    assert_eq!(v[0], v[2], "same text, same vector");
    assert_ne!(v[0], v[1], "different text, different vector");
    // Batches are bounded: too many at once is refused here, not sent.
    let many = vec!["x".to_string(); MAX_BATCH + 1];
    assert!(embed(&ep, &many, None).is_err());
    s.stop();
}

#[test]
fn a_server_not_in_embedding_mode_refuses_rather_than_answering() {
    let s = server(false);
    let ep = s.endpoint().expect("endpoint");
    let r = embed(&ep, &["river".to_string()], None);
    assert!(r.is_err(), "{r:?}");
    s.stop();
}
