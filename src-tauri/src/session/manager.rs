use super::{Exchange, SessionError};
use crate::context::SummaryCache;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[derive(Default)]
pub struct SessionManager {
    sessions: Mutex<HashMap<Uuid, Session>>,
}

struct Session {
    summary: SummaryCache,
    owner: String,
    history: Arc<AsyncMutex<Vec<Exchange>>>,
    lifetime: CancellationToken,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.lifetime.cancel();
    }
}

/// Holds only this conversation's lock. Dropping an unfinished turn discards it.
pub struct SessionTurn {
    pub(crate) summary: SummaryCache,
    history: OwnedMutexGuard<Vec<Exchange>>,
    cancellation: CancellationToken,
}

impl SessionManager {
    pub fn create(&self, owner: &str) -> Uuid {
        let id = Uuid::new_v4();
        self.restore(owner, id, Vec::new(), SummaryCache::default())
            .expect("new session id");
        id
    }

    pub(crate) fn restore(
        &self,
        owner: &str,
        id: Uuid,
        history: Vec<Exchange>,
        summary: SummaryCache,
    ) -> Result<(), SessionError> {
        let mut sessions = self.sessions.lock().unwrap();
        if let Some(existing) = sessions.get(&id) {
            if existing.owner != owner || existing.history.try_lock().is_err() {
                return Err(SessionError::Busy);
            }
        }
        sessions.insert(
            id,
            Session {
                summary,
                owner: owner.to_owned(),
                history: Arc::new(AsyncMutex::new(history)),
                lifetime: CancellationToken::new(),
            },
        );
        Ok(())
    }

    pub fn begin(&self, owner: &str, id: Uuid) -> Result<SessionTurn, SessionError> {
        let sessions = self.sessions.lock().unwrap();
        let session = sessions
            .get(&id)
            .filter(|s| s.owner == owner)
            .ok_or(SessionError::NotFound)?;
        let history = session
            .history
            .clone()
            .try_lock_owned()
            .map_err(|_| SessionError::Busy)?;
        Ok(SessionTurn {
            summary: session.summary.clone(),
            history,
            cancellation: session.lifetime.child_token(),
        })
    }

    pub fn delete(&self, owner: &str, id: Uuid) -> bool {
        let mut sessions = self.sessions.lock().unwrap();
        if !sessions.get(&id).is_some_and(|s| s.owner == owner) {
            return false;
        }
        sessions.remove(&id);
        true
    }

    pub fn clear(&self, owner: &str) {
        self.sessions
            .lock()
            .unwrap()
            .retain(|_, session| session.owner != owner);
    }
}

impl SessionTurn {
    pub fn history(&self) -> &[Exchange] {
        &self.history
    }

    pub fn cancellation(&self) -> CancellationToken {
        self.cancellation.clone()
    }

    /// Returns false if cancellation won the race with the completed response.
    pub fn commit(mut self, user: String, assistant: String) -> bool {
        if self.cancellation.is_cancelled() {
            return false;
        }
        self.history.push(Exchange { user, assistant });
        true
    }
}
