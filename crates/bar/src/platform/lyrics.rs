//! The bar's lyrics source: a [`LyricsThread`] of `tessera-lyrics` (the media session reader
//! and the LRCLIB requests) whose results are posted to the UI thread as
//! [`SourceUpdate::Lyrics`]. A panic of one of its threads ends the bar like that of any other
//! worker (see [`super::spawn_worker`]).

use std::sync::Arc;

use tessera_lyrics::{LyricsInfo, LyricsPlan, LyricsQuery, LyricsSink, LyricsThread, SourceOptions};

use super::mailbox::Mailbox;
use crate::sources::SourceUpdate;

/// Delivers the lyrics thread's results to the UI thread.
struct MailboxSink(Arc<Mailbox>);

impl LyricsSink for MailboxSink {
    fn post(&self, query: LyricsQuery, info: Option<LyricsInfo>) {
        self.0.post_source(SourceUpdate::Lyrics { query, info });
    }

    fn panicked(&self, name: &str) {
        self.0.request_quit(super::exit::FAILURE, format!("the {name} thread panicked"));
    }
}

/// Starts the lyrics thread, paused if `paused`.
pub(crate) fn spawn(mailbox: Arc<Mailbox>, plan: LyricsPlan, paused: bool) -> std::io::Result<LyricsThread> {
    let options = SourceOptions {
        thread_prefix: "tessera-bar".to_owned(),
        // LRCLIB asks clients to name themselves.
        user_agent: format!("tessera-bar/{} (https://github.com/axelcypher/windowmanager)", env!("CARGO_PKG_VERSION")),
    };
    LyricsThread::spawn(options, Arc::new(MailboxSink(mailbox)), plan, paused)
}
