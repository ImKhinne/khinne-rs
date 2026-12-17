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
    //! Live adapter stub.
    //!
    //! Status: not wired. `wacore`/`whatsapp-rust` publish releases, but their
    //! public API has not been validated against a pinned version in this
    //! repository. Wiring them blindly would violate the no-guess rule, so the
    //! adapter refuses to run until a verified implementation lands.
    //!
    //! Upgrade path: pin the upstream crate in `Cargo.toml`, map its inbound
    //! events into `khinne_types::IncomingEvent`, implement `BotTransport`,
    //! then add an integration test that boots against a throwaway number.

    use super::{BotTransport, TransportError, TransportFuture};
    use khinne_types::Reply;

    #[derive(Debug)]
    pub struct WaLiveTransport;

    impl WaLiveTransport {
        #[must_use]
        pub fn new() -> Self {
            Self
        }
    }

    impl Default for WaLiveTransport {
        fn default() -> Self {
            Self::new()
        }
    }

    impl BotTransport for WaLiveTransport {
        fn name(&self) -> &'static str {
            "wa-live(stub)"
        }

        fn send<'a>(&'a self, _chat: &'a str, _reply: &'a Reply) -> TransportFuture<'a, ()> {
            Box::pin(async {
                Err(TransportError::Unavailable(
                    "wa-live adapter is a verified-stub; upstream API not wired".to_owned(),
                ))
            })
        }

        fn request_pairing_code<'a>(&'a self, _phone: &'a str) -> TransportFuture<'a, String> {
            Box::pin(async {
                Err(TransportError::Unavailable(
                    "wa-live adapter is a verified-stub; upstream API not wired".to_owned(),
                ))
            })
        }

        fn request_qr<'a>(&'a self) -> TransportFuture<'a, String> {
            Box::pin(async {
                Err(TransportError::Unavailable(
                    "wa-live adapter is a verified-stub; upstream API not wired".to_owned(),
                ))
            })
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
}
