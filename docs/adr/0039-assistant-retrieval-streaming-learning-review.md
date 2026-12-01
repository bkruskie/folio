# ADR-0039: Assistant retrieval by meaning, streaming and Stop, role tests, Learning and Review

Status: accepted (built)

## Context

The first assistant (ADR-0033) chose passages by word matching only, waited for the whole answer
before showing anything, could not be stopped, gave no way to check that an assigned model
works, and treated Learning and Review as other names for Research.

## Decision

1. **Hybrid retrieval** (`domain::retrieval`). The word search (full-text index) and, when an
   embeddings role is assigned, cosine similarity between the question's vector and each
   passage's, fused by reciprocal rank (k = 60). Each passage carries `why`
   (`words` / `meaning` / `both`, its ranks, similarity in thousandths), recorded with the
   exchange. Each exchange records a `RetrievalNote`: `hybrid` with the embedding model, or
   `words` with the reason in words ("No embedding model is assigned…", "could not be used
   (…)"), shown under the answer.
2. **Passage vectors are a cache** (`passage_vectors`, project migration 16), keyed by the
   passage text's SHA-256 and the embedding model's key (`built_in:<id>:<size>:<mtime>`,
   `ollama:<name>@<digest>`, `lm_studio:<name>`), so a changed model or passage is a miss and is
   recomputed. Like the search index it is derived, not audited, and written by the host outside
   the core lock (at most 256 passages per question; the rest are counted as unembedded and
   ranked by words). Vectors are checked (count, length, finite) and normalised.
3. **Embedding runtimes**: Folio's own pinned llama-server started in embedding mode as a second
   server for the registered embedding GGUF the role names (context 2048, admission-checked);
   Ollama `/api/embed`; LM Studio `/v1/embeddings`. All on 127.0.0.1 through `inference::http`.
4. **Streaming and Stop.** `ChatBackend::stream` passes text on as it arrives (llama-server SSE,
   Ollama NDJSON, OpenAI-style SSE with `include_usage`). The desktop calls the async
   `assistant_ask` command, which emits `assistant://delta` in ~100 ms batches; `assistant.stop`
   (a host session action) closes that session's connection at once. A stopped exchange is
   recorded with `outcome = cancelled`: what arrived is kept as written, marked partial, never
   checked and never turned into a suggestion. Only a complete answer is checked. Inference time
   is measured per request, from sending to the last byte or the stop.
5. **Role tests** (`models.test` query; async `test_model_role` command): a tiny request to the
   role's model; reports Folio's measured time, the reply, tokens as reported, and a context size
   only as the runtime states it (Folio's own load context, Ollama `num_ctx` or trained context
   via `/api/show`, LM Studio `/api/v0/models`), otherwise "not reported". Embeddings report the
   vector length. A failure is a report, not an error.
6. **Learning** has its own answer form: at most four short (≤ 500 characters) labelled, checked
   explanation statements and one to three questions for the student (check / reflect / apply);
   there is no field for wording, the system prompt forbids writing for the paper, and Folio
   drops any suggestion in Learning or Review.
7. **Review** reads the saved paper (`documents.body`, the given or most recently saved active
   paper) as numbered paragraphs, plus the assignment instructions the student gives, both as
   data in markers. Its form is labelled findings (requirement, argument, evidence, citation,
   organisation, clarity; problem, concern, strength) pointing at a paragraph or the whole paper,
   with no field for replacement text. The recorded `PaperContext` (document, revision,
   paragraphs, omitted count, instructions) is checked against that saved version (rebuilt from
   versions if the paper was saved meanwhile); findings pointing at paragraphs not supplied or
   quoting words not there are flagged. Deleting a session removes the paper text it read.

## Consequences

- Answers say how their passages were found; without an embedding model nothing pretends to
  understand meaning.
- `ai_messages` gains `outcome`, `retrieval`, `paper`; older rows read as before.
- Not yet run against a real Ollama or LM Studio, nor a real (non-test) embedding GGUF.
