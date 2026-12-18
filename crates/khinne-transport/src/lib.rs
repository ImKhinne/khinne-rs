#![forbid(unsafe_code)]
//! Transport boundary for Khinne.
//!
//! The router only knows this trait. [`MockTransport`] is a fully working
//! in-process implementation used by unit and end-to-end tests, so the whole
//! pipeline can be exercised offline. The live WhatsApp adapter is feature
//! gated behind `wa-live` and currently ships as an explicit stub: upstream
//! transport crates change shape frequently, and guessing an API would be
//! worse than returning a clear error.

use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use khinne_types::Reply;

pub type TransportFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, TransportError>> + Send + 'a>>;

#[derive(Debug, thiserror::Error)]
pub enum TransportError {
    #[error("transport unavailable: {0}")]
    Unavailable(String),
    #[error("send failed: {0}")]
    SendFailed(String),
}

/// Contract every adapter implements.
pub trait BotTransport: Send + Sync {
    fn name(&self) -> &'static str;

    fn send<'a>(&'a self, chat: &'a str, reply: &'a Reply) -> TransportFuture<'a, ()>;

    /// Request a pairing code for a phone number (digits only).
    fn request_pairing_code<'a>(&'a self, phone: &'a str) -> TransportFuture<'a, String>;

    /// Request a QR payload string for linking a device.
    fn request_qr<'a>(&'a self) -> TransportFuture<'a, String>;
}

/// Offline adapter. Records every outbound message so tests can assert on it.
#[derive(Debug, Default)]
pub struct MockTransport {
    sent: Mutex<Vec<(String, Reply)>>,
}

impl MockTransport {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn sent(&self) -> Vec<(String, Reply)> {
        self.sent
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    #[must_use]
    pub fn sent_count(&self) -> usize {
        self.sent.lock().map(|guard| guard.len()).unwrap_or(0)
    }
}

impl BotTransport for MockTransport {
    fn name(&self) -> &'static str {
        "mock"
    }

    fn send<'a>(&'a self, chat: &'a str, reply: &'a Reply) -> TransportFuture<'a, ()> {
        Box::pin(async move {
            let mut guard = self
                .sent
                .lock()
                .map_err(|_| TransportError::SendFailed("mock lock poisoned".to_owned()))?;
            guard.push((chat.to_owned(), reply.clone()));
            Ok(())
        })
    }

    fn request_pairing_code<'a>(&'a self, phone: &'a str) -> TransportFuture<'a, String> {
        Box::pin(async move {
            if phone.chars().all(|c| c.is_ascii_digit()) && !phone.is_empty() {
                Ok("MOCK-0000".to_owned())
            } else {
                Err(TransportError::Unavailable(
                    "mock pairing requires digits only".to_owned(),
                ))
            }
        })
    }

    fn request_qr<'a>(&'a self) -> TransportFuture<'a, String> {
        Box::pin(async { Ok("khinne-mock-pairing-payload".to_owned()) })
    }
}

#[cfg(feature = "wa-live")]
pub mod wa_live {
    //! Live adapter contract, intentionally not linked to an upstream crate.
    //!
    //! Audit 2026-12-18: no pure-Rust WhatsApp Web crate met every requirement
    //! at once (Apache-2.0-compatible license, maintained, rustls without
    //! OpenSSL, static musl, workspace MSRV 1.80, session storage through
    //! `khinne-store`). `whatsapp-rust` 0.9.0 is MIT/rustls/active but needs
    //! Rust 1.95 and replaces storage with its own `Backend` trait; `wa-rs`
    //! 0.2.0 is a lightly maintained edition-2024 fork; `soblendwa` 0.2.1
    //! needs Rust 1.89 and is unproven; `ruwa` 1.0.0 has no reachable repo.
    //! The module stays explicit and returns `Unavailable` instead of faking
    //! a connection.
    //!
    //! A future backend receives the [`SessionStore`] credentials must be
    //! persisted into via [`WaLiveTransport::with_session_store`], so wiring
    //! the transport later does not change this surface.

    use std::sync::Arc;

    use khinne_store::SessionStore;
    use khinne_types::Reply;

    use super::{BotTransport, TransportError, TransportFuture};

    const UNAVAILABLE: &str = "wa-live: no audited upstream adapter is linked";

    pub struct WaLiveTransport {
        session_store: Option<Arc<dyn SessionStore>>,
    }

    impl std::fmt::Debug for WaLiveTransport {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("WaLiveTransport")
                .field("has_session_store", &self.session_store.is_some())
                .finish()
        }
    }

    impl WaLiveTransport {
        #[must_use]
        pub fn new() -> Self {
            Self {
                session_store: None,
            }
        }

        /// Attach the durable store a real backend must load/save sessions in.
        #[must_use]
        pub fn with_session_store(mut self, store: Arc<dyn SessionStore>) -> Self {
            self.session_store = Some(store);
            self
        }

        #[must_use]
        pub fn session_store(&self) -> Option<&Arc<dyn SessionStore>> {
            self.session_store.as_ref()
        }
    }

    impl Default for WaLiveTransport {
        fn default() -> Self {
            Self::new()
        }
    }

    impl BotTransport for WaLiveTransport {
        fn name(&self) -> &'static str {
            "wa-live(unavailable)"
        }

        fn send<'a>(&'a self, _chat: &'a str, _reply: &'a Reply) -> TransportFuture<'a, ()> {
            Box::pin(async { Err(TransportError::Unavailable(UNAVAILABLE.to_owned())) })
        }

        fn request_pairing_code<'a>(&'a self, _phone: &'a str) -> TransportFuture<'a, String> {
            Box::pin(async { Err(TransportError::Unavailable(UNAVAILABLE.to_owned())) })
        }

        fn request_qr<'a>(&'a self) -> TransportFuture<'a, String> {
            Box::pin(async { Err(TransportError::Unavailable(UNAVAILABLE.to_owned())) })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mock_records_messages() {
        let transport = MockTransport::new();
        transport
            .send("chat", &Reply::text("hi"))
            .await
            .expect("mock send");
        assert_eq!(transport.sent_count(), 1);
        assert_eq!(transport.sent()[0].0, "chat");
    }

    #[tokio::test]
    async fn mock_pairing_rejects_bad_phone() {
        let transport = MockTransport::new();
        assert!(transport.request_pairing_code("62-811").await.is_err());
        assert!(transport.request_pairing_code("62811").await.is_ok());
    }

    #[cfg(feature = "wa-live")]
    #[tokio::test]
    async fn wa_live_contract_accepts_store_and_stays_explicit() {
        use std::sync::Arc;

        let store = Arc::new(khinne_store::InMemorySessionStore::new());
        let transport = wa_live::WaLiveTransport::new().with_session_store(store);
        assert!(transport.session_store().is_some());
        assert_eq!(transport.name(), "wa-live(unavailable)");
        assert!(matches!(
            transport.request_qr().await,
            Err(TransportError::Unavailable(_))
        ));
        assert!(matches!(
            transport.send("chat", &Reply::text("hi")).await,
            Err(TransportError::Unavailable(_))
        ));
    }
}
