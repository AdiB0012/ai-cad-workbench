//! What a slice holds of the model and keeps from one look to the next
//! (NF-03).
//!
//! The window's slices are made again after every command. With 150 parts
//! they hold thousands of names and sizes, of which a command changes few. A
//! [`Shared`] part of a slice is made once and handed on: a copy costs
//! nothing, and neither does the look whether it changed.

use std::ops::Deref;
use std::sync::Arc;

use serde::{Serialize, Serializer};

#[derive(Debug, Default)]
pub struct Shared<T>(Arc<T>);

impl<T> From<T> for Shared<T> {
    fn from(value: T) -> Self {
        Self(Arc::new(value))
    }
}

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Deref for Shared<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl<'a, T> IntoIterator for &'a Shared<T>
where
    &'a T: IntoIterator,
{
    type Item = <&'a T as IntoIterator>::Item;
    type IntoIter = <&'a T as IntoIterator>::IntoIter;

    fn into_iter(self) -> Self::IntoIter {
        self.0.as_ref().into_iter()
    }
}

impl<T: PartialEq> PartialEq for Shared<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

/// The window gets the value itself.
impl<T: Serialize> Serialize for Shared<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shared_value_reads_and_compares_as_the_value_itself() {
        let one = Shared::from(vec![1, 2]);
        let same = Shared::from(vec![1, 2]);
        assert_eq!(one, one.clone());
        assert_eq!(one, same);
        assert_ne!(one, Shared::from(vec![1]));
        assert_eq!(serde_json::to_string(&one).unwrap(), "[1,2]");
        assert_eq!(one.len(), 2);
    }
}
