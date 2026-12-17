//! Command-line options.

use crate::Error;

/// What the command line asks for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Options {
    /// `--smoke`: start, wait until the UI is usable, print a
    /// [`SmokeReport`](crate::startup::SmokeReport) and exit. CI uses it to
    /// check that an installed build runs and starts within NF-06.
    pub smoke: bool,
}

impl Options {
    /// Reads the arguments after the program name. An argument the app does
    /// not know is refused, so a mistyped flag never starts a normal session.
    pub fn parse<I, S>(args: I) -> Result<Self, Error>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut options = Self::default();
        for arg in args {
            match arg.as_ref() {
                "--smoke" => options.smoke = true,
                other => return Err(Error::UnknownArgument(other.to_owned())),
            }
        }
        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_arguments_is_a_normal_start() {
        assert_eq!(
            Options::parse(Vec::<String>::new()).unwrap(),
            Options::default()
        );
    }

    #[test]
    fn smoke_flag() {
        assert!(Options::parse(["--smoke"]).unwrap().smoke);
    }

    #[test]
    fn unknown_argument_is_refused() {
        let err = Options::parse(["--smok"]).unwrap_err();
        assert!(matches!(err, Error::UnknownArgument(ref a) if a == "--smok"));
        assert!(err.to_string().contains("--smok"));
    }
}
