//! The words of the shopping list outside the window: in the file it is
//! exported to, in the app's language (NF-19), and in the assistant's
//! answer. The names of what is bought are the ones the window shows; a test
//! holds them against its texts.

use std::collections::BTreeMap;

use acw_core::gist::{Holder, Item};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::ShoppingList;

/// The languages the app speaks (NF-19).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Language {
    En,
    De,
}

/// The texts in one language. `{…}` stands for what is filled in.
pub struct Words {
    /// The decimal sign, and the CSV's separator that goes with it: a German
    /// spreadsheet reads `;` between fields, since the comma is in numbers.
    pub decimal: char,
    pub separator: char,
    pub sheet: &'static str,
    // The groups.
    pub printed: &'static str,
    pub components: &'static str,
    pub fasteners: &'static str,
    // The columns.
    pub group: &'static str,
    pub item: &'static str,
    pub standard: &'static str,
    pub count: &'static str,
    pub material: &'static str,
    pub grams_each: &'static str,
    pub grams: &'static str,
    pub time_each: &'static str,
    pub time: &'static str,
    /// How a time reads, such as `1:05`.
    pub time_unit: &'static str,
    pub used_in: &'static str,
    pub supplier: &'static str,
    pub pack_price: &'static str,
    pub pack: &'static str,
    pub packs: &'static str,
    pub cost: &'static str,
    // What stands in and under the table.
    pub total: &'static str,
    /// For `{material}`.
    pub filament: &'static str,
    /// The grams of `{count}` parts of `{material}` are missing.
    pub unweighed: &'static str,
    /// The print times of `{count}` parts are missing.
    pub untimed: &'static str,
    /// What has no price: `{items}`.
    pub unpriced: &'static str,
    /// `{count}` screws `{thread}` without a length.
    pub no_length: &'static str,
    /// `{holes}` clearance holes for `{thread}`, `{screws}` screws, in
    /// `{parts}`.
    pub passing: &'static str,
    /// By kind or style, for `{size}`.
    names: [(&'static str, &'static str); 9],
    /// For the `{screw}`.
    open_length: &'static str,
}

static EN: Words = Words {
    decimal: '.',
    separator: ',',
    sheet: "Shopping list",
    printed: "Printed parts",
    components: "Components",
    fasteners: "Screws, inserts and bearings",
    group: "Group",
    item: "Item",
    standard: "Standard or maker",
    count: "Count",
    material: "Material",
    grams_each: "Grams each",
    grams: "Grams",
    time_each: "Print time each",
    time: "Print time",
    time_unit: "h:mm",
    used_in: "Used in",
    supplier: "Supplier",
    pack_price: "Price per pack",
    pack: "Pieces per pack",
    packs: "Packs",
    cost: "Cost",
    total: "Total",
    filament: "Filament: {material}",
    unweighed: "{material}: the grams are missing for {count} of the parts, which have no mass yet.",
    untimed: "The print time is missing for {count} of the parts. It comes from the slicer.",
    unpriced: "Without a price: {items}.",
    no_length: "Screws {thread} without a length: {count}. Their threads are there, and no screw is \
                in the model.",
    passing: "Clearance holes for {thread}: {holes}, in {parts}. Screws of that size on the list: \
              {screws}. One screw may go through several holes, or its insert or nut is missing.",
    names: [
        ("screw", "{size} screw"),
        ("button_head", "{size} button-head screw"),
        ("countersunk", "{size} countersunk screw"),
        ("nut", "{size} nut"),
        ("thin", "{size} thin nut"),
        ("heat_insert", "{size} heat insert"),
        ("bearing", "{size} bearing"),
        ("shaft", "Ø{size} shaft"),
        ("gear", "Gear {size}"),
    ],
    open_length: "{screw}, length not chosen",
};

