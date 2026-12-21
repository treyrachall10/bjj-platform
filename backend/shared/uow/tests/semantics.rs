//! Owner/participant semantics, exercised through `Arc<dyn UnitOfWork>` with a fake backend and
//! a hand-written fake port, the way application tests will use them.

#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers are not `#[test]` fns

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use bjj_uow::{RollbackCause, Transaction, TransactionBackend, UnitOfWork, UowError};

type Log = Arc<Mutex<Vec<String>>>;

fn log_of(log: &Log) -> Vec<String> {
    log.lock().unwrap().clone()
}

struct FakeBackend {
    log: Log,
    finished: bool,
    fail_commit: bool,
}

#[async_trait]
impl TransactionBackend for FakeBackend {
    async fn commit(mut self: Box<Self>) -> Result<(), UowError> {
        self.finished = true;
        if self.fail_commit {
            return Err(UowError::Commit("boom".into()));
        }
        self.log.lock().unwrap().push("commit".into());
        Ok(())
    }

    async fn rollback(mut self: Box<Self>, cause: RollbackCause) -> Result<(), UowError> {
        self.finished = true;
        self.log.lock().unwrap().push(format!("rollback:{cause:?}"));
        Ok(())
    }
}

impl Drop for FakeBackend {
    fn drop(&mut self) {
        if !self.finished {
            self.log.lock().unwrap().push("drop-rollback".into());
        }
    }
}

struct OtherBackend;

#[async_trait]
impl TransactionBackend for OtherBackend {
    async fn commit(self: Box<Self>) -> Result<(), UowError> {
        Ok(())
    }
    async fn rollback(self: Box<Self>, _cause: RollbackCause) -> Result<(), UowError> {
        Ok(())
    }
}

struct FakeUow {
    log: Log,
    fail_commit: bool,
}

#[async_trait]
impl UnitOfWork for FakeUow {
    async fn begin_root(&self) -> Result<Transaction<'static>, UowError> {
        Ok(Transaction::from_backend(Box::new(FakeBackend {
            log: self.log.clone(),
            finished: false,
            fail_commit: self.fail_commit,
        })))
    }
}

fn uow(fail_commit: bool) -> (Log, Arc<dyn UnitOfWork>) {
    let log = Log::default();
    let uow = Arc::new(FakeUow {
        log: log.clone(),
        fail_commit,
    });
    (log, uow)
}

