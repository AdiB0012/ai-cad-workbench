//! Presets that build on each other. Both slicers keep only what a preset
//! changes: the rest comes from the presets it names as its parents. The
//! parents apply in order, a later one over an earlier one, and the
//! preset's own settings win over all of them.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use super::Refusal;
use super::convert::Settings;

/// How many presets may build on each other in one line. The deepest line
/// OrcaSlicer 2.5 ships has under ten.
pub(crate) const MAX_DEPTH: usize = 64;

/// How many presets are searched for one text, which bounds how deep the
/// search goes.
const MAX_SEARCHED: usize = 256;

/// One preset as its file holds it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Preset {
    pub name: String,
    /// Names it had before, which a preset that builds on it may still use.
    pub renamed_from: Vec<String>,
    /// The presets it builds on, in the order they apply.
    pub parents: Vec<String>,
    /// Whether the slicer offers it. Others exist only to be built on.
    pub selectable: bool,
    /// Its own settings, as far as they read.
    pub settings: Settings,
    /// Why one of them does not read, which refuses the preset.
    pub wrong: Option<String>,
}

/// The presets of one vendor, or the user's own.
#[derive(Debug, Clone, Default)]
pub(super) struct Bundle {
    /// The vendor's id: the name of its file.
    pub id: String,
    /// The vendor's name, as the slicer shows it.
    pub vendor: String,
    /// The file that lists the presets.
    pub file: PathBuf,
    presets: Vec<Preset>,
    by_name: HashMap<String, usize>,
    by_old_name: HashMap<String, usize>,
}

impl Bundle {
    pub(super) fn new(id: String, vendor: String, presets: Vec<Preset>) -> Self {
        let mut by_name = HashMap::new();
        let mut by_old_name = HashMap::new();
        for (i, preset) in presets.iter().enumerate() {
            by_name.insert(preset.name.clone(), i);
            for old in &preset.renamed_from {
                by_old_name.insert(old.clone(), i);
            }
        }
        Self {
            id,
            vendor,
            file: PathBuf::new(),
            presets,
            by_name,
            by_old_name,
        }
    }

    /// The bundle, with the file that lists its presets.
    pub(super) fn listed_in(self, file: PathBuf) -> Self {
        Self { file, ..self }
    }

    pub(super) fn presets(&self) -> &[Preset] {
        &self.presets
    }

    /// The preset with this name, or the one that had it before.
    pub(super) fn find(&self, name: &str) -> Option<&Preset> {
        let i = self
            .by_name
            .get(name)
            .or_else(|| self.by_old_name.get(name))?;
        self.presets.get(*i)
    }
}

/// Works out presets' full settings, each one once. A preset is always
/// given with the bundle it is in, since vendors use the same names for
/// different presets, such as `fdm_machine_common`.
pub(super) struct Resolver<'a> {
    vendors: &'a [Bundle],
    /// The user's own presets, which may build on any vendor's.
    own: Option<&'a Bundle>,
    /// By the preset itself, since a user's preset may share its name with
    /// a vendor's.
    done: HashMap<*const Preset, Settings>,
}

impl<'a> Resolver<'a> {
    /// For the presets of `vendors`, and the user's `own` where they build
    /// on others.
    pub(super) fn new(vendors: &'a [Bundle], own: Option<&'a Bundle>) -> Self {
        Self {
            vendors,
            own,
            done: HashMap::new(),
        }
    }

    /// The preset `name` that one in `home` builds on, with the bundle it
    /// is in. A vendor's preset builds on that vendor's alone. A user's
    /// names its parent without the vendor, so every vendor is searched,
    /// then the user's own presets.
    pub(super) fn parent(&self, home: &'a Bundle, name: &str) -> Option<(&'a Preset, &'a Bundle)> {
        let within = |bundle: &'a Bundle| bundle.find(name).map(|preset| (preset, bundle));
        if self.own.is_some_and(|own| std::ptr::eq(own, home)) {
            self.vendors
                .iter()
                .find_map(within)
                .or_else(|| within(home))
        } else {
            within(home)
        }
    }

    /// The settings of a preset in `home`, its parents' included.
    pub(super) fn settings(
        &mut self,
        preset: &'a Preset,
        home: &'a Bundle,
    ) -> Result<Settings, Refusal> {
        self.resolve(preset, home, &mut Vec::new())
    }