static DE: Words = Words {
    decimal: ',',
    separator: ';',
    sheet: "Einkaufsliste",
    printed: "Gedruckte Teile",
    components: "Komponenten",
    fasteners: "Schrauben, Muttern und Lager",
    group: "Gruppe",
    item: "Bezeichnung",
    standard: "Norm oder Hersteller",
    count: "Anzahl",
    material: "Material",
    grams_each: "Gramm je Stück",
    grams: "Gramm",
    time_each: "Druckzeit je Stück",
    time: "Druckzeit",
    time_unit: "h:mm",
    used_in: "Verwendet in",
    supplier: "Lieferant",
    pack_price: "Preis je Packung",
    pack: "Stück je Packung",
    packs: "Packungen",
    cost: "Kosten",
    total: "Summe",
    filament: "Filament: {material}",
    unweighed: "{material}: Von {count} der Teile fehlen die Gramm, sie haben noch kein Gewicht.",
    untimed: "Bei {count} der Teile fehlt die Druckzeit. Sie kommt aus dem Slicer.",
    unpriced: "Ohne Preis: {items}.",
    no_length: "Schrauben {thread} ohne Länge: {count}. Ihre Gewinde sind da, aber keine Schraube \
                ist im Modell.",
    passing: "Durchgangslöcher für {thread}: {holes}, in {parts}. Schrauben dieser Größe auf der \
              Liste: {screws}. Eine Schraube kann durch mehrere Löcher gehen, oder ihre \
              Einschmelzmutter oder Mutter fehlt.",
    names: [
        ("screw", "Schraube {size}"),
        ("button_head", "Linsenkopfschraube {size}"),
        ("countersunk", "Senkkopfschraube {size}"),
        ("nut", "Mutter {size}"),
        ("thin", "Flache Mutter {size}"),
        ("heat_insert", "Einschmelzmutter {size}"),
        ("bearing", "Kugellager {size}"),
        ("shaft", "Welle Ø{size}"),
        ("gear", "Zahnrad {size}"),
    ],
    open_length: "{screw}, Länge nicht gewählt",
};

impl Language {
    pub fn words(self) -> &'static Words {
        match self {
            Self::En => &EN,
            Self::De => &DE,
        }
    }
}

/// `text` with each `{name}` filled in, once. What is filled in is text of
/// the project: a `{…}` in it stays as it is.
fn fill(text: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, (name, after))) = rest
        .split_once('{')
        .and_then(|(before, after)| Some((before, after.split_once('}')?)))
    {
        out.push_str(before);
        out.push_str(values.iter().find(|(n, _)| *n == name).map_or("", |v| v.1));
        rest = after;
    }
    out + rest
}

/// The parts of `at`, each once with how many it holds.
pub fn parts(at: &[Holder]) -> Vec<(String, u32)> {
    let mut parts: Vec<(String, u32)> = Vec::new();
    for holder in at {
        match parts.iter_mut().find(|(part, _)| *part == holder.part) {
            Some((_, count)) => *count = count.saturating_add(holder.count),
            None => parts.push((holder.part.clone(), holder.count)),
        }
    }
    parts
}

impl Words {
    /// A number to 0.01, without zeros at its end (NF-21).
    pub fn number(&self, value: f64) -> String {
        let text = format!("{}", (value * 100.0).round() / 100.0);
        text.replace('.', &self.decimal.to_string())
    }

    /// What a bought part is called: a standard part by its size and shape,
    /// a component by its maker's name for it, and a part of the project by
    /// its own.
    pub fn bought(&self, item: &Item) -> String {
        if let Some(part) = &item.part {
            return part.name.clone();
        }
        if let Some(component) = &item.component {
            return format!("{} {}", component.maker, component.model)
                .trim()
                .to_string();
        }
        let mut size = item
            .size
            .as_deref()
            .unwrap_or_default()
            .replacen('x', " × ", 1);
        if let Some(length) = item.length_mm {
            size.push_str(" × ");
            size.push_str(&self.number(length));
        }
        let key = item.style.unwrap_or(item.kind);
        let name = self.names.iter().find(|(name, _)| *name == key);
        let name = fill(name.map_or("{size}", |(_, text)| text), &[("size", &size)]);
        if item.kind == "screw" && item.length_mm.is_none() {
            return fill(self.open_length, &[("screw", &name)]);
        }
        name
    }

