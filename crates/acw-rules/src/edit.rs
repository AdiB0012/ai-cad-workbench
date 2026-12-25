//! Editing and adding materials (F-502): what the user can change, and
//! which values keep their sources.
//!
//! The window sends [`Values`]: every value of a material, without its
//! sources. The rules engine, not the window, decides which groups still
//! cite a source. A group keeps its sources only while its values and the
//! filament it is based on are those of a material that cites them: the
//! material as it was before the edit, or the built-in material the edit
//! changes. Any other group holds the user's own values and cites nothing,
//! and a source nothing cites any more is dropped. So a value set back to
//! the published one cites its source again, and a material that names
//! another filament cites none of the first one's sources.
//!
//! A material the user adds starts as a copy of another, under a new name
//! and an id of its own ([`new_id`]). Its ids start with [`USER_ID_PREFIX`],
//! which no built-in material's id does, so a material a later version
//! ships never takes the place of one the user added. It builds with the
//! fit tables of the material it was copied from, and keeps that
//! material's id; a copy of a copy keeps the built-in one (owner decision
//! on ACW-54). An edit never changes it.

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::material::{Density, HeatLimit, Material, MinWall, Shrinkage, Strength};

/// How the id of every material the user adds starts.
pub const USER_ID_PREFIX: &str = "user-";

/// The longest id [`new_id`] makes, before a number that tells it apart.
const MAX_ID_WORDS_LEN: usize = 40;

/// Every value of a material the user can set: the material without its
/// id and its sources. Units are in the names.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Values {
    pub name: String,
    /// The filament whose values the material carries.
    pub based_on: String,
    pub density_g_per_cm3: f64,
    pub tensile_xy_mpa: f64,
    pub tensile_z_mpa: f64,
    /// How the strength's test bars were treated.
    pub strength_condition: String,
    /// None while the heat limit is not known.
    pub heat_limit: Option<HeatValues>,
    /// None while the shrinkage is not known.
    pub shrinkage: Option<ShrinkageValues>,
    pub min_wall_perimeters: u32,
}

/// The heat limit's values: the heat deflection temperature under a load
/// of ISO 75.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeatValues {
    pub hdt_c: f64,
    pub load_mpa: f64,
    /// How the test bars were treated.
    pub condition: String,
}

/// The shrinkage's values, as a range in percent of a part's length.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShrinkageValues {
    pub min_pct: f64,
    pub max_pct: f64,
}

impl Material {
    /// The values the user can set.
    pub fn values(&self) -> Values {
        Values {
            name: self.name.clone(),
            based_on: self.based_on.clone(),
            density_g_per_cm3: self.density.g_per_cm3,
            tensile_xy_mpa: self.strength.tensile_xy_mpa,
            tensile_z_mpa: self.strength.tensile_z_mpa,
            strength_condition: self.strength.condition.clone(),
            heat_limit: self.heat_limit.as_ref().map(|h| HeatValues {
                hdt_c: h.hdt_c,
                load_mpa: h.load_mpa,
                condition: h.condition.clone(),
            }),
            shrinkage: self.shrinkage.as_ref().map(|s| ShrinkageValues {
                min_pct: s.min_pct,
                max_pct: s.max_pct,
            }),
            min_wall_perimeters: self.min_wall.perimeters,
        }
    }
}

