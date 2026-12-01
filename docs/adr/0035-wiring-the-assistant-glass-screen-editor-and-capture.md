# ADR-0035: Wiring the assistant, Glass Screen, the editor and Capture together

Status: accepted (built)

## Context

The assistant (ADR-0033), Glass Screen (ADR-0034), the paper editor (ADR-0031), Folio Capture
(ADR-0029) and the process record (ADR-0028) were built in parallel. Each recorded its own part;
the joins between them were missing or approximate: the AI usage statement silently dropped
token counts, figure readings sat outside any session, accepted suggestions could not reach the
paper, pasted web text was never matched to a captured source, and the network indicator did not
know about the Capture receiver.

## Decision

1. **Token totals are sums of what was reported, and say what was not.** The statement counts
   tokens per exchange (`ai_messages`), not per session: "Tokens in: N reported by k of m
   exchange(s); the other j did not report it", plus how many sessions include unreported
   exchanges. With nothing reported it reads "not reported", never 0. Inference time is the
   time Folio measured around each request (a session's open time is not inference).
2. **A Glass Screen reading is an assistant session.** The host records the exchange with
   `ai.vision.record` (host-only, system actor): one session of mode `vision` per reading, with
   the model, the prompt (naming the figure), the answer as written and the tokens as reported;
   failures are recorded too. `figure.read` (assistant actor) then accepts only that session's
   recorded answer, by that session's model, for that figure, once. The reading still lives only
   in `figure_readings`; it remains a suggestion and can never become a statistic. The Assistant
   panel cannot start a `vision` session.
3. **Accepted suggestions reach the paper by the student's click.** "Insert into paper" puts the
   kept words (own version, kept part, or all) after the cursor's top-level block as new
   paragraphs declared `ai_inserted{suggestion_id}`. When `document.save` is accepted, the core
   records `ai.suggestion.incorporated {segment_id, document_id, words_as_accepted}` in the same
   transaction. A save naming a suggestion that does not exist or was not accepted is refused.
4. **Pasted web text names its captured source.** For `pasted_external{url}` the core fills
   `source_id` from `capture::source_for_url` at save time; a source id sent by the window is
   replaced by Folio's own match (or none). No clipboard monitoring: only paste events in the
   editor, and only what the browser hands to that paste.
5. **The network status knows the Capture receiver**: `capture_listening`, `capture_port`, and a
   "Folio Capture receiver on 127.0.0.1:<port>" entry among loopback services.
6. The status bar's record count refreshes on every event, not only research events.

## Consequences

- The statement adds "Glass Screen: model readings of figures" (when, figure, model, tokens) and
  suggestion outcomes from `ai_suggestions` (accepted in full, partly, modified, rejected, put
  into the paper, undecided).
- Deleting a vision session removes its prompt and answer from `ai_messages`; the figure's
  reading stays in `figure_readings`, which is append-only by design (ADR-0034).
- No new migrations or record kinds.