    /// The parts that ask for something, each with how many where there are
    /// more, such as `Hub × 4, Nose`.
    pub fn used_in(&self, at: &[Holder], names: &BTreeMap<String, String>) -> String {
        let one = |(part, count): (String, u32)| {
            let name = names.get(&part).cloned().unwrap_or(part);
            match count {
                1 => name,
                count => format!("{name} × {count}"),
            }
        };
        let all: Vec<String> = parts(at).into_iter().map(one).collect();
        all.join(", ")
    }

    /// What the reader has to know beside the table: what has no price, no
    /// length or perhaps no screw, and no mass.
    pub fn notes(&self, list: &ShoppingList, names: &BTreeMap<String, String>) -> Vec<String> {
        let mut notes = Vec::new();
        if !list.unpriced.is_empty() {
            let rows = list.bought.iter().filter(|row| row.price.is_none());
            let items: Vec<String> = rows.map(|row| self.bought(&row.item)).collect();
            notes.push(fill(self.unpriced, &[("items", &items.join("; "))]));
        }
        for row in &list.bought {
            if row.item.kind == "screw" && row.item.length_mm.is_none() {
                let thread = row.item.size.as_deref().unwrap_or_default();
                let count = row.count.to_string();
                let values = [("count", count.as_str()), ("thread", thread)];
                notes.push(fill(self.no_length, &values));
            }
        }
        for passing in &list.passing {
            let (holes, screws) = (passing.holes.to_string(), passing.screws.to_string());
            let parts = self.used_in(&passing.at, names);
            let values = [
                ("holes", holes.as_str()),
                ("thread", passing.thread.as_str()),
                ("screws", screws.as_str()),
                ("parts", parts.as_str()),
            ];
            notes.push(fill(self.passing, &values));
        }
        for filament in list.filament.iter().filter(|f| f.unweighed > 0) {
            let count = filament.unweighed.to_string();
            let values = [
                ("material", filament.material.as_str()),
                ("count", count.as_str()),
            ];
            notes.push(fill(self.unweighed, &values));
        }
        notes
    }

    /// How many of the parts have no print time, if any has none.
    pub fn untimed(&self, list: &ShoppingList) -> Option<String> {
        let count = list.untimed.to_string();
        (list.untimed > 0).then(|| fill(self.untimed, &[("count", &count)]))
    }

    /// The row of a material's total.
    pub fn filament_of(&self, material: &str) -> String {
        fill(self.filament, &[("material", material)])
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// The window and a file call the same thing the same (NF-19).
    #[test]
    fn a_bought_part_has_the_name_the_window_gives_it() {
        for (words, texts) in [
            (&EN, include_str!("../../../../ui/src/lib/i18n/en.json")),
            (&DE, include_str!("../../../../ui/src/lib/i18n/de.json")),
        ] {
            let texts: Value = serde_json::from_str(texts).unwrap();
            for (name, text) in words.names {
                assert_eq!(texts[format!("bought.{name}")], text);
            }
            for (key, text) in [
                ("shopping.title", words.sheet),
                ("shopping.group.printed", words.printed),
                ("shopping.group.components", words.components),
                ("shopping.group.fasteners", words.fasteners),
            ] {
                assert_eq!(texts[key], text, "{key}");
            }
        }
    }

    #[test]
    fn a_name_of_the_project_is_filled_in_as_it_is() {
        let filled = fill("Of {a} and {b}.", &[("a", "{b}"), ("b", "x")]);
        assert_eq!(filled, "Of {b} and x.");
        assert_eq!(fill("{gone}|{open", &[]), "|{open");
        assert_eq!(
            (EN.number(2.5), DE.number(2.5)),
            ("2.5".into(), "2,5".into())
        );
        assert_eq!(DE.number(10.004), "10");
    }
}
