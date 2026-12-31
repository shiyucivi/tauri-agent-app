use super::{Exchange, SessionError};
use crate::context::{Summary, SummaryCache};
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
    owner: String,
    history: Arc<AsyncMutex<History>>,
    lifetime: CancellationToken,
}

pub(crate) struct LastExchange {
    pub id: Uuid,
    pub run_id: Uuid,
    pub user: String,
    pub answered: bool,
}

#[derive(Default)]
pub(crate) struct History {
    // Only selected answers are model input. Every saved run advances the cursor.
    pub pairs: Vec<Exchange>,
    pub revision: u64,
    pub exchange_count: usize,
    pub summary: Option<Summary>,
    pub last: Option<LastExchange>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.lifetime.cancel();
    }
}

/// Holds only this conversation's lock. Dropping an unfinished turn discards it.
pub struct SessionTurn {
    target: Option<Uuid>,
    replace_answer: bool,
    pub(crate) summary: SummaryCache,
    history: OwnedMutexGuard<History>,
    cancellation: CancellationToken,
}

impl SessionManager {
    pub fn create(&self, owner: &str) -> Uuid {
        let id = Uuid::new_v4();
        self.restore(owner, id, History::default())
            .expect("new session id");
        id
    }

    pub(crate) fn restore(
        &self,
        owner: &str,
        id: Uuid,
        history: History,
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
            target: None,
            replace_answer: false,
            // A failed, cancelled or unconfirmed turn must not publish its summary.
            summary: SummaryCache::restore(history.summary.clone()),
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
        let pairs = &self.history.pairs;
        &pairs[..pairs.len() - usize::from(self.replace_answer)]
    }

    /// Keep the old answer intact until the replacement is acknowledged.
    pub(crate) fn prepare_retry(
        &mut self,
        displayed: Uuid,
        question: Option<&str>,
    ) -> Result<Uuid, &'static str> {
        let last = self.history.last.as_ref().ok_or("没有可重试的问题。")?;
        if last.run_id != displayed
            || question.is_some_and(|text| last.user != text)
            || (question.is_none() && !last.answered)
        {
            return Err("只能修改当前对话的最后一条回答。");
        }
        let id = last.id;
        self.target = Some(id);
        self.replace_answer = last.answered;
        if self
            .summary
            .snapshot()
            .is_some_and(|s| s.covered > self.history().len())
        {
            self.summary = SummaryCache::default();
        }
        Ok(id)
    }

    pub(crate) fn target(&self) -> Option<Uuid> {
        self.target
    }

    pub(crate) fn revision(&self) -> u64 {
        self.history.revision
    }

    pub(crate) fn exchange_count(&self) -> usize {
        self.history.exchange_count
    }

    pub(crate) fn position(&self) -> usize {
        self.exchange_count() - usize::from(self.target.is_some())
    }

    pub(crate) fn acknowledge(&mut self, revision: u64, last: LastExchange) {
        self.history.revision = revision;
        if self.target.is_none() {
            self.history.exchange_count += 1;
        }
        if !self.replace_answer || last.answered {
            self.history.last = Some(last);
        }
    }

    pub fn cancellation(&self) -> CancellationToken {
        self.cancellation.clone()
    }

    /// Returns false if cancellation won the race with the completed response.
    pub fn commit(mut self, user: String, assistant: String) -> bool {
        if self.cancellation.is_cancelled() {
            return false;
        }
        self.history.summary = self.summary.snapshot();
        if self.replace_answer {
            self.history.pairs.pop();
        }
        self.history.pairs.push(Exchange { user, assistant });
        true
    }
}
