# Third-Party Notices

Khinne is licensed under Apache-2.0. Copyright (c) 2026 Khinne (ImKhinne).

Khinne links against the following open-source libraries. Each remains under
its own license; no third-party source is vendored into this repository.

| Crate | Version | License |
| --- | --- | --- |
| anyhow | 1.0 | MIT OR Apache-2.0 |
| futures-util | 0.3 | MIT OR Apache-2.0 |
| linkme | 0.3 | MIT OR Apache-2.0 |
| proc-macro2 | 1.0 | MIT OR Apache-2.0 |
| qrcode | 0.15 | MIT OR Apache-2.0 |
| quote | 1.0 | MIT OR Apache-2.0 |
| serde | 1.0 | MIT OR Apache-2.0 |
| serde_json | 1.0 | MIT OR Apache-2.0 |
| syn | 2.0 | MIT OR Apache-2.0 |
| thiserror | 2.0 | MIT OR Apache-2.0 |
| tokio | 1.54 | MIT |
| toml | 1.2 | MIT OR Apache-2.0 |
| tracing | 0.1 | MIT |
| tracing-subscriber | 0.3 | MIT |

The WhatsApp transport adapter is feature-gated behind `wa-live` and is not
built by default. Any upstream transport crate enabled by that feature keeps
its own license and is listed here once pinned.

Node.js (for `launcher.mjs`) is distributed by the Node.js project under the
MIT license. The launcher itself has no npm dependencies.
