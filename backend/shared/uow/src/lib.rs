//! Database-independent Unit of Work.
//!
//! Application code (and, later, contracts crates) names only the types in this crate; it never
//! sees a database type. A [`Transaction`] is an opaque context. Infrastructure crates such as
//! `bjj-postgres` supply the [`TransactionBackend`] inside it and get the real connection back
//! through [`Transaction::downcast_mut`].
//!
//! # Using a transaction in a use case
//!
//! The shape is the same whether the use case starts the transaction or joins the caller's:
//!
//! ```no_run
//! use bjj_uow::{Transaction, UnitOfWork, UowError};
//!
//! async fn use_case(
//!     uow: &dyn UnitOfWork,
//!     ctx: Option<&mut Transaction<'_>>, // None for a top-level use case
//! ) -> Result<(), UowError> {
//!     let mut tx = uow.begin(ctx).await?;
//!     // ... call repositories with `&mut tx`; any `?` return drops `tx` ...
//!     # let _ = &mut tx;
//!     tx.commit().await // owner: real COMMIT. participant: "my part succeeded".
//! }
//! ```
//!
//! # Rules this crate enforces
//!
//! - **Reuse.** [`UnitOfWork::begin`] with a parent joins the parent's single transaction at any
//!   nesting depth. Implementations only provide [`UnitOfWork::begin_root`], so the reuse rule is
//!   written once and cannot be forgotten.
//! - **Only the owner commits or rolls back.** A participant's `commit` records success and does
//!   nothing else.
//! - **Participants propagate failure.** A participant dropped, or rolled back, without
//!   committing marks the transaction rollback-only: the owner's `commit` then rolls back and
//!   returns [`UowError::RollbackOnly`], even if a caller swallowed the participant's error. This
//!   also means a participant's *recoverable* error (such as NotFound) poisons the transaction;
//!   the owner cannot "try X, fall back to Y" (that would need savepoints, which are not used).
//!   [`UnitOfWork::begin`] with an already rollback-only parent fails fast.
//! - **Drop without commit rolls back.** That covers `?` early returns and cancelled futures. An
//!   owner that returns `Ok` without calling `commit` also rolls back silently, so every use case
//!   test must assert the committed state.
//! - **One statement at a time.** Using the transaction needs `&mut`, so two repository futures
//!   cannot run concurrently inside one transaction, which matches the PostgreSQL protocol.
//!
//! # When to pass a transaction
//!
//! Module-local transactions are the default: a use case calls `begin(None)`. A contracts method
//! takes `Option<&mut Transaction<'_>>` only when its callers need atomicity with their own
//! writes. Read-only repository methods need no transaction.

use std::any::Any;

use async_trait::async_trait;

/// Source of an infrastructure failure. Type-erased so no database type appears in this crate.
pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// Errors from starting, committing or rolling back a transaction.
#[derive(Debug, thiserror::Error)]
pub enum UowError {
    #[error("failed to begin transaction")]
    Begin(#[source] BoxError),
    #[error("failed to commit transaction")]
    Commit(#[source] BoxError),
    #[error("failed to roll back transaction")]
    Rollback(#[source] BoxError),
    /// A participant did not complete, so the whole transaction was (or must be) rolled back.
    #[error("transaction was rolled back because a participant did not complete")]
    RollbackOnly,
    /// The context holds a different backend than the repository expects: a wiring bug.
    #[error("transaction context belongs to a different backend")]
    ForeignContext,
    /// The transaction was already completed. Cannot happen through this API; reported instead of
    /// panicking.
    #[error("transaction already completed")]
    Completed,
}

impl UowError {
    /// Whether the database could not be reached, so presentation can answer 503 instead of 500.
    pub fn is_unavailable(&self) -> bool {
        matches!(self, Self::Begin(_))
    }
}

/// Why a backend is asked to roll back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RollbackCause {
    /// The owner asked for it.
    Requested,
    /// A participant did not complete, so the owner's commit became a rollback.
    ParticipantFailed,
}

/// The database side of a transaction. Implemented by infrastructure crates and test fakes.
///
/// Dropping a backend without calling either method must roll the transaction back.
#[async_trait]
pub trait TransactionBackend: Any + Send {
    async fn commit(self: Box<Self>) -> Result<(), UowError>;
    async fn rollback(self: Box<Self>, cause: RollbackCause) -> Result<(), UowError>;
}

/// Starts transactions. Object safe: services hold an `Arc<dyn UnitOfWork>`.
#[async_trait]
pub trait UnitOfWork: Send + Sync {
    /// Starts a brand-new root transaction. Implementations provide only this; callers use
    /// [`UnitOfWork::begin`].
    async fn begin_root(&self) -> Result<Transaction<'static>, UowError>;

    /// Joins `parent` when given, otherwise starts a new transaction owned by the returned value.
    ///
    /// Joining performs no database call and fails with [`UowError::RollbackOnly`] if the
    /// parent's transaction is already doomed.
    async fn begin<'a>(
        &'a self,
        parent: Option<&'a mut Transaction<'_>>,
    ) -> Result<Transaction<'a>, UowError> {
        match parent {
            Some(parent) => Transaction::join(parent),
            None => self.begin_root().await,
        }
    }
}

