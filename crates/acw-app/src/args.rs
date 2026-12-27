//! Command-line options.

use crate::Error;

/// The argument that makes the app carry messages instead of opening its
/// window ([`Options::mcp`]).
pub const MCP: &str = "--mcp";

/// What the command line asks for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Options {
    /// `--smoke`: start, wait until the UI is usable, print a
    /// [`SmokeReport`](crate::startup::SmokeReport) and exit. CI uses it to
    /// check that an installed build runs and starts within NF-06.
    pub smoke: bool,
    /// `--check-geometry`: start the geometry worker on the bundled Python,
    /// wait until its kernel has loaded, print a
    /// [`CheckReport`](crate::geometry::CheckReport) and exit. No window
    /// opens. CI runs it on every installed package (ACW-71).
    pub check_geometry: bool,
    /// `--mcp`: carry MCP messages between standard input and output and the
    /// app's window, for a program such as Claude Code that starts this
    /// ([`crate::bridge`], F-310). No window opens.
    pub mcp: bool,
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
                "--check-geometry" => options.check_geometry = true,
                MCP => options.mcp = true,
                other => return Err(Error::UnknownArgument(other.to_owned())),
            }
        }
        if [options.smoke, options.check_geometry, options.mcp]
            .into_iter()
            .filter(|on| *on)
            .count()
            > 1
        {
            return Err(Error::ConflictingArguments);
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
    fn check_geometry_flag() {
        let options = Options::parse(["--check-geometry"]).unwrap();
        assert!(options.check_geometry && !options.smoke);
    }

    #[test]
    fn no_two_flags_mix() {
        for two in [
            ["--smoke", "--check-geometry"],
            ["--mcp", "--smoke"],
            ["--check-geometry", "--mcp"],
        ] {
            let err = Options::parse(two).unwrap_err();
            assert!(matches!(err, Error::ConflictingArguments), "{two:?}");
        }
        assert!(Options::parse(["--mcp"]).unwrap().mcp);
    }

    #[test]
    fn unknown_argument_is_refused() {
        let err = Options::parse(["--smok"]).unwrap_err();
        assert!(matches!(err, Error::UnknownArgument(ref a) if a == "--smok"));
        assert!(err.to_string().contains("--smok"));
    }
}
