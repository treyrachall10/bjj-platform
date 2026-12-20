//! SQLx implementation of the Unit of Work.

use std::sync::Arc;

use async_trait::async_trait;
use bjj_uow::{RollbackCause, Transaction, TransactionBackend, UnitOfWork, UowError};
use sqlx::{PgConnection, Postgres};
use tracing::Instrument;

use crate::{
    database::{Database, DatabaseUnavailable},
    telemetry::{FailureReason, Instruments},
};

/// Starts PostgreSQL transactions on the pool. Joining an existing transaction is handled by
/// [`UnitOfWork::begin`] and never reaches this type.
#[derive(Clone, Debug)]
pub struct PostgresUnitOfWork {
    database: Database,
}

impl PostgresUnitOfWork {
    pub fn new(database: Database) -> Self {
        Self { database }
    }
}

#[async_trait]
impl UnitOfWork for PostgresUnitOfWork {
    async fn begin_root(&self) -> Result<Transaction<'static>, UowError> {
        let instruments = self.database.instruments();
        match instruments
            .observe("begin", self.database.pool().begin())
            .await
        {
            Ok(tx) => Ok(Transaction::from_backend(Box::new(PgBackend {
                tx,
                instruments: Arc::clone(instruments),
            }))),
            Err(error) => {
                instruments.transaction_failed(FailureReason::Begin);
                Err(UowError::Begin(Box::new(DatabaseUnavailable::from_sqlx(
                    &error,
                ))))
            }
        }
    }
}

/// Gives a repository implementation the connection of the transaction it was handed.
///
/// Returns [`UowError::ForeignContext`] if the context was not started by
/// [`PostgresUnitOfWork`] (a wiring bug).
pub fn connection<'t>(tx: &'t mut Transaction<'_>) -> Result<&'t mut PgConnection, UowError> {
    tx.downcast_mut::<PgBackend>()
        .map(|backend| &mut *backend.tx)
        .ok_or(UowError::ForeignContext)
}

/// A started SQLx transaction. Dropping it without commit or rollback rolls back: SQLx queues a
/// `ROLLBACK` and flushes it before the connection is reused.
struct PgBackend {
    tx: sqlx::Transaction<'static, Postgres>,
    instruments: Arc<Instruments>,
}

#[async_trait]
impl TransactionBackend for PgBackend {
    async fn commit(self: Box<Self>) -> Result<(), UowError> {
        let PgBackend { tx, instruments } = *self;
        // Run in a spawned task: a request cancelled while COMMIT is in flight must not abort it
        // midway. The transaction either commits or rolls back as a whole.
        let task = tokio::spawn(
            async move {
                let result = instruments.observe("commit", tx.commit()).await;
                if result.is_err() {
                    instruments.transaction_failed(FailureReason::Commit);
                }
                result
            }
            .instrument(tracing::Span::current()),
        );
        match task.await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(UowError::Commit(Box::new(error))),
            Err(join_error) => Err(UowError::Commit(Box::new(join_error))),
        }
    }

    async fn rollback(self: Box<Self>, cause: RollbackCause) -> Result<(), UowError> {
        let PgBackend { tx, instruments } = *self;
        if cause == RollbackCause::ParticipantFailed {
            instruments.transaction_failed(FailureReason::RollbackOnly);
        }
        let task = tokio::spawn(
            async move {
                let result = instruments.observe("rollback", tx.rollback()).await;
                if result.is_err() {
                    instruments.transaction_failed(FailureReason::Rollback);
                }
                result
            }
            .instrument(tracing::Span::current()),
        );
        match task.await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(UowError::Rollback(Box::new(error))),
            Err(join_error) => Err(UowError::Rollback(Box::new(join_error))),
        }
    }
}
