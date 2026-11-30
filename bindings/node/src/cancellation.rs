//! Per-call cooperative cancellation that a JavaScript `AbortSignal` drives.

use cellrune_interop::CancellationToken;
use napi_derive::napi;

/// Cancels the one calculation it is passed to, through the session's cooperative cancellation.
#[napi]
#[derive(Default)]
pub struct NativeCancellation {
    token: CancellationToken,
}

#[napi]
impl NativeCancellation {
    /// Creates a handle whose calculation is also cancelled `timeout_ms` milliseconds from now,
    /// when given.
    #[napi(constructor)]
    pub fn new(timeout_ms: Option<f64>) -> Self {
        // The wrapper passes a non-negative finite timeout; one past the longest `Duration` is as
        // unbounded as one the clock cannot reach.
        let token = timeout_ms.map_or_else(CancellationToken::new, |milliseconds| {
            CancellationToken::with_timeout(
                std::time::Duration::try_from_secs_f64(milliseconds / 1000.0)
                    .unwrap_or(std::time::Duration::MAX),
            )
        });
        Self { token }
    }

    /// Requests cancellation of the calculation this handle was passed to.
    #[napi(catch_unwind)]
    pub fn cancel(&self) {
        self.token.cancel();
    }
}

/// Returns the token of an optional handle, or a token nothing cancels but the session.
pub(crate) fn token(cancellation: Option<&NativeCancellation>) -> CancellationToken {
    cancellation.map_or_else(CancellationToken::new, |handle| handle.token.clone())
}
