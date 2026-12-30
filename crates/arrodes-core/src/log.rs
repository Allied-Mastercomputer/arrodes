//! The word of the parts that do not say how grave a thing is. Everything else uses the macros of `tracing` itself; where it is
//! written is set up by the adapter that keeps the log.

/// Writes a line into the log of the app.
pub fn note(what: impl std::fmt::Display) {
    tracing::info!("{what}");
}
