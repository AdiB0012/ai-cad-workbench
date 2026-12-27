//! Where shipped values were published, and the checks every data file
//! that cites its sources keeps.
//!
//! Printer profiles, materials and fit tables ship as TOML files whose
//! groups of values each name, in `cite`, keys into the file's `sources`.
//! A source gives a title, an https address and the day the values were
//! last compared with it (owner decision on ACW-60, and on ACW-55 and
//! ACW-54 for materials and fit tables). [`check_citations`] refuses a file
//! whose values cite nothing, cite a source it does not list, or list a
//! source nothing cites.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// Where values were published.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub title: String,
    /// Where it can be had. Empty for a file the user has and no address is
    /// known of, which a component of their own may cite (F-403).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// The day the values were last compared with the source, as
    /// `YYYY-MM-DD`.
    pub checked: String,
}

/// The titles of the sources a group of values cites, for the user who asks
/// where a value comes from (F-208).
pub fn titles(sources: &BTreeMap<String, Source>, cite: &[String]) -> Vec<String> {
    cite.iter()
        .filter_map(|key| sources.get(key))
        .map(|source| source.title.clone())
        .collect()
}

/// Check a file's sources against the groups that cite them:
///
/// - every source's key is lowercase words joined by hyphens, and every
///   source has a title, an `https://` address and the day it was checked;
/// - every group cites at least one source, each once, and every source
///   it cites is listed;
/// - every listed source is cited by some group.
///
/// `citations` pairs each group's name, as an error should name it, with
/// the keys it cites. The error is a message for the caller's own error
/// type, which names the file.
pub fn check_citations(
    sources: &BTreeMap<String, Source>,
    citations: &[(String, &[String])],
) -> Result<(), String> {
    if let Some((key, _)) = sources.iter().find(|(_, s)| s.url.is_empty()) {
        return Err(format!("source {key:?} needs an https:// address"));
    }
    check_listed(sources, citations)
}

/// [`check_citations`] for a component of the user's, whose source may be a
/// file without an address.
pub fn check_listed(
    sources: &BTreeMap<String, Source>,
    citations: &[(String, &[String])],
) -> Result<(), String> {
    for (key, s) in sources {
        if !is_word_list(key, '-') {
            return Err(format!(
                "source key {key:?} must be lowercase words joined by hyphens"
            ));
        }
        if s.title.trim().is_empty() {
            return Err(format!("source {key:?} has no title"));
        }
        if !s.url.is_empty() && (!s.url.starts_with("https://") || s.url.len() <= "https://".len())
        {
            return Err(format!("source {key:?} needs an https:// address"));
        }
        if !is_date(&s.checked) {
            return Err(format!(
                "source {key:?} needs the day it was checked as YYYY-MM-DD, not {:?}",
                s.checked
            ));
        }
    }
    let mut cited = BTreeSet::new();
    for (group, cite) in citations {
        if cite.is_empty() {
            return Err(format!("{group} cites no source"));
        }
        for (i, key) in cite.iter().enumerate() {
            if cite[..i].contains(key) {
                return Err(format!("{group} cites {key:?} twice"));
            }
            if !sources.contains_key(key) {
                return Err(format!(
                    "{group} cites {key:?}, which sources does not list"
                ));
            }
            cited.insert(key.as_str());
        }
    }
    if let Some(unused) = sources.keys().find(|k| !cited.contains(k.as_str())) {
        return Err(format!("source {unused:?} is listed but nothing cites it"));
    }
    Ok(())
}

