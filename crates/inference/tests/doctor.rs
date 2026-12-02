//! `models.doctor`, model side: the tiny test model's real header, its projector pairing, and
//! malformed or incomplete headers — each reported in words, with what works and what does not.

use std::path::PathBuf;

use csm::ModelFileState;
use inference::doctor::{examine, Input, ProjectorFacts, RuntimeFacts, Status};
use inference::gguf::{parse, parse_projector, read, GgufError};

fn tiny() -> PathBuf {
    let m = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-model/tiny-llama.gguf");
    assert!(
        m.is_file(),
        "test model missing: run `python3 tools/make_test_model.py`"
    );
    m
}

fn runtime_ok() -> RuntimeFacts {
    RuntimeFacts {
        commit: Some("0c1e57098".into()),
        source: Some("llama-cpp-python 0.3.36".into()),
        files: 12,
        verified: Ok(()),
    }
}

fn input(header: Result<inference::gguf::GgufInfo, GgufError>) -> Input {
    Input {
        file_state: ModelFileState::Present,
        header,
        projector: None,
        runtime: runtime_ok(),
        default_context: 4096,
        memory_available: 64_000_000_000,
    }
}

fn status(r: &inference::doctor::Report, id: &str) -> Status {
    r.checks
        .iter()
        .find(|c| c.id == id)
        .unwrap_or_else(|| panic!("{id}: {r:#?}"))
        .status
}

enum Kv {
    S(&'static str),
    B(bool),
    U(u32),
}

/// A GGUF header (version 3, no tensors) with these keys.
fn gguf(kv: &[(&str, Kv)]) -> Vec<u8> {
    let mut b = b"GGUF".to_vec();
    b.extend_from_slice(&3u32.to_le_bytes());
    b.extend_from_slice(&0u64.to_le_bytes());
    b.extend_from_slice(&(kv.len() as u64).to_le_bytes());
    let s = |b: &mut Vec<u8>, t: &str| {
        b.extend_from_slice(&(t.len() as u64).to_le_bytes());
        b.extend_from_slice(t.as_bytes());
    };
    for (k, v) in kv {
        s(&mut b, k);
        match v {
            Kv::S(t) => {
                b.extend_from_slice(&8u32.to_le_bytes());
                s(&mut b, t);
            }
            Kv::B(x) => {
                b.extend_from_slice(&7u32.to_le_bytes());
                b.push(u8::from(*x));
            }
            Kv::U(n) => {
                b.extend_from_slice(&4u32.to_le_bytes());
                b.extend_from_slice(&n.to_le_bytes());
            }
        }
    }
    b.extend_from_slice(&[0u8; 256]);
    b
}

fn projector(dim: Option<u32>) -> ProjectorFacts {
    let mut kv = vec![
        ("general.architecture", Kv::S("clip")),
        ("clip.has_vision_encoder", Kv::B(true)),
        ("clip.projector_type", Kv::S("mlp")),
    ];
    if let Some(d) = dim {
        kv.push(("clip.vision.projection_dim", Kv::U(d)));
    }
    let b = gguf(&kv);
    ProjectorFacts {
        file_state: ModelFileState::Present,
        header: parse_projector(&b[..], b.len() as u64),
    }
}

#[test]
fn the_tiny_model_is_ready_for_writing_help_and_says_what_it_cannot_do() {
    let r = examine(&input(read(&tiny())));
    assert_eq!(status(&r, "file"), Status::Ok);
    assert_eq!(status(&r, "header"), Status::Ok);
    assert_eq!(status(&r, "architecture"), Status::Ok);
    assert_eq!(status(&r, "chat_template"), Status::Ok);
    assert_eq!(status(&r, "runtime"), Status::Ok);
    let ctx = r.checks.iter().find(|c| c.id == "context").expect("context");
    assert_eq!(ctx.title, "Context: 32768 tokens");
    assert!(ctx.detail.contains("4096"), "{}", ctx.detail);
    let rt = r.checks.iter().find(|c| c.id == "runtime").expect("runtime");
    assert!(rt.title.contains("0c1e57098"));
    assert_eq!(status(&r, "projector"), Status::Warn);
    assert!(r.works.iter().any(|w| w.starts_with("Writing help")), "{r:#?}");
    assert!(
        r.wont
            .iter()
            .any(|w| w.starts_with("Glass Screen: no vision projector")),
        "{r:#?}"
    );
    assert!(
        r.wont.iter().any(|w| w.starts_with("Very long passages")),
        "{r:#?}"
    );
    assert_eq!(
        r.summary,
        "Ready for writing help, Learning and Review in the assistant."
    );
}

#[test]
fn a_projector_is_checked_against_the_model_it_is_paired_with() {
    let embedding = read(&tiny()).expect("tiny").embedding; // 64
    let mut i = input(read(&tiny()));
    i.projector = Some(projector(Some(embedding as u32)));
    let r = examine(&i);
    assert_eq!(status(&r, "projector"), Status::Ok);
    assert!(r.works.iter().any(|w| w.starts_with("Glass Screen")), "{r:#?}");

    i.projector = Some(projector(Some(2048)));
    let r = examine(&i);
    assert_eq!(status(&r, "projector"), Status::Fail);
    let p = r.checks.iter().find(|c| c.id == "projector").expect("p");
    assert!(
        p.detail.contains("2048-wide") && p.detail.contains("64-wide"),
        "{}",
        p.detail
    );
    assert!(r
        .wont
        .iter()
        .any(|w| w.starts_with("Glass Screen: the vision projector cannot")));
    assert!(r.summary.contains("1 thing needs fixing"), "{}", r.summary);

    i.projector = Some(projector(None));
    assert_eq!(status(&examine(&i), "projector"), Status::Unknown);

    // A chat model's file paired as a projector, or a moved projector: refused in words.
    let wrong = gguf(&[("general.architecture", Kv::S("llama"))]);
    i.projector = Some(ProjectorFacts {
        file_state: ModelFileState::Present,
        header: parse_projector(&wrong[..], wrong.len() as u64),
    });
    assert_eq!(status(&examine(&i), "projector"), Status::Fail);
    i.projector = Some(ProjectorFacts {
        file_state: ModelFileState::Missing,
        ..projector(Some(64))
    });
    let r = examine(&i);
    assert!(r
        .checks
        .iter()
        .any(|c| c.id == "projector" && c.detail.contains("no longer where it was")));
}

#[test]
fn malformed_headers_are_reported_in_words_and_nothing_is_said_to_work() {
    let real = std::fs::read(tiny()).expect("read");
    let cases: Vec<Vec<u8>> = vec![
        b"%PDF-1.7 not a model".to_vec(),
        real[..40].to_vec(),
        {
            let mut v = real.clone();
            v[4..8].copy_from_slice(&9u32.to_le_bytes());
            v
        },
        {
            // A key length far past the end of the file.
            let mut v = real[..64].to_vec();
            v[24..32].copy_from_slice(&u64::MAX.to_le_bytes());
            v
        },
        gguf(&[("general.architecture", Kv::S("llama"))]),
    ];
    for b in cases {
        let r = examine(&input(parse(&b[..], b.len() as u64)));
        assert_eq!(status(&r, "header"), Status::Fail, "{r:#?}");
        let h = r.checks.iter().find(|c| c.id == "header").expect("h");
        assert!(
            h.detail.starts_with("Folio could not read the header: "),
            "{}",
            h.detail
        );
        assert!(r.works.is_empty());
        assert_eq!(r.summary, "Not ready: see what needs fixing below.");
    }
}

#[test]
fn no_chat_template_an_unknown_architecture_and_an_embedding_model_are_explained() {
    let base = |arch: &'static str, template: bool| {
        let mut kv = vec![
            ("general.architecture", Kv::S(arch)),
            ("general.name", Kv::S("odd")),
        ];
        let block = Box::leak(format!("{arch}.block_count").into_boxed_str());
        let emb = Box::leak(format!("{arch}.embedding_length").into_boxed_str());
        kv.push((block, Kv::U(2)));
        kv.push((emb, Kv::U(64)));
        if template {
            kv.push((
                "tokenizer.chat_template",
                Kv::S("{% for m in messages %}<|im_start|>{{ m.content }}<|im_end|>{% endfor %}"),
            ));
        }
        gguf(&kv)
    };
    let b = base("llama", false);
    let r = examine(&input(parse(&b[..], b.len() as u64)));
    assert_eq!(status(&r, "chat_template"), Status::Fail);
    assert_eq!(status(&r, "context"), Status::Unknown);
    assert!(r.wont.iter().any(|w| w.contains("no chat template")));
    assert!(r.works.is_empty(), "{r:#?}");

