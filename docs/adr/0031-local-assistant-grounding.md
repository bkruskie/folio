# ADR-0031: The local assistant — adapters, recorded sessions, checked answers

Status: accepted (first slice)

## Context

Folio's assistant must run on this computer only, never present an inference as a fact, and
leave a record an instructor can read. Models lie about quotations and cite things they were not
given; runtimes differ in what they report.

## Decision

1. **One adapter trait** (`inference::backends::ChatBackend`) over the built-in llama.cpp server,
   Ollama (`/api/chat`, default 127.0.0.1:11434) and LM Studio (`/v1/chat/completions`, default
   127.0.0.1:1234). Every request goes through `inference::http::send`, which always connects to
   127.0.0.1; `loopback_port` refuses any other host or scheme. Token counts and versions are
   read only when the runtime returns them; otherwise they stay `None` ("not reported").
2. **Roles** (writing/research, reasoning, vision, embeddings) live in app settings
   (`settings.model_roles.set`, student only). Unassigned means the model loaded in Folio.
3. **The model never writes a record.** `assistant.start` / `assistant.ask` are host session
   actions: the host fills in the model it really uses (`ai.session.start`, host-only), finds
   passages (FTS OR-query within a budget), calls the model outside the core lock, and records the
   exchange as the system actor (`ai.exchange.record`, host-only). The handler re-reads every
   passage from `asset_segments` and checks its SHA-256 before recording.
4. **Passages are data.** They are numbered inside `<<<PASSAGE n>>>` markers after an instruction
   that nothing inside them is an instruction (Blueprint's defence).
5. **Constrained answers, checked by Folio.** The model must return `{statements:[{text, label,
   passages, quote}], not_found, suggestion}` with labels documented / interpretation / synthesis
   / inference / hypothesis / unverified. Folio then checks, deterministically: cited passage
   numbers not supplied are dropped and named; a quote must be in a cited passage word for word
   (`research::quote_found`); a sourced label with no passage is unsupported; if nothing is
   supported the answer is "not found in your sources". An answer not in the form is kept as
   written and marked unreadable. The checked result is what is stored and shown.
6. **Suggestions** move by separate student commands, each audited:
   `ai.suggestion.generated → viewed → accepted | partially_accepted (char span) | rejected`,
   then `modified` and `incorporated {segment_id}`.
7. **The assistant actor only proposes**: `evidence.propose`, `claim.suggest_kind`,
   `claim.propose_link`, run by trusted code inside an open session.
8. **Deletion** removes contents (prompts, passages, answers, suggestion text) and keeps the
   facts (model, times, counts, usage) plus an `ai.session.deleted` event. Rows cannot be deleted.
9. `ai_sessions` keeps plain `backend`, `model_name`, `model_version`, `mode`, `started_at`,
   `ended_at`, `input_tokens`, `output_tokens` for the AI usage statement (ADR-0028). Totals are
   NULL unless every exchange in the session reported them.

## Consequences

- An answer's standing is Folio's check, not the model's say-so.
- Retrieval is lexical for now; embeddings (the role exists) can replace it without changing the
  record.
- A command result carrying an answer is not stored in the idempotency table unless the caller
  sets a key; the host never sets one for `ai.exchange.record`, so deletion leaves no copy.
