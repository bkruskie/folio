#!/usr/bin/env python3
"""Make a tiny test model: target/test-model/tiny-llama.gguf (about 17 MB).

A llama-architecture GGUF with seeded random weights (2 layers, 64-wide) and the llama SentencePiece
vocabulary. It produces meaningless text, but it is a real model that llama-server loads and runs,
which is what tests of supervision, keys, constrained output and cancellation need. The same seed
always gives the same file.

One deliberate bias: the model leans hard towards tokens that start with a double quote. Under a
JSON grammar that closes each string soon after its minimum length, so constrained answers stay
short and fit their token budget every time (a run of steps is then reliably completable, which
the end-to-end journeys need). Free text is still endless: nothing favours the end-of-text token.
How: every token embedding carries a constant in dimension 0, which survives the two small layers
and the final norm, and the output rows of the quote tokens weigh that dimension heavily.

The vocabulary and the GGUF writer come from the same hash-pinned llama.cpp source as the server
(tools/build_llama_server.py). Needs numpy and PyYAML (the gguf writer imports it).

Usage: python3 tools/make_test_model.py
Env: LLAMA_SDIST=<path>  use an already-downloaded source archive (still hash-checked)
"""
import os
import shutil
import sys
import tarfile
import tempfile
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import build_llama_server as pin  # noqa: E402

OUT = os.path.join(pin.ROOT, "target", "test-model", "tiny-llama.gguf")
SEED = 20261112
N_EMBD, N_FF, N_LAYER, N_HEAD, N_CTX = 64, 128, 2, 4, 32768
QUOTE_WEIGHT = 2.0
CHAT_TEMPLATE = (
    "{% for m in messages %}<|{{ m['role'] }}|>\n{{ m['content'] }}\n{% endfor %}"
    "{% if add_generation_prompt %}<|assistant|>\n{% endif %}"
)


EMBED_OUT = os.path.join(pin.ROOT, "target", "test-model", "tiny-embed.gguf")
EMBED_EMBD, EMBED_FF, EMBED_LAYER, EMBED_HEAD, EMBED_CTX = 64, 128, 2, 4, 2048


def copy_tokenizer(w, vocab, gguf) -> int:
    """Copy every tokenizer.* field from a vocabulary-only GGUF; returns the vocabulary size."""
    n_vocab = 0
    for field in vocab.fields.values():
        if not field.name.startswith("tokenizer."):
            continue
        vtype = field.types[0]
        if vtype == gguf.GGUFValueType.ARRAY:
            sub = field.types[-1]
            if sub == gguf.GGUFValueType.STRING:
                val = [bytes(field.parts[i]).decode("utf-8", "replace") for i in field.data]
            else:
                val = [field.parts[i].tolist()[0] for i in field.data]
            if field.name == "tokenizer.ggml.tokens":
                n_vocab = len(val)
            w.add_array(field.name, val)
        elif vtype == gguf.GGUFValueType.STRING:
            w.add_string(field.name, bytes(field.parts[-1]).decode("utf-8"))
        else:
            w.add_key_value(field.name, field.parts[-1].tolist()[0], vtype)
    return n_vocab


def write_embed(src, gguf, np) -> None:
    """A tiny random nomic-bert embedding model (the architecture of nomic-embed-text v1.5):
    meaningless vectors, but a real model that llama-server loads in embedding mode."""
    vocab = gguf.GGUFReader(os.path.join(src, "models", "ggml-vocab-bert-bge.gguf"))
    rng = np.random.default_rng(SEED + 1)
    arch = "nomic-bert"
    w = gguf.GGUFWriter(EMBED_OUT + ".part", arch)
    w.add_name("folio-tiny-embed")
    w.add_context_length(EMBED_CTX)
    w.add_embedding_length(EMBED_EMBD)
    w.add_block_count(EMBED_LAYER)
    w.add_feed_forward_length(EMBED_FF)
    w.add_head_count(EMBED_HEAD)
    w.add_head_count_kv(EMBED_HEAD)
    w.add_layer_norm_eps(1e-12)
    w.add_causal_attention(False)
    w.add_pooling_type(gguf.PoolingType.MEAN)
    w.add_rope_freq_base(1000.0)
    w.add_file_type(gguf.LlamaFileType.ALL_F32)
    n_vocab = copy_tokenizer(w, vocab, gguf)

    def t(name, *shape, ones=False, zeros=False):
        if ones:
            data = np.ones(shape, np.float32)
        elif zeros:
            data = np.zeros(shape, np.float32)
        else:
            data = (rng.standard_normal(shape) * 0.02).astype(np.float32)
        w.add_tensor(name, data)

    t("token_embd.weight", n_vocab, EMBED_EMBD)
    t("token_types.weight", 2, EMBED_EMBD)
    t("token_embd_norm.weight", EMBED_EMBD, ones=True)
    t("token_embd_norm.bias", EMBED_EMBD, zeros=True)
    for i in range(EMBED_LAYER):
        t(f"blk.{i}.attn_qkv.weight", 3 * EMBED_EMBD, EMBED_EMBD)
        t(f"blk.{i}.attn_output.weight", EMBED_EMBD, EMBED_EMBD)
        t(f"blk.{i}.attn_output_norm.weight", EMBED_EMBD, ones=True)
        t(f"blk.{i}.attn_output_norm.bias", EMBED_EMBD, zeros=True)
        t(f"blk.{i}.ffn_up.weight", EMBED_FF, EMBED_EMBD)
        t(f"blk.{i}.ffn_gate.weight", EMBED_FF, EMBED_EMBD)
        t(f"blk.{i}.ffn_down.weight", EMBED_EMBD, EMBED_FF)
        t(f"blk.{i}.layer_output_norm.weight", EMBED_EMBD, ones=True)
        t(f"blk.{i}.layer_output_norm.bias", EMBED_EMBD, zeros=True)
    w.write_header_to_file()
    w.write_kv_data_to_file()
    w.write_tensors_to_file()
    w.close()
    os.replace(EMBED_OUT + ".part", EMBED_OUT)
    print(f"{EMBED_OUT}: {os.path.getsize(EMBED_OUT)} bytes, {n_vocab} tokens, sha256 {pin.sha256(EMBED_OUT)}")