    /// `line` holds the presets that build on this one. The
    /// first error ends the search, and what resolved is kept, so no
    /// preset is worked out twice.
    fn resolve(
        &mut self,
        preset: &'a Preset,
        home: &'a Bundle,
        line: &mut Vec<*const Preset>,
    ) -> Result<Settings, Refusal> {
        if let Some(detail) = &preset.wrong {
            return Err(Refusal::Unreadable {
                detail: detail.clone(),
            });
        }
        let own = preset.settings.clone();
        if preset.parents.is_empty() {
            return Ok(own);
        }
        if let Some(settings) = self.done.get(&std::ptr::from_ref(preset)) {
            return Ok(settings.clone());
        }
        if line.contains(&std::ptr::from_ref(preset)) || line.len() >= MAX_DEPTH {
            return Err(Refusal::Unreadable {
                detail: format!("the presets it builds on never end at {:?}", preset.name),
            });
        }
        line.push(preset);
        let mut settings = Settings::default();
        for name in &preset.parents {
            let (parent, home) = self
                .parent(home, name)
                .ok_or_else(|| Refusal::MissingParent {
                    parent: name.clone(),
                })?;
            settings = self.resolve(parent, home, line)?.over(settings);
        }
        line.pop();
        let settings = own.over(settings);
        self.done.insert(preset, settings.clone());
        Ok(settings)
    }

    /// One text setting of a preset in `home`, as [`Self::settings`] would
    /// give it, also where another setting does not read or a parent is
    /// missing.
    pub(super) fn text(
        &self,
        preset: &'a Preset,
        home: &'a Bundle,
        get: fn(&Settings) -> Option<&String>,
    ) -> Option<&'a String> {
        self.search(preset, home, get, &mut HashSet::new())
    }

    /// A preset that is in `seen` has been searched, and has no value.
    fn search(
        &self,
        preset: &'a Preset,
        home: &'a Bundle,
        get: fn(&Settings) -> Option<&String>,
        seen: &mut HashSet<*const Preset>,
    ) -> Option<&'a String> {
        if !seen.insert(preset) || seen.len() > MAX_SEARCHED {
            return None;
        }
        get(&preset.settings).or_else(|| {
            // The later parent wins.
            preset.parents.iter().rev().find_map(|name| {
                let (parent, home) = self.parent(home, name)?;
                self.search(parent, home, get, seen)
            })
        })
    }
}