    let b = base("brandnew", true);
    let r = examine(&input(parse(&b[..], b.len() as u64)));
    assert_eq!(status(&r, "architecture"), Status::Unknown);
    let t = r.checks.iter().find(|c| c.id == "chat_template").expect("t");
    assert!(t.detail.contains("ChatML"), "{}", t.detail);

    let b = base("bert", false);
    let r = examine(&input(parse(&b[..], b.len() as u64)));
    assert!(
        r.works.iter().any(|w| w.starts_with("Search by meaning")),
        "{r:#?}"
    );
    assert!(r.wont.iter().any(|w| w.starts_with("Writing help")));
    assert!(!r
        .checks
        .iter()
        .any(|c| c.id == "chat_template" || c.id == "projector"));
}

#[test]
fn a_missing_file_or_a_changed_runtime_means_nothing_works_yet() {
    let mut i = input(read(&tiny()));
    i.file_state = ModelFileState::Changed;
    let r = examine(&i);
    assert_eq!(status(&r, "file"), Status::Fail);
    assert!(r.works.is_empty());
    let mut i = input(read(&tiny()));
    i.runtime.verified =
        Err("the inference server's file llama-server has changed since it was built".into());
    let r = examine(&i);
    assert_eq!(status(&r, "runtime"), Status::Fail);
    assert!(r.works.is_empty());
    i.runtime = RuntimeFacts {
        commit: None,
        source: None,
        files: 0,
        verified: Err("not installed".into()),
    };
    let r = examine(&i);
    assert!(r
        .checks
        .iter()
        .any(|c| c.id == "runtime" && c.detail.contains("no model runtime")));
    // Too little memory is a warning, not a refusal.
    let mut i = input(read(&tiny()));
    i.memory_available = 1;
    let r = examine(&i);
    assert_eq!(status(&r, "memory"), Status::Warn);
    assert!(r.wont.iter().any(|w| w.contains("not enough free memory")));
}
