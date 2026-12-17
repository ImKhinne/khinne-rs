#![forbid(unsafe_code)]
//! Built-in plugins for Khinne.
//!
//! Each plugin is an async function annotated with `#[khinne_plugin(...)]`.
//! Registration happens at compile time through `linkme`; there is no runtime
//! directory scan and no dynamic library loading.

#[cfg(feature = "plugins-core")]
mod core_plugins;

#[cfg(feature = "dev-tools")]
mod dev_tools;

/// Number of plugin factories linked into the binary.
///
/// Calling this from the application crate also guarantees the linker keeps
/// this crate's `linkme` registrations in the final binary.
#[must_use]
pub fn registered_plugin_count() -> usize {
    khinne_plugin_api::PLUGIN_REGISTRY.len()
}
