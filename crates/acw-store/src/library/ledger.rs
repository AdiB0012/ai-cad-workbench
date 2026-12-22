//! The cost ledger in the library database (F-305): one row for each reply
//! a provider reported usage for, with its cost when the model's price was
//! known. The app adds up the month of each provider, for its budget, and
//! the whole of each project. A project is known by its folder, so a
//! project that moves starts at zero on its new path.

use rusqlite::params;

use super::{Library, database};
use crate::error::Error;

/// One reply's tokens and cost.
#[derive(Debug, Clone, PartialEq)]
pub struct LedgerRow {
    /// When the reply ended, as RFC 3339 in UTC, such as
    /// `2026-12-22T13:28:43Z`.
    pub at: String,
    /// The adapter's name, such as `anthropic`.
    pub provider: String,
    /// The model's id, as the settings name it.
    pub model: String,
    /// The folder of the project the turn ran in.
    pub project: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// What the tokens cost in US dollars; `None` when the model's price
    /// was unknown.
    pub cost_usd: Option<f64>,
}

/// What some rows of the ledger add up to.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LedgerTotal {
    pub tokens: u64,
    /// What the replies with a known price cost, in US dollars.
    pub cost_usd: f64,
    /// The tokens of the replies without a known price.
    pub unpriced_tokens: u64,
}

/// The most tokens a row holds: far more than any reply has, and few
/// enough that a sum of rows never overflows SQLite's 63 bits, whatever a
/// provider reports.
const MAX_TOKENS: u64 = 1 << 40;

fn whole(value: u64) -> i64 {
    i64::try_from(value.min(MAX_TOKENS)).unwrap_or(0)
}

fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

/// The month before which every row of `month` lies: `2026-12` gives
/// `2026-13`, which sorts after every day of December and before January.
fn after(month: &str) -> Option<String> {
    let (year, number) = month.split_once('-')?;
    if year.len() != 4 || number.len() != 2 {
        return None;
    }
    let number: u32 = number.parse().ok()?;
    (1..=12)
        .contains(&number)
        .then(|| format!("{year}-{:02}", number + 1))
}

impl Library {
    /// Adds a reply to the ledger.
    pub fn add_ledger_row(&self, row: &LedgerRow) -> Result<(), Error> {
        self.conn
            .execute(
                "INSERT INTO ledger
                    (at, provider, model, project, input_tokens, output_tokens, cost_usd)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    row.at,
                    row.provider,
                    row.model,
                    row.project,
                    whole(row.input_tokens),
                    whole(row.output_tokens),
                    row.cost_usd,
                ],
            )
            .map(|_| ())
            .map_err(database(&self.path))
    }

    /// What each provider's replies in `month`, such as `2026-12` in UTC,
    /// add up to, by provider.
    pub fn ledger_month(&self, month: &str) -> Result<Vec<(String, LedgerTotal)>, Error> {
        let Some(after) = after(month) else {
            return Ok(Vec::new());
        };
        let mut statement = self
            .conn
            .prepare(
                "SELECT provider,
                        SUM(input_tokens + output_tokens),
                        TOTAL(cost_usd),
                        SUM(CASE WHEN cost_usd IS NULL THEN input_tokens + output_tokens ELSE 0 END)
                 FROM ledger
                 WHERE at >= ?1 AND at < ?2
                 GROUP BY provider
                 ORDER BY provider",
            )
            .map_err(database(&self.path))?;
        let rows = statement
            .query_map(params![month, after], |row| {
                Ok((
                    row.get(0)?,
                    LedgerTotal {
                        tokens: unsigned(row.get(1)?),
                        cost_usd: row.get(2)?,
                        unpriced_tokens: unsigned(row.get(3)?),
                    },
                ))
            })
            .map_err(database(&self.path))?;
        rows.collect::<Result<_, _>>().map_err(database(&self.path))
    }

    /// What every reply in the project in `project` adds up to.
    pub fn ledger_project(&self, project: &str) -> Result<LedgerTotal, Error> {
        self.conn
            .query_row(
                "SELECT COALESCE(SUM(input_tokens + output_tokens), 0),
                        TOTAL(cost_usd),
                        COALESCE(SUM(CASE WHEN cost_usd IS NULL
                                          THEN input_tokens + output_tokens ELSE 0 END), 0)
                 FROM ledger
                 WHERE project = ?1",
                params![project],
                |row| {
                    Ok(LedgerTotal {
                        tokens: unsigned(row.get(0)?),
                        cost_usd: row.get(1)?,
                        unpriced_tokens: unsigned(row.get(2)?),
                    })
                },
            )
            .map_err(database(&self.path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(at: &str, provider: &str, project: &str, tokens: u64, cost: Option<f64>) -> LedgerRow {
        LedgerRow {
            at: at.into(),
            provider: provider.into(),
            model: "a-model".into(),
            project: project.into(),
            input_tokens: tokens,
            output_tokens: 10,
            cost_usd: cost,
        }
    }

    #[test]
    fn a_month_adds_up_each_provider_s_replies() {
        let library = Library::in_memory().unwrap();
        for entry in [
            row("2026-11-30T23:59:59Z", "anthropic", "/a", 1_000, Some(1.0)),
            row("2026-12-01T00:00:00Z", "anthropic", "/a", 100, Some(0.25)),
            row("2026-12-31T23:59:59Z", "anthropic", "/b", 200, Some(0.5)),
            row("2026-12-15T12:00:00Z", "openai_compatible", "/a", 300, None),
            row("2027-01-01T00:00:00Z", "anthropic", "/a", 1_000, Some(1.0)),
        ] {
            library.add_ledger_row(&entry).unwrap();
        }
        assert_eq!(
            library.ledger_month("2026-12").unwrap(),
            vec![
                (
                    "anthropic".to_owned(),
                    LedgerTotal {
                        tokens: 320,
                        cost_usd: 0.75,
                        unpriced_tokens: 0,
                    }
                ),
                (
                    "openai_compatible".to_owned(),
                    LedgerTotal {
                        tokens: 310,
                        cost_usd: 0.0,
                        unpriced_tokens: 310,
                    }
                ),
            ]
        );
        assert!(library.ledger_month("2026-10").unwrap().is_empty());
        assert!(library.ledger_month("not a month").unwrap().is_empty());
    }

    #[test]
    fn a_project_adds_up_all_its_months_and_providers() {
        let library = Library::in_memory().unwrap();
        for entry in [
            row("2026-11-30T10:00:00Z", "anthropic", "/a", 90, Some(0.5)),
            row("2026-12-01T10:00:00Z", "openai_compatible", "/a", 90, None),
            row("2026-12-02T10:00:00Z", "anthropic", "/b", 90, Some(9.0)),
        ] {
            library.add_ledger_row(&entry).unwrap();
        }
        assert_eq!(
            library.ledger_project("/a").unwrap(),
            LedgerTotal {
                tokens: 200,
                cost_usd: 0.5,
                unpriced_tokens: 100,
            }
        );
        assert_eq!(
            library.ledger_project("/new").unwrap(),
            LedgerTotal::default()
        );
    }

    #[test]
    fn a_month_s_end_sorts_before_the_next_month() {
        assert_eq!(after("2026-12").as_deref(), Some("2026-13"));
        assert_eq!(after("2026-01").as_deref(), Some("2026-02"));
        assert_eq!(after("2026-13"), None);
        assert_eq!(after("2026-1"), None);
        assert!("2026-12-31T23:59:59Z" < "2026-13" && "2027-01-01T00:00:00Z" > "2026-13");
    }
}