/// The items of a list both slicers write as `a;b;"c;d"`: separated by
/// semicolons, and quoted with C escapes where an item needs it.
pub(crate) fn split_list(text: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut chars = text.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        let mut item = String::new();
        if chars.peek() == Some(&'"') {
            chars.next();
            while let Some(c) = chars.next() {
                match c {
                    '"' => break,
                    '\\' => match chars.next() {
                        Some('n') => item.push('\n'),
                        Some('r') => item.push('\r'),
                        Some(other) => item.push(other),
                        None => {}
                    },
                    c => item.push(c),
                }
            }
            // Nothing belongs between the closing quote and the semicolon.
            while chars.peek().is_some_and(|c| *c != ';') {
                chars.next();
            }
        } else {
            while let Some(c) = chars.next_if(|c| *c != ';') {
                item.push(c);
            }
            item.truncate(item.trim_end().len());
        }
        if !item.is_empty() {
            items.push(item);
        }
        if chars.next().is_none() {
            return items;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::convert::Raw;
    use super::*;

    fn preset(name: &str, parents: &[&str], values: &[(&str, &str)]) -> Preset {
        let mut settings = Settings::default();
        for (key, value) in values {
            settings
                .set(key, Raw::Text(vec![value.to_string()]))
                .unwrap();
        }
        Preset {
            name: name.into(),
            renamed_from: Vec::new(),
            parents: parents.iter().map(|p| p.to_string()).collect(),
            selectable: true,
            settings,
            wrong: None,
        }
    }

    fn resolve(presets: Vec<Preset>, name: &str) -> Result<Settings, Refusal> {
        let bundle = Bundle::new("x".into(), "X".into(), presets);
        let bundles = [bundle];
        let mut resolver = Resolver::new(&bundles, None);
        resolver.settings(bundles[0].find(name).unwrap(), &bundles[0])
    }

    #[test]
    fn own_settings_win_then_the_later_parent() {
        let presets = vec![
            preset(
                "common",
                &[],
                &[("printable_height", "100"), ("printer_model", "Common")],
            ),
            preset("tall", &["common"], &[("printable_height", "400")]),
            preset("fine", &[], &[("min_layer_height", "0.05")]),
            preset(
                "mine",
                &["tall", "fine"],
                &[("printer_model", "Mine"), ("nozzle_diameter", "0.4")],
            ),
            preset("other", &["tall", "common"], &[]),
        ];
        let mine = resolve(presets.clone(), "mine").unwrap();
        assert_eq!(mine.height, Some(400.0));
        assert_eq!(mine.model.as_deref(), Some("Mine"));
        assert_eq!(mine.min_layers, Some(vec![0.05]));
        assert_eq!(mine.nozzles, Some(vec![0.4]));
        // The later parent wins over the earlier one.
        let other = resolve(presets, "other").unwrap();
        assert_eq!(other.height, Some(100.0));
    }

    #[test]
    fn a_parent_is_found_by_the_name_it_had_before() {
        let mut old = preset("New name", &[], &[("printable_height", "250")]);
        old.renamed_from = vec!["Old name".into()];
        let mine = preset("mine", &["Old name"], &[]);
        assert_eq!(
            resolve(vec![old, mine], "mine").unwrap().height,
            Some(250.0)
        );
    }

    #[test]
    fn a_missing_parent_and_a_loop_are_said() {
        let presets = vec![
            preset("lost", &["gone"], &[]),
            preset("child", &["lost"], &[]),
            preset("a", &["b", "b"], &[]),
            preset("b", &["a", "a"], &[]),
        ];
        let missing = Err(Refusal::MissingParent {
            parent: "gone".into(),
        });
        assert_eq!(resolve(presets.clone(), "lost"), missing);
        assert_eq!(resolve(presets.clone(), "child"), missing);
        let looped = resolve(presets, "a").unwrap_err();
        assert!(looped.to_string().contains("never end"), "{looped}");
    }

    #[test]
    fn a_line_that_is_too_long_or_wide_ends() {
        // Each preset builds twice on the next: 2^60 steps if a parent were
        // worked out more than once.
        let line = |n: usize| -> Vec<Preset> {
            (0..n)
                .map(|i| {
                    let next = format!("p{}", i + 1);
                    let parents: &[&str] = if i + 1 < n { &[&next, &next] } else { &[] };
                    preset(&format!("p{i}"), parents, &[("printable_height", "9")])
                })
                .collect()
        };
        assert_eq!(resolve(line(60), "p0").unwrap().height, Some(9.0));
        assert!(matches!(
            resolve(line(100), "p0"),
            Err(Refusal::Unreadable { .. })
        ));
    }

    #[test]
    fn a_parent_that_does_not_read_refuses_the_preset() {
        let mut broken = preset("broken", &[], &[]);
        broken.wrong = Some("printable_height is not a number".into());
        let refusal = resolve(vec![broken, preset("mine", &["broken"], &[])], "mine");
        assert_eq!(
            refusal,
            Err(Refusal::Unreadable {
                detail: "printable_height is not a number".into()
            })
        );
    }

    #[test]
    fn a_vendors_presets_build_on_that_vendors_alone() {
        let vendor = |id: &str, height: &str| {
            let common = preset("fdm_common", &[], &[("printable_height", height)]);
            let one = preset(&format!("{id} One"), &["fdm_common"], &[]);
            Bundle::new(id.into(), id.into(), vec![common, one])
        };
        let vendors = [vendor("Aaa", "100"), vendor("Zzz", "300")];
        let own = Bundle::new(
            "user".into(),
            String::new(),
            vec![
                preset("Mine", &["Zzz One"], &[]),
                preset("Mine too", &["Mine"], &[]),
            ],
        );
        let mut resolver = Resolver::new(&vendors, Some(&own));
        for mine in own.presets() {
            let settings = resolver.settings(mine, &own).unwrap();
            assert_eq!(settings.height, Some(300.0), "{}", mine.name);
        }
    }

    #[test]
    fn a_text_is_found_past_what_does_not_read() {
        let mut common = preset("common", &[], &[("printer_model", "Common")]);
        common.wrong = Some("printable_height is not a number".into());
        let first = preset("first", &[], &[("printer_model", "First")]);
        let mine = preset("mine", &["first", "gone", "common", "none"], &[]);
        let none = preset("none", &["none"], &[]);
        let bundles = [Bundle::new(
            "x".into(),
            "X".into(),
            vec![common, first, mine, none],
        )];
        let resolver = Resolver::new(&bundles, None);
        let model = |name: &str| {
            let preset = bundles[0].find(name).unwrap();
            resolver.text(preset, &bundles[0], |s| s.model.as_ref())
        };
        assert_eq!(model("mine").map(String::as_str), Some("Common"));
        assert_eq!(model("none"), None);
    }

    #[test]
    fn lists_split_at_semicolons_outside_quotes() {
        let split = |text: &str| split_list(text).join("|");
        assert_eq!(split("0.4;0.6"), "0.4|0.6");
        assert_eq!(split("*common*; *mini* ;"), "*common*|*mini*");
        assert_eq!(
            split(r#""0.4";"Old; name";"a \"b\"""#),
            r#"0.4|Old; name|a "b""#
        );
        assert_eq!(split(""), "");
        assert_eq!(split(" ; ;"), "");
        assert_eq!(split(r#""open"#), "open");
        assert_eq!(split(r#""end\"#), "end");
    }
}
