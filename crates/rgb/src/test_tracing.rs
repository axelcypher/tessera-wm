//! Tests that record `tracing` events with a scoped subscriber (`with_default`).
//!
//! Without a global subscriber, `tracing-core` computes the interest of a callsite that another
//! thread registers first from *that* thread's default, which has no subscriber: it caches
//! `never`, and the scoped subscriber of the test never sees an event of that callsite. Worker
//! threads of parallel tests register the same callsites (a warning about a failed connection,
//! say), so these tests lost their events now and then (review phase 5, attempt 10, P5v10-N4).
//!
//! [`install`] sets, once for the test program, a global subscriber that records nothing but
//! keeps every callsite at `sometimes`: whether an event is recorded is then asked of the
//! subscriber of the current thread each time.

use std::sync::Once;

use tracing::subscriber::Interest;
use tracing::{Event, Metadata, Subscriber, span};

/// Records nothing; every callsite stays `sometimes`.
struct Quiet;

impl Subscriber for Quiet {
    fn register_callsite(&self, _: &'static Metadata<'static>) -> Interest {
        Interest::sometimes()
    }

    fn enabled(&self, _: &Metadata<'_>) -> bool {
        false
    }

    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }

    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}

    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}

    fn event(&self, _: &Event<'_>) {}

    fn enter(&self, _: &span::Id) {}

    fn exit(&self, _: &span::Id) {}
}

/// Sets the global subscriber of the test program (once; later calls do nothing). Call it at
/// the start of every test that records events with a scoped subscriber.
pub(crate) fn install() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // Fails only if another global subscriber was set, which keeps callsites alive as well.
        let _ = tracing::subscriber::set_global_default(Quiet);
    });
}