/// Lowercase ASCII words of letters and digits, joined by `sep`: the form
/// of every id in the shipped data, such as `bambu-lab-p1s` or `pa-cf`
/// with `-`, and `textured_pei` with `_`.
pub fn is_word_list(s: &str, sep: char) -> bool {
    !s.is_empty()
        && s.split(sep).all(|word| {
            !word.is_empty()
                && word
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

/// A day of the Gregorian calendar written as `YYYY-MM-DD`. Whether the
/// day lies in the past is not checked: rules code reads no clock
/// (.claude/rules/rust.md).
pub fn is_date(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    let [year, month, day] = parts.as_slice() else {
        return false;
    };
    let digits = |p: &str, n: usize| p.len() == n && p.chars().all(|c| c.is_ascii_digit());
    if !(digits(year, 4) && digits(month, 2) && digits(day, 2)) {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        year.parse::<u32>(),
        month.parse::<u32>(),
        day.parse::<u32>(),
    ) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(url: &str) -> Source {
        Source {
            title: "Datasheet".into(),
            url: url.into(),
            checked: "2026-12-21".into(),
        }
    }

    fn sources() -> BTreeMap<String, Source> {
        BTreeMap::from([
            (
                "tds".to_string(),
                source("https://wiki.bambulab.com/tds.pdf"),
            ),
            (
                "guide".to_string(),
                source("https://help.prusa3d.com/guide"),
            ),
        ])
    }

    fn keys(list: &[&str]) -> Vec<String> {
        list.iter().map(|k| k.to_string()).collect()
    }

    #[test]
    fn citations_that_use_every_listed_source_pass() {
        let tds = keys(&["tds"]);
        let both = keys(&["tds", "guide"]);
        let citations = [
            ("density".to_string(), &tds[..]),
            ("strength".into(), &both[..]),
        ];
        assert_eq!(check_citations(&sources(), &citations), Ok(()));
    }

    #[test]
    fn a_group_must_cite_a_listed_source() {
        let none: Vec<String> = Vec::new();
        let both = keys(&["tds", "guide"]);
        let citations = [
            ("density".to_string(), &none[..]),
            ("strength".into(), &both[..]),
        ];
        assert_eq!(
            check_citations(&sources(), &citations),
            Err("density cites no source".into())
        );

        let twice = keys(&["tds", "guide", "tds"]);
        let citations = [("strength".to_string(), &twice[..])];
        assert_eq!(
            check_citations(&sources(), &citations),
            Err("strength cites \"tds\" twice".into())
        );

        let forum = keys(&["tds", "guide", "forum"]);
        let citations = [("strength".to_string(), &forum[..])];
        assert_eq!(
            check_citations(&sources(), &citations),
            Err("strength cites \"forum\", which sources does not list".into())
        );
    }

    #[test]
    fn every_listed_source_must_be_cited() {
        let tds = keys(&["tds"]);
        let citations = [("density".to_string(), &tds[..])];
        assert_eq!(
            check_citations(&sources(), &citations),
            Err("source \"guide\" is listed but nothing cites it".into())
        );
    }

    #[test]
    fn a_source_has_a_title_an_https_address_and_a_day() {
        let both = keys(&["tds", "guide"]);
        let citations = [("density".to_string(), &both[..])];

        for url in ["http://wiki.bambulab.com", "https://", "wiki.bambulab.com"] {
            let mut s = sources();
            s.get_mut("tds").unwrap().url = url.into();
            let err = check_citations(&s, &citations).unwrap_err();
            assert!(err.contains("https://"), "{url:?}: {err}");
        }

        for bad in ["", "TDS", "tds sheet", "tds_v3"] {
            let mut s = sources();
            let tds = s.remove("tds").unwrap();
            s.insert(bad.into(), tds);
            let cited = keys(&[bad, "guide"]);
            let citations = [("density".to_string(), &cited[..])];
            let err = check_citations(&s, &citations).unwrap_err();
            assert!(err.contains("lowercase words"), "{bad:?}: {err}");
        }

        let mut s = sources();
        s.get_mut("tds").unwrap().title = " ".into();
        assert_eq!(
            check_citations(&s, &citations),
            Err("source \"tds\" has no title".into())
        );

        for bad in [
            "21.12.2026",
            "2026-13-01",
            "2026-12-00",
            "2026-1-21",
            "2026-12-21x",
            "",
        ] {
            let mut s = sources();
            s.get_mut("tds").unwrap().checked = bad.into();
            let err = check_citations(&s, &citations).unwrap_err();
            assert!(err.contains("YYYY-MM-DD"), "{bad:?}: {err}");
        }
    }

    #[test]
    fn dates() {
        assert!(is_date("2026-12-19"));
        assert!(is_date("2026-01-31"));
        assert!(is_date("2028-02-29"), "a leap year");
        assert!(is_date("2000-02-29"), "a leap year by the 400-year rule");
        assert!(!is_date("2026-02-29"));
        assert!(
            !is_date("2100-02-29"),
            "not a leap year by the 100-year rule"
        );
        assert!(!is_date("2026-02-31"));
        assert!(!is_date("2026-04-31"));
        assert!(!is_date("2026-12-32"));
        assert!(!is_date("2026-12"));
        assert!(!is_date("2026-12-19-1"));
        assert!(!is_date("+026-12-19"));
    }

    #[test]
    fn word_lists() {
        assert!(is_word_list("bambu-lab-p1s", '-'));
        assert!(is_word_list("pa-cf", '-'));
        assert!(is_word_list("cool_supertack", '_'));
        assert!(!is_word_list("cool-supertack", '_'));
        for bad in ["", "PLA", "pa_cf", "pa--cf", "-pla", "pla-", "pla basic"] {
            assert!(!is_word_list(bad, '-'), "{bad:?}");
        }
    }
}
