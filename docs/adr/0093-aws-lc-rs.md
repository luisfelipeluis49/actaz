# ADR 0093: One TLS library, aws-lc-rs, with a switch to the classical key exchange

- **Status:** Accepted
- **Date:** 2026-12-25
- **Issue:** [#491](https://github.com/luisfelipeluis49/actaz/issues/491)
- **Related:** [ADR 0092](0092-laravel-rust-0-5-0-upgrade.md) (laravel-rust 0.5.0), [ADR 0086](0086-nfse-issuance.md) (mutual TLS with the tax authority)

> **For the deploy guide:** if a government server does not answer at all (a timeout or a reset, not a certificate error), set `TLS_CLASSICAL_KEY_EXCHANGE=true` and restart every ActaZ process: web server, workers and scheduler ([deploy.md](../deploy.md#old-servers-that-do-not-answer-491)). laravel-rust 0.5.0 (ADR 0092) goes out only together with this change.

## Context

`rustls` needs a library for the cryptography, its provider. ActaZ used `ring`. Since 0.23.48, `rustls` marks its `ring` provider as deprecated, because it has no post-quantum key exchange. laravel-rust 0.4.0 already moved to `aws-lc-rs` (ADR 0092), so ActaZ compiled both.

## Decision

### One provider

`rustls`, `tokio-rustls` and `rcgen` use `aws-lc-rs`. The HTTP client (`reqwest`) has no provider of its own: it takes the one of the process. `ring` is no longer compiled for any platform: `cargo tree -i ring --target all -e all` finds nothing. **Its name stays in `Cargo.lock`**, because Cargo also writes down an optional package that another one only mentions (`ring?/alloc` in `rustls-webpki` 0.103). `rustls-webpki` 0.104, which comes with `rustls` 0.24, no longer mentions it. So check the tree, not the lock file. The local TLS servers of the tests name their provider with `builder_with_provider()`, because the builders without it are deprecated too.

### Switch to the classical key exchange

`aws-lc-rs` offers X25519MLKEM768 first. The first message of a connection becomes about 1.2 kB longer and no longer fits into one network packet. A correct server without this group picks another one from the same message. Some old servers and firewalls drop the message instead, and the connection fails before any certificate is seen.

ActaZ writes the order down itself: X25519MLKEM768, X25519, P-256, P-384. The default of `rustls` changes between small versions: 0.23.49 moved P-384 before X25519, and the first message has a key share only for the post-quantum group and for the first classical one. A server that allows X25519 and P-256 only would then need a second round, which old software sometimes handles badly.

`TLS_CLASSICAL_KEY_EXCHANGE=true` offers only X25519, P-256 and P-384, as ActaZ did with `ring`.

- **For the whole process, not for one server.** `reqwest` copies the provider of the process when it builds a client. Its way to take a ready TLS configuration ignores `.identity()`, which carries the A1 certificate of the firm. A switch per server would mean building the mutual TLS configuration ourselves.
- **Set in `main`, before the application.** The framework installs its provider only when there is none. So the web server, the workers and the commands all follow the switch.
- **A wrong value stops the start.** `Deployment` reads the same variable. In production every process logs a warning while the switch is on, so that it is not forgotten.
- **What it does not change:** certificates are checked as before, and TLS 1.2 and 1.3 stay. The object storage and SQS clients choose `aws-lc-rs` themselves and do not follow the switch; they are modern servers. A classical key exchange is still secure today. It only lacks the protection against someone who records traffic now to decrypt it with a future quantum computer.

### Tests

They run in memory, without the network, and do not change the provider of the process (`src/services/tls_key_exchange.rs`): the groups in the first message with and without the switch, and a full handshake with a server that knows only TLS 1.2 and P-256.

## Measured

Cranelift development build on the owner's computer. The LLVM release build was not measured.

| | `ring` | `aws-lc-rs` |
| --- | --- | --- |
| Compiling a small HTTPS client from nothing, no cache, 4 jobs | 14 s (12 s of CPU) | 62 s (53 s of CPU) |
| Size of that program | 16.8 MB | 23.6 MB |
| Its build files on disk | 72 MB | 170 MB |

The whole ActaZ server in the development build, with debug information:

| Version | Size |
| --- | --- |
| laravel-rust 0.3.0, `ring` only | 470.2 MB |
| laravel-rust 0.5.0, both libraries (ADR 0092) | 476.6 MB |
| this change, `aws-lc-rs` only | 477.1 MB, with the features merged in between |

So most of the growth of about 7 MB comes with the framework.

`aws-lc-sys` compiles C code, so a build machine needs a C compiler, as `ring` did. It does not need CMake on Linux x86-64.

## Consequences

- One TLS library to update. A security advisory for `ring` may still be reported because of the lock file, but does not affect the program.
- The first build on a computer takes about 50 seconds longer. After that the compiled library comes from the cache.

## Open points

- **No real government server was contacted.** Whether São Paulo, the national NFS-e and the courts accept the longer message is unknown. Test it when a real certificate and the owner's approval for a request exist. Until then: if a connection fails without an answer from the server, turn the switch on and try again.