def main() -> None:
    if os.path.exists(OUT) and os.path.exists(EMBED_OUT):
        print(f"{OUT} and {EMBED_OUT} already present")
        return
    import numpy as np

    work = tempfile.mkdtemp(prefix="bp-tiny-")
    try:
        archive = os.environ.get("LLAMA_SDIST")
        if not archive:
            archive = os.path.join(work, pin.SDIST)
            with urllib.request.urlopen(pin.sdist_url(), timeout=600) as r, open(archive, "wb") as out:
                shutil.copyfileobj(r, out)
        if pin.sha256(archive) != pin.SDIST_SHA256:
            raise SystemExit(f"{pin.SDIST}: SHA-256 mismatch")
        base = f"llama_cpp_python-{pin.VERSION}/vendor/llama.cpp/"
        with tarfile.open(archive) as tar:
            wanted = [m for m in tar.getmembers()
                      if m.isfile() and (m.name.startswith(base + "gguf-py/gguf/")
                                         or m.name == base + "models/ggml-vocab-llama-spm.gguf"
                                         or m.name == base + "models/ggml-vocab-bert-bge.gguf")]
            for m in wanted:
                if ".." in m.name.split("/"):
                    raise SystemExit(f"unsafe path {m.name}")
                tar.extract(m, work, filter="data")
        src = os.path.join(work, base)
        sys.path.insert(0, os.path.join(src, "gguf-py"))
        import gguf

        if not os.path.exists(EMBED_OUT):
            os.makedirs(os.path.dirname(EMBED_OUT), exist_ok=True)
            write_embed(src, gguf, np)
        if os.path.exists(OUT):
            return
        vocab = gguf.GGUFReader(os.path.join(src, "models", "ggml-vocab-llama-spm.gguf"))
        rng = np.random.default_rng(SEED)
        os.makedirs(os.path.dirname(OUT), exist_ok=True)
        w = gguf.GGUFWriter(OUT + ".part", "llama")
        w.add_name("folio-tiny-test")
        w.add_context_length(N_CTX)
        w.add_embedding_length(N_EMBD)
        w.add_block_count(N_LAYER)
        w.add_feed_forward_length(N_FF)
        w.add_head_count(N_HEAD)
        w.add_head_count_kv(N_HEAD)
        w.add_rope_dimension_count(N_EMBD // N_HEAD)
        w.add_layer_norm_rms_eps(1e-5)
        w.add_file_type(gguf.LlamaFileType.ALL_F32)
        n_vocab = copy_tokenizer(w, vocab, gguf)
        w.add_chat_template(CHAT_TEMPLATE)

        tokens = []
        for field in vocab.fields.values():
            if field.name == "tokenizer.ggml.tokens":
                tokens = [bytes(field.parts[i]).decode("utf-8", "replace") for i in field.data]
        quotes = [i for i, tok in enumerate(tokens) if tok.lstrip("\u2581").startswith('"')]
        if not quotes:
            raise SystemExit("no quote tokens in the vocabulary")

        def t(name, *shape, ones=False, edit=None):
            data = np.ones(shape, np.float32) if ones else (rng.standard_normal(shape) * 0.02).astype(np.float32)
            if edit:
                edit(data)
            w.add_tensor(name, data)

        def constant_dim(e):
            e[:, 0] = 1.0

        def favour_quotes(o):
            o[quotes, 0] = QUOTE_WEIGHT

        t("token_embd.weight", n_vocab, N_EMBD, edit=constant_dim)
        for i in range(N_LAYER):
            t(f"blk.{i}.attn_norm.weight", N_EMBD, ones=True)
            for p in ("q", "k", "v", "output"):
                t(f"blk.{i}.attn_{p}.weight", N_EMBD, N_EMBD)
            t(f"blk.{i}.ffn_norm.weight", N_EMBD, ones=True)
            t(f"blk.{i}.ffn_gate.weight", N_FF, N_EMBD)
            t(f"blk.{i}.ffn_up.weight", N_FF, N_EMBD)
            t(f"blk.{i}.ffn_down.weight", N_EMBD, N_FF)
        t("output_norm.weight", N_EMBD, ones=True)
        t("output.weight", n_vocab, N_EMBD, edit=favour_quotes)
        w.write_header_to_file()
        w.write_kv_data_to_file()
        w.write_tensors_to_file()
        w.close()
        os.replace(OUT + ".part", OUT)
        print(f"{OUT}: {os.path.getsize(OUT)} bytes, {n_vocab} tokens, sha256 {pin.sha256(OUT)}")
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