enum State {
    Active(Box<dyn TransactionBackend>),
    Completed,
}

/// The single underlying transaction that owner and participants share.
struct Root {
    state: State,
    rollback_only: bool,
}

impl Root {
    fn take_backend(&mut self) -> Result<Box<dyn TransactionBackend>, UowError> {
        match std::mem::replace(&mut self.state, State::Completed) {
            State::Active(backend) => Ok(backend),
            State::Completed => Err(UowError::Completed),
        }
    }
}

enum Kind<'a> {
    Owner(Root),
    Participant { root: &'a mut Root, finished: bool },
}

/// An open transaction context, held by the use case that began it.
///
/// Dropping it without calling [`commit`](Self::commit) rolls back (owner) or dooms the
/// owner's transaction (participant).
#[must_use = "a transaction that is not committed is rolled back"]
pub struct Transaction<'a> {
    kind: Kind<'a>,
}

impl Transaction<'static> {
    /// Wraps a freshly started backend transaction. **Infrastructure only**: for
    /// [`UnitOfWork::begin_root`] implementations.
    pub fn from_backend(backend: Box<dyn TransactionBackend>) -> Self {
        Self {
            kind: Kind::Owner(Root {
                state: State::Active(backend),
                rollback_only: false,
            }),
        }
    }
}

impl<'a> Transaction<'a> {
    fn join<'p>(parent: &'p mut Transaction<'_>) -> Result<Transaction<'p>, UowError> {
        let root = parent.root_mut();
        if root.rollback_only {
            return Err(UowError::RollbackOnly);
        }
        Ok(Transaction {
            kind: Kind::Participant {
                root,
                finished: false,
            },
        })
    }

    fn root_mut(&mut self) -> &mut Root {
        match &mut self.kind {
            Kind::Owner(root) => root,
            Kind::Participant { root, .. } => root,
        }
    }

    /// Gives infrastructure code the backend it supplied, or `None` if the context holds a
    /// different backend type. **Infrastructure only**: repository implementations use this
    /// through their database crate; application code must not.
    pub fn downcast_mut<B: TransactionBackend>(&mut self) -> Option<&mut B> {
        match &mut self.root_mut().state {
            State::Active(backend) => {
                let backend: &mut dyn Any = &mut **backend;
                backend.downcast_mut::<B>()
            }
            State::Completed => None,
        }
    }

    /// Completes this scope successfully.
    ///
    /// Owner: commits, or rolls back and returns [`UowError::RollbackOnly`] if a participant did
    /// not complete. Participant: records success; the owner commits.
    pub async fn commit(mut self) -> Result<(), UowError> {
        match &mut self.kind {
            Kind::Participant { finished, .. } => {
                *finished = true;
                Ok(())
            }
            Kind::Owner(root) => {
                let backend = root.take_backend()?;
                if root.rollback_only {
                    // A failed rollback is recorded by the backend; the actionable error for the
                    // caller is that a participant did not complete.
                    let _ = backend.rollback(RollbackCause::ParticipantFailed).await;
                    Err(UowError::RollbackOnly)
                } else {
                    backend.commit().await
                }
            }
        }
    }

    /// Abandons this scope explicitly.
    ///
    /// Owner: rolls back. Participant: dooms the owner's transaction (it cannot roll back itself).
    pub async fn rollback(mut self) -> Result<(), UowError> {
        match &mut self.kind {
            Kind::Participant { root, finished } => {
                *finished = true;
                root.rollback_only = true;
                Ok(())
            }
            Kind::Owner(root) => {
                root.take_backend()?
                    .rollback(RollbackCause::Requested)
                    .await
            }
        }
    }
}

impl Drop for Transaction<'_> {
    fn drop(&mut self) {
        if let Kind::Participant {
            root,
            finished: false,
        } = &mut self.kind
        {
            root.rollback_only = true;
        }
    }
}
