# ADR-0020: Evidence locators are computed by the app

- **Status:** recommended-pending-approval
- **Source:** M0 benchmark kit design (spikes/inference/README.md)
- **Closes:** -

## Context

Small models are less reliable at naming locations than at copying text; evidence verification needs exact locators.

## Decision

Models return quotes; the evaluator verifies each quote verbatim against the source and computes its locator itself. A model-supplied locator is advisory only.

## Alternatives considered

Trust model-supplied locators.

## Consequences

Removes a failure mode; quotes that appear more than once need a deterministic disambiguation rule.
