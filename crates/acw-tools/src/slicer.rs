//! The outside program that opens a part's file for printing: the user's
//! slicer (F-509, spec section 4.8).
//!
//! The registry's tools never start a program themselves. The app gives
//! the command path the slicer the user picked
//! ([`CommandPath::with_slicer`](crate::CommandPath::with_slicer)), and
//! `open_in_slicer` hands it a file of the project's `exports/`. Without
//! one, as in a replay, a trial of a fix or a test, no program starts.

/// Opens a file of the project in the user's slicer.
pub trait SlicerOpener {
    /// Starts the slicer with `file`, a path from the project folder as an
    /// export's answer names it. Answers the slicer's name, or why it did
    /// not start, in English and without a path of the user's (NF-13).
    fn open(&self, file: &str) -> Result<String, String>;
}

/// No slicer: nothing is ever opened.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoSlicer;

impl SlicerOpener for NoSlicer {
    fn open(&self, _: &str) -> Result<String, String> {
        Err("no slicer is set up here".to_owned())
    }
}
