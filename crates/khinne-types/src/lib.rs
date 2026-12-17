#![forbid(unsafe_code)]
//! Strongly typed identifiers and protocol-neutral events for Khinne.
//!
//! Everything here is transport agnostic: the WhatsApp adapter (or the offline
//! mock) maps its own wire format into these types before the router sees it.

use std::fmt;

use serde::{Deserialize, Serialize};

macro_rules! id_type {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            #[must_use]
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }

            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }

            #[must_use]
            pub fn into_inner(self) -> String {
                self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self(value)
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self(value.to_owned())
            }
        }
    };
}

id_type!(UserId, "A WhatsApp user JID or bare phone identifier.");
id_type!(GroupId, "A group chat JID.");
id_type!(
    MessageId,
    "A transport message identifier, used for deduplication."
);

/// Minimum permission level a caller must hold.
///
/// Ordering is meaningful: `Owner` implies `Admin` implies `User`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Permission {
    User,
    Admin,
    Owner,
}

impl Permission {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "user" => Some(Self::User),
            "admin" => Some(Self::Admin),
            "owner" => Some(Self::Owner),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Admin => "admin",
            Self::Owner => "owner",
        }
    }

    #[must_use]
    pub fn satisfies(self, required: Self) -> bool {
        self >= required
    }
}

/// Where a chat lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatKind {
    Private,
    Group,
}

/// Which chat kinds a plugin is willing to serve.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatScope {
    Private,
    Group,
    Both,
}

impl ChatScope {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "private" => Some(Self::Private),
            "group" => Some(Self::Group),
            "both" => Some(Self::Both),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Group => "group",
            Self::Both => "both",
        }
    }

    #[must_use]
    pub fn covers(self, kind: ChatKind) -> bool {
        match self {
            Self::Both => true,
            Self::Private => kind == ChatKind::Private,
            Self::Group => kind == ChatKind::Group,
        }
    }
}

/// Supported UI locales.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Locale {
    #[default]
    Id,
    En,
}

impl Locale {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "id" => Some(Self::Id),
            "en" => Some(Self::En),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::En => "en",
        }
    }
}

/// A normalized inbound message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncomingEvent {
    pub message_id: MessageId,
    pub sender: UserId,
    pub group: Option<GroupId>,
    pub text: String,
    pub timestamp_ms: u64,
    pub from_me: bool,
    #[serde(default)]
    pub sender_is_admin: bool,
}

impl IncomingEvent {
    #[must_use]
    pub fn chat_kind(&self) -> ChatKind {
        if self.group.is_some() {
            ChatKind::Group
        } else {
            ChatKind::Private
        }
    }

    #[must_use]
    pub fn chat_id(&self) -> String {
        match &self.group {
            Some(group) => group.to_string(),
            None => self.sender.to_string(),
        }
    }
}

/// An inline button attached to a `Reply::Buttons` message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Button {
    pub id: String,
    pub label: String,
}

impl Button {
    #[must_use]
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
        }
    }
}

/// A transport-neutral outbound message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reply {
    Text(String),
    Image {
        url: String,
        caption: Option<String>,
    },
    Audio {
        url: String,
        voice_note: bool,
    },
    Sticker {
        url: String,
    },
    Document {
        url: String,
        filename: String,
        mime: String,
    },
    Buttons {
        text: String,
        buttons: Vec<Button>,
    },
    Reaction {
        target: MessageId,
        emoji: String,
    },
    Delete {
        target: MessageId,
    },
}

impl Reply {
    #[must_use]
    pub fn text(value: impl Into<String>) -> Self {
        Self::Text(value.into())
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Text(text) => text.trim().is_empty(),
            Self::Buttons { text, buttons } => text.trim().is_empty() && buttons.is_empty(),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_ordering_is_strict() {
        assert!(Permission::Owner.satisfies(Permission::Admin));
        assert!(Permission::Admin.satisfies(Permission::User));
        assert!(!Permission::User.satisfies(Permission::Admin));
    }

    #[test]
    fn scope_covers_expected_chats() {
        assert!(ChatScope::Both.covers(ChatKind::Group));
        assert!(ChatScope::Private.covers(ChatKind::Private));
        assert!(!ChatScope::Private.covers(ChatKind::Group));
    }

    #[test]
    fn ids_roundtrip_display() {
        let id = UserId::from("628111222333");
        assert_eq!(id.to_string(), "628111222333");
        assert_eq!(UserId::new("x").as_str(), "x");
    }

    #[test]
    fn reply_text_empty_detection() {
        assert!(Reply::text("   ").is_empty());
        assert!(!Reply::text("ok").is_empty());
    }
}
