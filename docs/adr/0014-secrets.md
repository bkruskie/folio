# ADR-0014: Secrets

- **Status:** approved
- **Source:** Stage 1 Architecture Reconciliation (approved by owner, 2026-11-11)
- **Closes:** -

## Context

No secrets are needed for W4, but the location must be fixed in advance.

## Decision

Windows Credential Manager via the keyring crate when needed; never in databases, logs or prompts.

## Alternatives considered

Encrypted file.

## Consequences

None for W4.
