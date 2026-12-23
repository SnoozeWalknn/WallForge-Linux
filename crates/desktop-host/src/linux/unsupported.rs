//! Linux placeholders for Windows-only desktop diagnostics and synthetic test host.
//!
//! Each type is uninhabited (a private `std::convert::Infallible` field); its constructor
//! returns [`DesktopHostError::Unsupported`], so no value ever exists and the methods are
//! `match self.never {}`.

use std::convert::Infallible;

use super::DesktopEmbedTarget;
use crate::{DesktopHostError, PixelRect, Result};

/// Synthetic Windows 24H2 test harness. Uninhabited on Linux.
#[derive(Debug)]
pub struct Synthetic24h2Host {
    never: Infallible,
}

impl Drop for Synthetic24h2Host {
    /// Never runs: the type is uninhabited. The impl keeps `drop(..)` meaningful to callers,
    /// as on Windows where these types own OS resources.
    fn drop(&mut self) {
        match self.never {}
    }
}

impl Synthetic24h2Host {
    /// Always returns `Err(Unsupported("synthetic desktop host"))`.
    pub fn create(bounds: PixelRect) -> Result<Self> {
        let _ = bounds;
        Err(DesktopHostError::Unsupported("synthetic desktop host"))
    }

    /// Returns the embed target of the synthetic hierarchy.
    #[must_use]
    pub fn as_embed_target(&self) -> DesktopEmbedTarget {
        match self.never {}
    }

    /// Returns the synthetic overlay handle as `isize`.
    #[must_use]
    pub fn overlay_hwnd_isize(&self) -> isize {
        match self.never {}
    }

    /// Returns the synthetic parent handle as `isize`.
    #[must_use]
    pub fn parent_hwnd_isize(&self) -> isize {
        match self.never {}
    }
}
