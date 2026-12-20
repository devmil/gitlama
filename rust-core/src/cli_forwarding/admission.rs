//! Request admission shared by the Unix socket and Windows named pipe.

use super::protocol::{
    ForwardAction, ForwardRequest, ForwardResponse, ResponseCode, NONCE_LEN, TOKEN_LEN,
};
use std::collections::{BTreeSet, VecDeque};
use std::sync::Mutex;

const MAX_REPLAY_NONCES: usize = 1024;

#[derive(Default)]
struct ReplayState {
    ordered: VecDeque<[u8; NONCE_LEN]>,
    seen: BTreeSet<[u8; NONCE_LEN]>,
}

#[derive(Default)]
pub(super) struct ReplayGuard {
    state: Mutex<ReplayState>,
}

impl ReplayGuard {
    /// Called only after the transport has verified the peer. An invalid
    /// token must never consume a nonce from the server's replay window.
    pub(super) fn dispatch(
        &self,
        request: ForwardRequest,
        token: &[u8; TOKEN_LEN],
        handler: &dyn Fn(ForwardAction) -> ForwardResponse,
    ) -> ForwardResponse {
        if !constant_time_eq(&request.token, token) {
            ForwardResponse::Rejected {
                code: ResponseCode::Authentication,
                detail: "authentication_failed".to_owned(),
            }
        } else if !self.accept(request.nonce) {
            ForwardResponse::Rejected {
                code: ResponseCode::Replay,
                detail: "replay_rejected".to_owned(),
            }
        } else {
            handler(request.action)
        }
    }

    fn accept(&self, nonce: [u8; NONCE_LEN]) -> bool {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !state.seen.insert(nonce) {
            return false;
        }
        state.ordered.push_back(nonce);
        if state.ordered.len() > MAX_REPLAY_NONCES {
            if let Some(expired) = state.ordered.pop_front() {
                state.seen.remove(&expired);
            }
        }
        true
    }
}

fn constant_time_eq(left: &[u8; TOKEN_LEN], right: &[u8; TOKEN_LEN]) -> bool {
    left.iter()
        .zip(right)
        .fold(0_u8, |difference, (left, right)| {
            difference | (left ^ right)
        })
        == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_authenticated_fresh_requests_reach_the_handler() {
        let guard = ReplayGuard::default();
        let request = ForwardRequest {
            token: [1; TOKEN_LEN],
            nonce: [2; NONCE_LEN],
            action: ForwardAction::Activate,
        };
        let reject = |_| panic!("rejected request reached handler");
        assert!(matches!(
            guard.dispatch(request.clone(), &[0; TOKEN_LEN], &reject),
            ForwardResponse::Rejected {
                code: ResponseCode::Authentication,
                ..
            }
        ));
        assert_eq!(
            guard.dispatch(request.clone(), &request.token, &|_| {
                ForwardResponse::Accepted
            }),
            ForwardResponse::Accepted
        );
        assert!(matches!(
            guard.dispatch(request.clone(), &request.token, &reject),
            ForwardResponse::Rejected {
                code: ResponseCode::Replay,
                ..
            }
        ));
    }
}
