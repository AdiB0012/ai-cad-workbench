//! What the gate keeps of the worker's answers to questions that go to it
//! several at a time, such as the pairs of placed parts (F-112).

use std::collections::BTreeSet;

use super::checks::Failed;
use crate::error::ToolError;

/// The answers, each under the key of its question.
pub(super) struct Answers<T> {
    kept: acw_checks::Kept<Failed, T>,
    /// Questions that came to nothing together. Each is asked alone, so that
    /// the one that stops the worker takes no other with it.
    alone: BTreeSet<String>,
    /// How many answers stay at least: a few times the questions there are,
    /// so that an undo finds those of the model as it was.
    room: usize,
}

impl<T> Default for Answers<T> {
    fn default() -> Self {
        Self {
            kept: acw_checks::Kept::default(),
            alone: BTreeSet::new(),
            room: 0,
        }
    }
}

impl<T: Clone> Answers<T> {
    pub(super) fn get(&mut self, key: &str) -> Option<Result<T, Failed>> {
        self.kept.get(key)
    }

    pub(super) fn has(&self, key: &str) -> bool {
        self.kept.has(key)
    }

    /// Makes room for the answers to `asked` questions, and those before.
    pub(super) fn make_room(&mut self, asked: usize) {
        self.room = self.room.max(4 * asked);
    }

    /// The next questions of `open` to ask in one go, each once and `most` at
    /// most, by the key that `key` gives them.
    pub(super) fn batch<Q: Clone>(
        &self,
        open: &[Q],
        key: impl Fn(&Q) -> &str,
        most: usize,
    ) -> Vec<Q> {
        let Some(first) = open.first() else {
            return Vec::new();
        };
        if self.alone.contains(key(first)) {
            return vec![first.clone()];
        }
        let mut batch: Vec<Q> = Vec::new();
        for asked in open {
            if batch.len() == most {
                break;
            }
            if !self.alone.contains(key(asked)) && !batch.iter().any(|b| key(b) == key(asked)) {
                batch.push(asked.clone());
            }
        }
        batch
    }

    /// Keeps the worker's answers to the questions `keys`. What failed for
    /// one question is kept as its answer; with `keep_trouble`, also when it
    /// is the worker's trouble and not the question's. What failed for
    /// several says nothing about any one of them.
    pub(super) fn keep(
        &mut self,
        keys: &[String],
        answers: Result<Vec<T>, ToolError>,
        keep_trouble: bool,
    ) -> Result<(), ToolError> {
        match answers {
            Ok(answers) => {
                for (key, answer) in keys.iter().zip(answers) {
                    self.alone.remove(key);
                    self.kept.put(key.clone(), Ok(answer), self.room);
                }
                Ok(())
            }
            Err(err) => {
                if let [key] = keys {
                    let failed = Failed::of(err.clone());
                    if failed.lasting || keep_trouble {
                        self.alone.remove(key);
                        self.kept.put(key.clone(), Err(failed), self.room);
                    }
                } else {
                    self.alone.extend(keys.iter().cloned());
                }
                Err(err)
            }
        }
    }
}