/// `current` with the user's `values`, checked as an edited material.
/// `builtin` is the built-in material with the same id, if there is one:
/// a value set back to its published one cites its source again. Names
/// and conditions lose the spaces around them.
pub fn edited(
    current: &Material,
    builtin: Option<&Material>,
    values: Values,
) -> Result<Material, Error> {
    let based_on = values.based_on.trim().to_string();
    let cited: Vec<&Material> = std::iter::once(current)
        .chain(builtin)
        .filter(|m| m.based_on == based_on)
        .collect();
    // The sources of the first material whose group has these values and
    // cites something.
    let cite = |same: &dyn Fn(&Material) -> Option<Vec<String>>| -> Vec<String> {
        cited
            .iter()
            .find_map(|m| same(m).filter(|cite| !cite.is_empty()))
            .unwrap_or_default()
    };

    let strength_condition = values.strength_condition.trim().to_string();
    let heat_limit = values.heat_limit.map(|h| {
        let condition = h.condition.trim().to_string();
        HeatLimit {
            cite: cite(&|m| {
                m.heat_limit
                    .as_ref()
                    .filter(|was| {
                        was.hdt_c == h.hdt_c
                            && was.load_mpa == h.load_mpa
                            && was.condition == condition
                    })
                    .map(|was| was.cite.clone())
            }),
            hdt_c: h.hdt_c,
            load_mpa: h.load_mpa,
            condition,
        }
    });
    let shrinkage = values.shrinkage.map(|s| Shrinkage {
        cite: cite(&|m| {
            m.shrinkage
                .as_ref()
                .filter(|was| was.min_pct == s.min_pct && was.max_pct == s.max_pct)
                .map(|was| was.cite.clone())
        }),
        min_pct: s.min_pct,
        max_pct: s.max_pct,
    });
    let mut material = Material {
        schema_version: current.schema_version,
        id: current.id.clone(),
        name: values.name.trim().to_string(),
        density: Density {
            g_per_cm3: values.density_g_per_cm3,
            cite: cite(&|m| {
                (m.density.g_per_cm3 == values.density_g_per_cm3).then(|| m.density.cite.clone())
            }),
        },
        strength: Strength {
            tensile_xy_mpa: values.tensile_xy_mpa,
            tensile_z_mpa: values.tensile_z_mpa,
            cite: cite(&|m| {
                let was = &m.strength;
                (was.tensile_xy_mpa == values.tensile_xy_mpa
                    && was.tensile_z_mpa == values.tensile_z_mpa
                    && was.condition == strength_condition)
                    .then(|| was.cite.clone())
            }),
            condition: strength_condition,
        },
        heat_limit,
        shrinkage,
        min_wall: MinWall {
            perimeters: values.min_wall_perimeters,
            cite: cite(&|m| {
                (m.min_wall.perimeters == values.min_wall_perimeters)
                    .then(|| m.min_wall.cite.clone())
            }),
        },
        based_on,
        fit_material: current.fit_material.clone(),
        sources: Default::default(),
    };
    material.sources = cited_sources(&material, &cited);
    material.validate_edited()?;
    Ok(material)
}

/// The sources `material` cites, taken from the materials it took its
/// citations from.
fn cited_sources(
    material: &Material,
    from: &[&Material],
) -> std::collections::BTreeMap<String, crate::Source> {
    let mut keys: Vec<&String> = material.density.cite.iter().collect();
    keys.extend(&material.strength.cite);
    if let Some(h) = &material.heat_limit {
        keys.extend(&h.cite);
    }
    if let Some(s) = &material.shrinkage {
        keys.extend(&s.cite);
    }
    keys.extend(&material.min_wall.cite);
    keys.into_iter()
        .filter_map(|key| {
            from.iter()
                .find_map(|m| m.sources.get(key))
                .map(|source| (key.clone(), source.clone()))
        })
        .collect()
}

/// A copy of `source` with a new id and name, for a material the user
/// adds. Its values keep their sources, since they are the same values.
/// It builds with the fit tables `source` builds with.
pub fn copied(source: &Material, id: String, name: &str) -> Result<Material, Error> {
    let material = Material {
        id,
        name: name.trim().to_string(),
        fit_material: Some(source.fit_key().to_string()),
        ..source.clone()
    };
    material.validate_edited()?;
    Ok(material)
}