// A port as the application layer declares it. M2+ ports use the same `#[async_trait]` shape.
#[async_trait]
trait Notes: Send + Sync {
    async fn add(&self, tx: &mut Transaction<'_>, note: &str) -> Result<(), UowError>;
}

struct FakeNotes(Log);

#[async_trait]
impl Notes for FakeNotes {
    async fn add(&self, tx: &mut Transaction<'_>, note: &str) -> Result<(), UowError> {
        tx.downcast_mut::<FakeBackend>()
            .ok_or(UowError::ForeignContext)?;
        self.0.lock().unwrap().push(format!("add:{note}"));
        Ok(())
    }
}

async fn use_case(
    uow: &dyn UnitOfWork,
    notes: &dyn Notes,
    ctx: Option<&mut Transaction<'_>>,
    note: &str,
    outcome: Result<(), &'static str>,
) -> Result<(), String> {
    let mut tx = uow.begin(ctx).await.map_err(|e| e.to_string())?;
    notes.add(&mut tx, note).await.map_err(|e| e.to_string())?;
    outcome.map_err(str::to_owned)?;
    tx.commit().await.map_err(|e| e.to_string())
}

#[tokio::test]
async fn owner_commit_commits() {
    let (log, uow) = uow(false);
    let notes = FakeNotes(log.clone());

    use_case(&*uow, &notes, None, "a", Ok(())).await.unwrap();

    assert_eq!(log_of(&log), ["add:a", "commit"]);
}

#[tokio::test]
async fn owner_error_return_rolls_back() {
    let (log, uow) = uow(false);
    let notes = FakeNotes(log.clone());

    let error = use_case(&*uow, &notes, None, "a", Err("nope"))
        .await
        .unwrap_err();

    assert_eq!(error, "nope");
    assert_eq!(log_of(&log), ["add:a", "drop-rollback"]);
}

#[tokio::test]
async fn owner_explicit_rollback_rolls_back() {
    let (log, uow) = uow(false);

    uow.begin(None).await.unwrap().rollback().await.unwrap();

    assert_eq!(log_of(&log), ["rollback:Requested"]);
}

#[tokio::test]
async fn owner_commit_failure_is_reported() {
    let (log, uow) = uow(true);

    let error = uow.begin(None).await.unwrap().commit().await.unwrap_err();

    assert!(matches!(error, UowError::Commit(_)));
    assert!(log_of(&log).is_empty());
}

#[tokio::test]
async fn participant_commit_does_not_commit_and_owner_does() {
    let (log, uow) = uow(false);
    let notes = FakeNotes(log.clone());

    let mut owner = uow.begin(None).await.unwrap();
    use_case(&*uow, &notes, Some(&mut owner), "inner", Ok(()))
        .await
        .unwrap();
    assert_eq!(log_of(&log), ["add:inner"]);
    owner.commit().await.unwrap();

    assert_eq!(log_of(&log), ["add:inner", "commit"]);
}

#[tokio::test]
async fn participant_failure_makes_the_owner_commit_roll_back_even_if_swallowed() {
    let (log, uow) = uow(false);
    let notes = FakeNotes(log.clone());

    let mut owner = uow.begin(None).await.unwrap();
    let swallowed = use_case(&*uow, &notes, Some(&mut owner), "inner", Err("nope")).await;
    assert!(swallowed.is_err());
    let error = owner.commit().await.unwrap_err();

    assert!(matches!(error, UowError::RollbackOnly));
    assert_eq!(log_of(&log), ["add:inner", "rollback:ParticipantFailed"]);
}

#[tokio::test]
async fn participant_explicit_rollback_dooms_the_owner() {
    let (log, uow) = uow(false);

    let mut owner = uow.begin(None).await.unwrap();
    uow.begin(Some(&mut owner))
        .await
        .unwrap()
        .rollback()
        .await
        .unwrap();
    assert!(
        log_of(&log).is_empty(),
        "a participant never touches the database"
    );

    assert!(matches!(
        owner.commit().await.unwrap_err(),
        UowError::RollbackOnly
    ));
    assert_eq!(log_of(&log), ["rollback:ParticipantFailed"]);
}

#[tokio::test]
async fn nested_participant_dropped_at_depth_two_dooms_the_root() {
    let (_log, uow) = uow(false);

    let mut owner = uow.begin(None).await.unwrap();
    {
        let mut first = uow.begin(Some(&mut owner)).await.unwrap();
        {
            let _second = uow.begin(Some(&mut first)).await.unwrap();
        }
        first.commit().await.unwrap();
    }

    assert!(matches!(
        owner.commit().await.unwrap_err(),
        UowError::RollbackOnly
    ));
}

#[tokio::test]
async fn joining_a_doomed_transaction_fails_fast() {
    let (_log, uow) = uow(false);

    let mut owner = uow.begin(None).await.unwrap();
    drop(uow.begin(Some(&mut owner)).await.unwrap());
    let error = uow.begin(Some(&mut owner)).await.err().unwrap();

    assert!(matches!(error, UowError::RollbackOnly));
}

#[tokio::test]
async fn owner_failing_after_a_successful_participant_rolls_everything_back() {
    let (log, uow) = uow(false);
    let notes = FakeNotes(log.clone());

    let mut owner = uow.begin(None).await.unwrap();
    use_case(&*uow, &notes, Some(&mut owner), "inner", Ok(()))
        .await
        .unwrap();
    drop(owner);

    assert_eq!(log_of(&log), ["add:inner", "drop-rollback"]);
}

#[tokio::test]
async fn participant_cancelled_mid_await_dooms_the_owner() {
    let (_log, uow) = uow(false);

    let mut owner = uow.begin(None).await.unwrap();
    let cancelled = tokio::time::timeout(Duration::from_millis(10), async {
        let _participant = uow.begin(Some(&mut owner)).await.unwrap();
        std::future::pending::<()>().await;
    })
    .await;
    assert!(cancelled.is_err());

    assert!(matches!(
        owner.commit().await.unwrap_err(),
        UowError::RollbackOnly
    ));
}

#[tokio::test]
async fn a_repository_given_a_foreign_context_reports_it() {
    let (log, uow) = uow(false);
    let notes = FakeNotes(log);
    assert!(uow.begin(None).await.is_ok());

    let mut foreign = Transaction::from_backend(Box::new(OtherBackend));
    let error = notes.add(&mut foreign, "x").await.unwrap_err();

    assert!(matches!(error, UowError::ForeignContext));
}

#[tokio::test]
async fn use_cases_are_send_so_axum_handlers_can_call_them() {
    let (log, uow) = uow(false);
    let notes: Arc<dyn Notes> = Arc::new(FakeNotes(log.clone()));

    tokio::spawn(async move { use_case(&*uow, &*notes, None, "a", Ok(())).await })
        .await
        .unwrap()
        .unwrap();

    assert_eq!(log_of(&log), ["add:a", "commit"]);
}

#[test]
fn only_begin_failures_count_as_unavailable() {
    assert!(UowError::Begin("x".into()).is_unavailable());
    assert!(!UowError::Commit("x".into()).is_unavailable());
    assert!(!UowError::RollbackOnly.is_unavailable());
}
