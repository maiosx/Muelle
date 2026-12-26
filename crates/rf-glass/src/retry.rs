//! When the engine had to fall back to Desktop Duplication because a Windows.Graphics.Capture session could not be made, how often it
//! tries the session again.
//!
//! WHAT WAS SEEN (the user's trial without Explorer): the session could not make a capture item for the monitor ("Could not capture the
//! given monitor"), the engine fell back to Desktop Duplication, and that fallback hides every rustyfiles window from screenshots,
//! recordings and screen sharing (`WDA_EXCLUDEFROMCAPTURE`); the user was sharing the screen and the dock was missing from the stream.
//! The engine chose the backend ONCE per start and kept it for as long as glass was on screen, so a failure that was only passing (the
//! shell not there yet, a display still waking up) cost the stream for the rest of the run.
//!
//! NOW. A fallback that came from a SESSION failure (not from the system saying no to the border-free capture, which is a decision and
//! not a failure) is looked at again: after [`PAUSES`] and then every [`LAST_PAUSE`], the engine asks the permission and tries a
//! session on a monitor that has glass in view; when one opens, the engine goes back to sessions for all its windows and the windows
//! are visible to captures again. Each try costs one permission read (about 3 ms, a WinRT call) and, when the permission is there, one
//! session made and, when it works, kept. While the engine does not use Desktop Duplication nothing of this runs.

use std::time::{Duration, Instant};

/// The pauses before the first tries.
pub(super) const PAUSES: [Duration; 3] = [Duration::from_secs(10), Duration::from_secs(30), Duration::from_secs(60)];
/// The pause between tries after those.
pub(super) const LAST_PAUSE: Duration = Duration::from_secs(300);

/// The schedule of one fallback.
#[derive(Debug)]
pub(super) struct SessionRetry {
    failures: usize,
    next: Instant,
}

impl SessionRetry {
    /// The fallback began at `now`.
    pub(super) fn new(now: Instant) -> SessionRetry {
        SessionRetry { failures: 0, next: now + PAUSES[0] }
    }

    /// Whether a try may be made now.
    pub(super) fn due(&self, now: Instant) -> bool {
        now >= self.next
    }

    /// A try was made and failed (or the permission was not there): the next one is after the next pause.
    pub(super) fn failed(&mut self, now: Instant) {
        self.failures += 1;
        self.next = now + PAUSES.get(self.failures).copied().unwrap_or(LAST_PAUSE);
    }

    pub(super) fn failures(&self) -> usize {
        self.failures
    }
}
