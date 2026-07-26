//! `Result<T>` / `Ok<T>` / `Error<T>` — type-safe result for runner operations.
//!
//! Ported from `com.openjiuwen.core.runner.base.{Result, Ok, Error}` (java
//! sealed interface `permits Ok, Error`). The java `Ok`/`Error` classes become
//! two rust structs implementing a common object-safe trait `Result<T>`.
//!
//! ## Why a trait + two structs (not an enum)
//!
//! The java `Result` is a sealed *interface* with two permit *classes*, so a
//! reference `Result<Foo>` can point at either an `Ok` or an `Error` instance
//! polymorphically. The rust mirror uses a trait + two structs so a
//! `Vec<Arc<dyn Result<String>>>` (the shape `ResourceMgr` returns from
//! batch operations) can hold a mix of `Ok`/`Error` results behind one type.
//! An enum would force every element to carry the same `Ok`/`Error` shape via
//! a single `Result` enum value — fine for single results, but the trait shape
//! matches the java "collection of result-objects" usage and lets callers
//! downcast when they need the concrete struct.
//!
//! The trait is object-safe: no `Self`-in-return, no generic methods.

use std::sync::Arc;

use crate::common::exception::BaseError;

/// Type-safe result for runner operations (java `Result<T>` sealed interface).
///
/// `Ok<T>` / `Error<T>` are the two implementations. Use `Arc<dyn Result<T>>`
/// when a collection must hold mixed ok/error results (mirrors java's
/// `List<Result<String>>`).
///
/// The trait is object-safe: only `&self` accessors, no `Self`-in-return, no
/// generic methods. To extract an owned value, downcast the concrete struct
/// (`Arc::try_unwrap` then `Ok::into_inner`) or read by reference via
/// [`get_value`](Self::get_value); the former `into_value` helper is dropped
/// because a generic `where T: Clone` method would break object safety and
/// `BaseError` is not `Clone` anyway.
pub trait Result<T>: Send + Sync {
    /// `true` if this is a successful result (java `isOk`).
    fn is_ok(&self) -> bool;
    /// `true` if this is a failed result (java `isError`).
    fn is_error(&self) -> bool;
    /// The success value (java `getValue` — `None` on `Error`).
    fn get_value(&self) -> Option<&T>;
    /// The error (java `getError` — `None` on `Ok`).
    fn get_error(&self) -> Option<&BaseError>;
}

/// Successful operation result (java `Ok<T> implements Result<T>`).
#[derive(Debug)]
pub struct Ok<T> {
    value: T,
}

impl<T: Send + Sync> Ok<T> {
    pub fn new(value: T) -> Self {
        Self { value }
    }

    /// The success value by reference.
    pub fn value(&self) -> &T {
        &self.value
    }

    /// Consume into the inner value.
    pub fn into_inner(self) -> T {
        self.value
    }
}

impl<T: Send + Sync> Result<T> for Ok<T> {
    fn is_ok(&self) -> bool {
        true
    }
    fn is_error(&self) -> bool {
        false
    }
    fn get_value(&self) -> Option<&T> {
        Some(&self.value)
    }
    fn get_error(&self) -> Option<&BaseError> {
        None
    }
}

/// Failed operation result (java `Error<T> implements Result<T>`).
#[derive(Debug)]
pub struct Error<T> {
    error: BaseError,
    _marker: std::marker::PhantomData<T>,
}

impl<T: Send + Sync> Error<T> {
    pub fn new(error: BaseError) -> Self {
        Self {
            error,
            _marker: std::marker::PhantomData,
        }
    }

    /// The error by reference.
    pub fn error(&self) -> &BaseError {
        &self.error
    }
}

impl<T: Send + Sync> Result<T> for Error<T> {
    fn is_ok(&self) -> bool {
        false
    }
    fn is_error(&self) -> bool {
        true
    }
    fn get_value(&self) -> Option<&T> {
        None
    }
    fn get_error(&self) -> Option<&BaseError> {
        Some(&self.error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::{StatusCode, build_error};

    #[test]
    fn ok_accessors() {
        let r = Ok::new(42);
        assert!(r.is_ok());
        assert!(!r.is_error());
        assert_eq!(r.get_value(), Some(&42));
        assert!(r.get_error().is_none());
    }

    #[test]
    fn error_accessors() {
        let r: Error<i32> = Error::new(build_error(StatusCode::RunnerError, "boom"));
        assert!(r.is_error());
        assert!(!r.is_ok());
        assert!(r.get_value().is_none());
        assert_eq!(r.get_error().unwrap().status(), StatusCode::RunnerError);
    }

    #[test]
    fn trait_object_collection_holds_mixed() {
        // `Vec<Arc<dyn Result<String>>>` is the ResourceMgr batch shape —
        // it can hold both Ok and Error behind one trait object.
        let results: Vec<Arc<dyn Result<String>>> = vec![
            Arc::new(Ok::new("a".to_string())),
            Arc::new(Error::new(build_error(StatusCode::RunnerError, "x"))),
            Arc::new(Ok::new("b".to_string())),
        ];
        let oks: Vec<&str> = results
            .iter()
            .filter_map(|r| r.get_value().map(|s| s.as_str()))
            .collect();
        assert_eq!(oks, vec!["a", "b"]);
    }

    #[test]
    fn ok_into_inner_extracts_value() {
        // Owned extraction goes through the concrete struct, not the trait.
        let concrete: Arc<Ok<String>> = Arc::new(Ok::new("v".to_string()));
        let owned = Arc::try_unwrap(concrete).expect("sole ref");
        assert_eq!(owned.into_inner(), "v");
    }
}

