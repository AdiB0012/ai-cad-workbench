//! Schema versions and migrations (NF-22).
//!
//! Every project file carries `schema_version`. When the app opens a file
//! with an older version, it backs the project up and runs ordered steps,
//! each from one version to the next. A file from a newer app is refused,
//! never guessed at. Version 1 is the first, so no steps exist yet; the
//! mechanism is here so the first format change only adds a step.

use std::path::Path;

use crate::error::Error;

/// The schema version this app writes, for every project file.
pub const SCHEMA_VERSION: u32 = 1;

/// One step: it turns a file of version `from` into version `from + 1`.
pub struct Step {
    pub from: u32,
    pub run: fn(toml::Table) -> Result<toml::Table, String>,
}

/// The steps for TOML project files. Empty while version 1 is the only one.
pub const TOML_STEPS: &[Step] = &[];

/// The `schema_version` of a parsed file.
pub fn version_of(path: &Path, table: &toml::Table) -> Result<u32, Error> {
    match table.get("schema_version") {
        Some(toml::Value::Integer(v)) => u32::try_from(*v).map_err(|_| Error::Invalid {
            path: path.to_path_buf(),
            message: format!("schema_version {v} is out of range"),
        }),
        Some(_) => Err(Error::Invalid {
            path: path.to_path_buf(),
            message: "schema_version must be a whole number".into(),
        }),
        None => Err(Error::Invalid {
            path: path.to_path_buf(),
            message: "schema_version is missing".into(),
        }),
    }
}

/// Bring `table` from its version to `target` with `steps`, in order.
/// Returns the table and whether anything ran, so the caller knows to back
/// the project up first.
pub fn migrate(
    path: &Path,
    table: toml::Table,
    target: u32,
    steps: &[Step],
) -> Result<(toml::Table, bool), Error> {
    let found = version_of(path, &table)?;
    if found > target {
        return Err(Error::UnsupportedVersion {
            path: path.to_path_buf(),
            found,
            supported: target,
        });
    }
    let mut table = table;
    let mut version = found;
    while version < target {
        let step = steps
            .iter()
            .find(|s| s.from == version)
            .ok_or(Error::UnsupportedVersion {
                path: path.to_path_buf(),
                found,
                supported: target,
            })?;
        table = (step.run)(table).map_err(|message| Error::Invalid {
            path: path.to_path_buf(),
            message: format!("migrating from schema version {version}: {message}"),
        })?;
        version += 1;
        table.insert(
            "schema_version".into(),
            toml::Value::Integer(i64::from(version)),
        );
    }
    Ok((table, found < target))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(text: &str) -> toml::Table {
        text.parse().unwrap()
    }

    fn rename_title(mut t: toml::Table) -> Result<toml::Table, String> {
        let title = t.remove("title").ok_or("no title")?;
        t.insert("name".into(), title);
        Ok(t)
    }

    fn add_units(mut t: toml::Table) -> Result<toml::Table, String> {
        t.insert("units".into(), toml::Value::String("mm".into()));
        Ok(t)
    }

    const STEPS: &[Step] = &[
        Step {
            from: 1,
            run: rename_title,
        },
        Step {
            from: 2,
            run: add_units,
        },
    ];

    #[test]
    fn steps_run_in_order_and_set_the_version() {
        let p = Path::new("project.toml");
        let (t, ran) = migrate(p, table("schema_version = 1\ntitle = \"car\""), 3, STEPS).unwrap();
        assert!(ran);
        assert_eq!(
            t.get("schema_version").and_then(|v| v.as_integer()),
            Some(3)
        );
        assert_eq!(t.get("name").and_then(|v| v.as_str()), Some("car"));
        assert_eq!(t.get("units").and_then(|v| v.as_str()), Some("mm"));
    }

    #[test]
    fn a_current_file_is_left_alone() {
        let p = Path::new("project.toml");
        let original = table("schema_version = 3\nname = \"car\"");
        let (t, ran) = migrate(p, original.clone(), 3, STEPS).unwrap();
        assert!(!ran);
        assert_eq!(t, original);
    }

    #[test]
    fn a_newer_or_unreachable_version_is_refused() {
        let p = Path::new("project.toml");
        let newer = migrate(p, table("schema_version = 9"), 3, STEPS);
        assert!(matches!(
            newer,
            Err(Error::UnsupportedVersion {
                found: 9,
                supported: 3,
                ..
            })
        ));
        let orphan = migrate(p, table("schema_version = 0"), 3, STEPS);
        assert!(matches!(
            orphan,
            Err(Error::UnsupportedVersion { found: 0, .. })
        ));
        assert!(matches!(
            migrate(p, table("name = \"x\""), 3, STEPS),
            Err(Error::Invalid { .. })
        ));
        assert!(matches!(
            migrate(p, table("schema_version = \"1\""), 3, STEPS),
            Err(Error::Invalid { .. })
        ));
        assert!(matches!(
            migrate(p, table("schema_version = -1"), 3, STEPS),
            Err(Error::Invalid { .. })
        ));
    }

    #[test]
    fn a_failing_step_names_the_file_and_the_version() {
        let p = Path::new("project.toml");
        let err = migrate(p, table("schema_version = 1"), 3, STEPS).unwrap_err();
        assert_eq!(
            err.to_string(),
            "project.toml: migrating from schema version 1: no title"
        );
    }
}