/// The words of `name` as an id has them: lowercase, joined by `join`, with
/// German letters spelled out (`ä` as `ae`, `ß` as `ss`). Any other letter
/// outside a to z ends a word, and no `join` stands at the start or the end.
pub fn id_words(name: &str, join: char) -> String {
    let mut words = String::new();
    for c in name.to_lowercase().chars() {
        match c {
            'ä' => words.push_str("ae"),
            'ö' => words.push_str("oe"),
            'ü' => words.push_str("ue"),
            'ß' => words.push_str("ss"),
            c if c.is_ascii_alphanumeric() => words.push(c),
            _ if words.is_empty() || words.ends_with(join) => {}
            _ => words.push(join),
        }
    }
    words.trim_end_matches(join).to_string()
}

/// A new id for a material the user adds, made from its name: lowercase
/// words joined by hyphens after [`USER_ID_PREFIX`], with a number at the
/// end when `taken` says the id is in use. German letters are spelled out
/// (`ä` as `ae`, `ß` as `ss`); other letters outside a to z end a word.
pub fn new_id(name: &str, taken: impl Fn(&str) -> bool) -> String {
    new_id_or(name, "material", taken)
}

/// [`new_id`] for anything else the user brings in, such as an imported
/// printer (F-500): `otherwise` is the word the id takes when the name
/// has no letter or digit from a to z.
pub fn new_id_or(name: &str, otherwise: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut words = id_words(name, '-');
    if words.len() > MAX_ID_WORDS_LEN {
        // Every character is ASCII, so any length is a boundary.
        words.truncate(MAX_ID_WORDS_LEN);
    }
    let words = words.trim_matches('-');
    let base = if words.is_empty() {
        format!("{USER_ID_PREFIX}{otherwise}")
    } else {
        format!("{USER_ID_PREFIX}{words}")
    };
    if !taken(&base) {
        return base;
    }
    (2_u32..)
        .map(|n| format!("{base}-{n}"))
        .find(|id| !taken(id))
        // The ids in use are finite, so a free one comes.
        .unwrap_or(base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin_material;

    fn pla() -> Material {
        builtin_material("pla").unwrap().unwrap()
    }

    fn abs() -> Material {
        builtin_material("abs").unwrap().unwrap()
    }

    #[test]
    fn unchanged_values_keep_every_source() {
        let m = abs();
        assert_eq!(edited(&m, Some(&m), m.values()), Ok(m.clone()));
        assert_eq!(edited(&m, None, m.values()), Ok(m));
    }

    #[test]
    fn a_changed_group_cites_nothing_and_its_source_goes() {
        let m = abs();
        let mut values = m.values();
        values.shrinkage = Some(ShrinkageValues {
            min_pct: 0.7,
            max_pct: 0.9,
        });
        let out = edited(&m, Some(&m), values).unwrap();
        assert!(out.shrinkage.as_ref().unwrap().cite.is_empty());
        assert!(!out.sources.contains_key("prusa-abs"));
        // The other groups keep theirs.
        assert_eq!(out.density, m.density);
        assert_eq!(out.strength, m.strength);
        assert_eq!(out.min_wall, m.min_wall);
        assert_eq!(out.sources.len(), m.sources.len() - 1);
        assert_eq!(out.validate_edited(), Ok(()));
    }

    #[test]
    fn each_value_of_a_group_counts() {
        let m = abs();
        let changes: [fn(&mut Values); 7] = [
            |v| v.tensile_xy_mpa += 1.0,
            |v| v.tensile_z_mpa += 1.0,
            |v| v.strength_condition = "Dry".into(),
            |v| v.heat_limit.as_mut().unwrap().hdt_c += 1.0,
            |v| v.heat_limit.as_mut().unwrap().load_mpa = 1.8,
            |v| v.heat_limit.as_mut().unwrap().condition = "Dry".into(),
            |v| v.shrinkage.as_mut().unwrap().max_pct = 2.5,
        ];
        for (i, change) in changes.iter().enumerate() {
            let mut values = m.values();
            change(&mut values);
            let out = edited(&m, Some(&m), values).unwrap();
            let uncited = [
                out.strength.cite.is_empty(),
                out.heat_limit.as_ref().unwrap().cite.is_empty(),
                out.shrinkage.as_ref().unwrap().cite.is_empty(),
            ];
            assert_eq!(uncited.iter().filter(|u| **u).count(), 1, "change {i}");
            assert!(!out.density.cite.is_empty(), "change {i}");
        }
    }

    #[test]
    fn a_value_set_back_cites_its_source_again() {
        let builtin = pla();
        let mut values = builtin.values();
        values.density_g_per_cm3 = 1.3;
        values.min_wall_perimeters = 3;
        let once = edited(&builtin, Some(&builtin), values).unwrap();
        assert!(once.density.cite.is_empty());
        assert!(once.min_wall.cite.is_empty());
        assert!(!once.sources.contains_key("prusa-modeling"));

        let mut values = once.values();
        values.density_g_per_cm3 = builtin.density.g_per_cm3;
        let twice = edited(&once, Some(&builtin), values).unwrap();
        assert_eq!(twice.density, builtin.density);
        assert!(twice.min_wall.cite.is_empty());
        assert_eq!(
            edited(&twice, Some(&builtin), builtin.values()),
            Ok(builtin)
        );
    }

    #[test]
    fn another_filament_cites_none_of_the_first_ones_sources() {
        let builtin = pla();
        let mut values = builtin.values();
        values.based_on = " eSun PLA+ ".into();
        let out = edited(&builtin, Some(&builtin), values).unwrap();
        assert_eq!(out.based_on, "eSun PLA+");
        assert!(out.density.cite.is_empty());
        assert!(out.strength.cite.is_empty());
        assert!(out.min_wall.cite.is_empty());
        assert!(out.sources.is_empty());
        // Back to the built-in filament: the published values cite again.
        let back = edited(&out, Some(&builtin), builtin.values()).unwrap();
        assert_eq!(back, builtin);
    }

    #[test]
    fn heat_limit_and_shrinkage_can_be_added_and_taken_away() {
        let builtin = pla();
        assert!(builtin.shrinkage.is_none());
        let mut values = builtin.values();
        values.shrinkage = Some(ShrinkageValues {
            min_pct: 0.3,
            max_pct: 0.5,
        });
        values.heat_limit = None;
        let out = edited(&builtin, Some(&builtin), values).unwrap();
        assert_eq!(
            out.shrinkage,
            Some(Shrinkage {
                min_pct: 0.3,
                max_pct: 0.5,
                cite: vec![],
            })
        );
        assert_eq!(out.heat_limit, None);
        // The groups that did not change keep their sources.
        assert_eq!(out.density, builtin.density);
        assert_eq!(out.strength, builtin.strength);
        assert_eq!(out.validate_edited(), Ok(()));
    }

    #[test]
    fn names_and_conditions_are_trimmed_and_checked() {
        let m = pla();
        let mut values = m.values();
        values.name = "  PLA  ".into();
        values.strength_condition = format!(" {} ", m.strength.condition);
        let out = edited(&m, Some(&m), values).unwrap();
        assert_eq!(out, m, "spaces around the text change nothing");

        for bad in [
            Values {
                name: " ".into(),
                ..m.values()
            },
            Values {
                density_g_per_cm3: 0.0,
                ..m.values()
            },
            Values {
                min_wall_perimeters: 0,
                ..m.values()
            },
            Values {
                strength_condition: String::new(),
                ..m.values()
            },
        ] {
            assert!(
                matches!(edited(&m, Some(&m), bad), Err(Error::Material { .. })),
                "refused"
            );
        }
    }

    #[test]
    fn a_copy_keeps_the_values_and_their_sources() {
        let m = abs();
        let copy = copied(&m, "user-my-abs".into(), " My ABS ").unwrap();
        assert_eq!(copy.id, "user-my-abs");
        assert_eq!(copy.name, "My ABS");
        assert_eq!(copy.values().density_g_per_cm3, m.density.g_per_cm3);
        assert_eq!(copy.sources, m.sources);
        assert_eq!(copy.validate(), Ok(()));
        assert!(copied(&m, "user-x".into(), "  ").is_err());
        assert!(copied(&m, "User X".into(), "X").is_err());
    }

    #[test]
    fn a_copy_builds_with_the_fit_tables_of_the_built_in_material_it_comes_from() {
        // A copy of a built-in material, or of the user's edit of one,
        // names that material.
        let copy = copied(&pla(), "user-sunlu-pla".into(), "Sunlu PLA").unwrap();
        assert_eq!(copy.fit_material.as_deref(), Some("pla"));
        let mut v = pla().values();
        v.density_g_per_cm3 = 1.3;
        let edit = edited(&pla(), Some(&pla()), v).unwrap();
        assert_eq!(edit.fit_material, None);
        let from_edit = copied(&edit, "user-dense-pla".into(), "Dense PLA").unwrap();
        assert_eq!(from_edit.fit_key(), "pla");

        // A copy of a copy keeps the built-in one, and an edit keeps it.
        let again = copied(&copy, "user-sunlu-pla-2".into(), "Sunlu PLA 2").unwrap();
        assert_eq!(again.fit_material.as_deref(), Some("pla"));
        let mut v = again.values();
        v.based_on = "Sunlu PLA+".into();
        let edited_copy = edited(&again, None, v).unwrap();
        assert_eq!(edited_copy.fit_key(), "pla");
    }

    #[test]
    fn new_ids_come_from_the_name() {
        let free = |_: &str| false;
        assert_eq!(new_id("PLA", free), "user-pla");
        assert_eq!(new_id("eSun PLA+ (black)", free), "user-esun-pla-black");
        assert_eq!(
            new_id("Hochtemperatur-ÄSA, Größe 2", free),
            "user-hochtemperatur-aesa-groesse-2"
        );
        assert_eq!(new_id("  --  ", free), "user-material");
        assert_eq!(new_id("日本", free), "user-material");
        assert_eq!(new_id_or("日本", "printer", free), "user-printer");
        let long = new_id(&"a".repeat(100), free);
        assert_eq!(long.len(), USER_ID_PREFIX.len() + MAX_ID_WORDS_LEN);
        assert_eq!(new_id("ab-cd", free), "user-ab-cd");
        // A cut that ends on a hyphen loses it.
        let cut = new_id(&format!("{}-b", "a".repeat(MAX_ID_WORDS_LEN - 1)), free);
        assert!(!cut.ends_with('-'), "{cut}");
    }

    #[test]
    fn a_new_id_is_never_one_in_use() {
        let taken = ["user-pla", "user-pla-2"];
        assert_eq!(new_id("PLA", |id| taken.contains(&id)), "user-pla-3");
        for name in ["PLA", "x y", "Ä", "", "日本"] {
            let id = new_id(name, |id| taken.contains(&id));
            assert!(crate::source::is_word_list(&id, '-'), "{id}");
            assert!(id.starts_with(USER_ID_PREFIX), "{id}");
        }
    }

    #[test]
    fn no_built_in_id_looks_like_a_user_one() {
        for id in crate::builtin_ids() {
            assert!(!id.starts_with(USER_ID_PREFIX), "{id}");
        }
    }

    #[test]
    fn values_carry_no_sources() {
        let text = toml::to_string(&pla().values()).unwrap();
        assert!(!text.contains("cite"), "{text}");
        assert!(!text.contains("sources"), "{text}");
        let err = toml::from_str::<Values>(&format!("{text}\ncite = []")).unwrap_err();
        assert!(err.message().contains("unknown field"), "{err}");
    }
}
