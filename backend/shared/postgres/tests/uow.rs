//! Unit of Work behaviour against a real PostgreSQL.

#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers are not `#[test]` fns

mod common;

use std::{future::Future, task::Poll, time::Duration};

use bjj_postgres::connection;
use bjj_uow::{UnitOfWork, UowError};
use common::{Fixture, Notes, database_url};
use sqlx::AssertSqlSafe;
use tokio::time::timeout;

macro_rules! fixture {
    ($max:expr) => {{
        let url = database_url().expect("BJJ_DATABASE_URL");
        Fixture::new(&url, $max).await
    }};
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn commit_persists() {
    let f = fixture!(5);
    let [schema] = f.schemas().await;
    let notes = Notes(&schema);

    let mut tx = f.uow.begin(None).await.unwrap();
    notes.add(&mut tx, "a").await.unwrap();
    assert_eq!(
        notes.count(&f.database).await,
        0,
        "uncommitted work is invisible"
    );
    tx.commit().await.unwrap();

    assert_eq!(notes.count(&f.database).await, 1);
    f.drop_schemas(&[schema]).await;
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn error_return_rolls_back() {
    let f = fixture!(5);
    let [schema] = f.schemas().await;
    let notes = Notes(&schema);

    async fn failing(f: &Fixture, notes: &Notes<'_>) -> Result<(), &'static str> {
        let mut tx = f.uow.begin(None).await.map_err(|_| "begin")?;
        notes.add(&mut tx, "a").await.map_err(|_| "add")?;
        Err("business rule violated")?;
        tx.commit().await.map_err(|_| "commit")
    }
    assert_eq!(failing(&f, &notes).await, Err("business rule violated"));

    assert_eq!(notes.count(&f.database).await, 0);
    f.drop_schemas(&[schema]).await;
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn explicit_owner_rollback_rolls_back() {
    let f = fixture!(5);
    let [schema] = f.schemas().await;
    let notes = Notes(&schema);

    let mut tx = f.uow.begin(None).await.unwrap();
    notes.add(&mut tx, "a").await.unwrap();
    tx.rollback().await.unwrap();

    assert_eq!(notes.count(&f.database).await, 0);
    f.drop_schemas(&[schema]).await;
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn participant_uses_the_owners_transaction_and_commits_nothing() {
    let f = fixture!(1); // one connection: a second transaction could not even start
    let [schema] = f.schemas().await;
    let notes = Notes(&schema);

    let mut owner = f.uow.begin(None).await.unwrap();
    notes.add(&mut owner, "owner").await.unwrap();
    {
        let mut participant = f.uow.begin(Some(&mut owner)).await.unwrap();
        notes.add(&mut participant, "participant").await.unwrap();
        participant.commit().await.unwrap();
    }
    // Both writes are visible inside the transaction and still invisible outside it.
    let inside: i64 = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT count(*) FROM {schema}.notes"
    )))
    .fetch_one(connection(&mut owner).unwrap())
    .await
    .unwrap();
    assert_eq!(inside, 2);
    owner.commit().await.unwrap();

    assert_eq!(notes.count(&f.database).await, 2);
    f.drop_schemas(&[schema]).await;
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn owner_failure_rolls_back_the_participants_writes() {
    let f = fixture!(5);
    let [schema] = f.schemas().await;
    let notes = Notes(&schema);

    let mut owner = f.uow.begin(None).await.unwrap();
    let mut participant = f.uow.begin(Some(&mut owner)).await.unwrap();
    notes.add(&mut participant, "participant").await.unwrap();
    participant.commit().await.unwrap();
    drop(owner);

    assert_eq!(notes.count(&f.database).await, 0);
    f.drop_schemas(&[schema]).await;
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn swallowed_participant_failure_still_rolls_back() {
    let f = fixture!(5);
    let [schema] = f.schemas().await;
    let notes = Notes(&schema);

    let mut owner = f.uow.begin(None).await.unwrap();
    notes.add(&mut owner, "owner").await.unwrap();
    {
        let mut participant = f.uow.begin(Some(&mut owner)).await.unwrap();
        notes.add(&mut participant, "participant").await.unwrap();
        // Returns without committing, as an error path would.
    }
    assert!(matches!(
        f.uow.begin(Some(&mut owner)).await.err().unwrap(),
        UowError::RollbackOnly
    ));
    let error = owner.commit().await.unwrap_err();

    assert!(matches!(error, UowError::RollbackOnly));
    assert_eq!(notes.count(&f.database).await, 0);
    f.drop_schemas(&[schema]).await;
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn two_modules_in_two_schemas_commit_atomically() {
    let f = fixture!(5);
    let [gym_schema, account_schema] = f.schemas().await;
    let (gym, account) = (Notes(&gym_schema), Notes(&account_schema));

    let mut owner = f.uow.begin(None).await.unwrap();
    gym.add(&mut owner, "gym").await.unwrap();
    {
        let mut participant = f.uow.begin(Some(&mut owner)).await.unwrap();
        account.add(&mut participant, "account").await.unwrap();
        participant.commit().await.unwrap();
    }
    owner.commit().await.unwrap();
    assert_eq!(
        (
            gym.count(&f.database).await,
            account.count(&f.database).await
        ),
        (1, 1)
    );

    let mut owner = f.uow.begin(None).await.unwrap();
    gym.add(&mut owner, "gym again").await.unwrap();
    {
        let mut participant = f.uow.begin(Some(&mut owner)).await.unwrap();
        account
            .add(&mut participant, "account again")
            .await
            .unwrap();
        participant.commit().await.unwrap();
    }
    drop(owner);
    assert_eq!(
        (
            gym.count(&f.database).await,
            account.count(&f.database).await
        ),
        (1, 1),
        "neither schema kept the rolled back write"
    );
    f.drop_schemas(&[gym_schema, account_schema]).await;
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn failed_commit_is_reported_and_nothing_persists() {
    let f = fixture!(5);
    let [schema] = f.schemas().await;
    let notes = Notes(&schema);

    let mut tx = f.uow.begin(None).await.unwrap();
    notes.add(&mut tx, "a").await.unwrap();
    notes.add_id(&mut tx, 1).await;
    notes.add_id(&mut tx, 1).await; // deferred unique constraint: fails at COMMIT
    let error = tx.commit().await.unwrap_err();

    assert!(matches!(error, UowError::Commit(_)));
    assert_eq!(notes.count(&f.database).await, 0);
    f.drop_schemas(&[schema]).await;
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn a_repository_given_a_foreign_context_reports_it() {
    let f = fixture!(1);
    let [schema] = f.schemas().await;

    let mut foreign = bjj_uow::Transaction::from_backend(Box::new(Foreign));
    let error = Notes(&schema).add(&mut foreign, "x").await.unwrap_err();

    assert!(matches!(error, UowError::ForeignContext));
    f.drop_schemas(&[schema]).await;

    struct Foreign;
    #[async_trait::async_trait]
    impl bjj_uow::TransactionBackend for Foreign {
        async fn commit(self: Box<Self>) -> Result<(), UowError> {
            Ok(())
        }
        async fn rollback(self: Box<Self>, _: bjj_uow::RollbackCause) -> Result<(), UowError> {
            Ok(())
        }
    }
}

// Cancellation: axum drops a handler future when the client disconnects. Each test uses a pool
// of one connection, so a leaked transaction or a poisoned connection would hang or fail the
// follow-up work.

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn owner_cancelled_mid_statement_leaves_nothing_and_the_pool_usable() {
    let f = fixture!(1);
    let [schema] = f.schemas().await;
    let notes = Notes(&schema);

    let cancelled = timeout(Duration::from_millis(200), async {
        let mut tx = f.uow.begin(None).await.unwrap();
        notes.add(&mut tx, "a").await.unwrap();
        sqlx::query("SELECT pg_sleep(1)")
            .execute(connection(&mut tx).unwrap())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    })
    .await;
    assert!(
        cancelled.is_err(),
        "the statement should have been cancelled"
    );
    // The server keeps running the abandoned statement until it ends, so the connection returns
    // to the pool (after the queued ROLLBACK) only then; the pool still recovers.

    f.database.ping().await.unwrap();
    assert_eq!(notes.count(&f.database).await, 0);
    let mut tx = f.uow.begin(None).await.unwrap();
    notes.add(&mut tx, "b").await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(notes.count(&f.database).await, 1);
    f.drop_schemas(&[schema]).await;
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn begin_cancelled_while_waiting_for_a_connection_leaves_the_pool_usable() {
    let f = fixture!(1);
    let held = f.database.pool().acquire().await.unwrap();

    let cancelled = timeout(Duration::from_millis(100), f.uow.begin(None)).await;
    assert!(cancelled.is_err());
    drop(held);

    f.uow.begin(None).await.unwrap().rollback().await.unwrap();
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn participant_cancelled_while_the_owner_continues_dooms_the_transaction() {
    let f = fixture!(1);
    let [schema] = f.schemas().await;
    let notes = Notes(&schema);

    let mut owner = f.uow.begin(None).await.unwrap();
    notes.add(&mut owner, "owner").await.unwrap();
    let cancelled = timeout(Duration::from_millis(100), async {
        let mut participant = f.uow.begin(Some(&mut owner)).await.unwrap();
        sqlx::query("SELECT pg_sleep(1)")
            .execute(connection(&mut participant).unwrap())
            .await
            .unwrap();
        participant.commit().await.unwrap();
    })
    .await;
    assert!(cancelled.is_err());

    let error = owner.commit().await.unwrap_err();
    assert!(matches!(error, UowError::RollbackOnly));
    assert_eq!(notes.count(&f.database).await, 0);
    f.drop_schemas(&[schema]).await;
}

#[cfg_attr(bjj_skip_db_tests, ignore = "BJJ_DATABASE_URL is not set")]
#[tokio::test]
async fn commit_in_flight_survives_the_caller_being_cancelled() {
    let f = fixture!(1);
    let [schema] = f.schemas().await;
    let notes = Notes(&schema);

    let mut tx = f.uow.begin(None).await.unwrap();
    notes.add(&mut tx, "a").await.unwrap();
    // Poll the commit once, so the COMMIT is under way, then drop it as a cancelled request is.
    // The spawned task is what guarantees the COMMIT is never abandoned half sent; that edge
    // cannot be forced deterministically, so this pins the observable outcome: committed in
    // full, connection reusable.
    let mut commit = Box::pin(tx.commit());
    std::future::poll_fn(|cx| {
        assert!(commit.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
    drop(commit);

    let mut count = 0;
    for _ in 0..50 {
        count = notes.count(&f.database).await;
        if count == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(count, 1, "the shielded COMMIT must still complete");
    f.drop_schemas(&[schema]).await;
}
