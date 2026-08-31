# trazium-verify

An independent verifier for [Trazium](https://trazium.com) evidence exports.

A Trazium run leaves the platform as a signed, append-only chain of events. You
export one with `trazium export --bundle`, and you get a `.tar` holding the
events, the payloads they reference, a manifest, and a `SHA256SUMS`. **This tool
checks that bundle against itself, and it shares no code with the thing that
produced it.**

That last part is the whole point. A verifier written by the same people, using
the same canonical-JSON library as the exporter, would agree with a bug as
readily as with the truth — it would make the same mistake in the same place and
call it verified. So the canonicalisation here is reimplemented from the written
specification (RFC 8785 / JCS, and ECMAScript `Number::toString`), and the only
third-party code is BLAKE3, SHA-256, a JSON parser and a Unicode normaliser —
each doing one small, well-understood job. If Trazium's canonicaliser and this
one ever disagree, one of them is wrong, and you find out here.

```
trazium-verify evidence.tar
```

Exit `0` if every check passes, `1` if any fails, `2` if the input could not be
read. A CI job gates on the number.

```
ok   files          2 file(s) match the manifest
ok   sums           SHA256SUMS matches every file it lists
ok   chain.links    3 event(s) link from genesis
ok   chain.hashes   3 event(s) recompute from their fields
ok   chain.head     the manifest's head is where the chain ends
ok   payloads       every present payload matches its event

verified — every event, payload and file is what it claims to be.
```

It takes a `.tar` bundle, an unpacked directory, or a bare `events.jsonl`
(chain checks only, no payloads or manifest).

## What it checks

| Check | Question it answers |
|---|---|
| `files` | Is every file the bytes the manifest's sha256 says it is? Catches a byte changed anywhere in a file. |
| `sums` | Does `SHA256SUMS` agree with the files, so the two summaries cannot say different things? |
| `chain.links` | Does each event's `prevHash` equal the previous event's `eventHash`, back to genesis? Catches a reordered, inserted or deleted event. |
| `chain.hashes` | Does each `eventHash` recompute as `blake3(canon(event) ‖ prevHash)`? Catches any field edited in place. |
| `chain.head` | Does the manifest's `chainHead` match where the chain actually ends? |
| `payloads` | Does each payload hash to the `payloadHash` its event names? |

The event hash is taken over the organisation id, which the `events.jsonl`
(the shape a log pipeline reads) does not carry. The manifest supplies it, so a
verifier that never saw Trazium's database still has every field the hash
covers.

## Threat model

**What this proves.** Given a bundle, that the events form an unbroken hash
chain from genesis; that no event field, and no payload, has been altered since
it was written; and that the files are the bytes the manifest and `SHA256SUMS`
describe. Altering the evidence — a decision an agent made, an argument a tool
was called with, the order things happened in — is not possible without at
least one check failing.

**What it does not prove, and cannot.**

- **That the chain is authentic rather than internally consistent.** A whole
  bundle can be fabricated from scratch: invent events, chain them correctly,
  write a matching manifest, and this passes. The chain proves *integrity* (it
  was not edited after the fact), not *provenance* (it came from a real Trazium
  instance). Provenance comes from where you got the bundle — a signed release,
  a TLS connection to the API, an auditor who watched the export — not from the
  bytes. If you need to bind a bundle to an instant and an instance, timestamp
  or countersign it out of band; that is a layer above this tool.

- **That the payloads mean what they say.** This checks that a payload is the
  bytes its event named. It does not read them. A tool that reported success
  while doing nothing produces a truthful chain of a false claim, and no
  hash-checker can tell the difference.

- **That a payload retention removed is still available.** Trazium's retention
  can drop a payload while keeping its event and hash. The manifest marks such a
  payload as absent, and this treats an absent-and-marked payload as fine — the
  chain still verifies. A payload that is *present but wrong* fails.

- **Anything about the tool binary you are running.** Verify the release
  signature (below) before trusting the verifier itself. A tampered verifier
  that always prints "verified" is the obvious attack on a verifier, and this
  document cannot defend against it — the signature can.

**Trust boundary.** The tool trusts its own dependencies (BLAKE3, SHA-256, a
JSON parser, a Unicode normaliser) and the platform it runs on. It trusts
nothing about the bundle: every input is treated as potentially hostile, parsed
defensively, and bounded. A malformed tar, a truncated file, a duplicate JSON
key, a non-finite number — each is a failure, never a crash and never a pass.

## Verifying the release

Releases are built in CI and signed. Before running a downloaded binary:

```bash
# The checksum the release publishes, over the binary you downloaded.
shasum -a 256 -c trazium-verify-<target>.sha256

# The signature, made in CI with Sigstore — no long-lived key to leak.
cosign verify-blob \
  --certificate trazium-verify-<target>.pem \
  --signature   trazium-verify-<target>.sig \
  --certificate-identity-regexp 'https://github.com/Trazium/verify/.*' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  trazium-verify-<target>
```

Or build it yourself — it is a few hundred lines of Rust with four
dependencies, and reading it is the strongest verification there is.

## Building

```bash
cargo build --release
cargo test        # includes a real export produced by Trazium, checked here
```

The test fixture in `tests/fixtures/` is a genuine bundle from Trazium's
exporter. The tests verify it passes, and that flipping a single byte anywhere
in any file is caught.

## License

Apache-2.0.
