//! The shopping list as one table, for a spreadsheet: a line for each part
//! and each thing to buy, in three groups, then the sums and what the
//! reader has to know. [`super::file`] writes it.

use acw_core::{ProjectState, display};

use super::ShoppingList;
use super::words::{Language, Words};

/// The table's columns, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Group,
    Item,
    Standard,
    Count,
    Material,
    GramsEach,
    Grams,
    TimeEach,
    Time,
    UsedIn,
    Supplier,
    PackPrice,
    Pack,
    Packs,
    Cost,
}

pub const COLUMNS: [Column; 15] = [
    Column::Group,
    Column::Item,
    Column::Standard,
    Column::Count,
    Column::Material,
    Column::GramsEach,
    Column::Grams,
    Column::TimeEach,
    Column::Time,
    Column::UsedIn,
    Column::Supplier,
    Column::PackPrice,
    Column::Pack,
    Column::Packs,
    Column::Cost,
];

/// What stands in one place.
#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    Empty,
    /// Text, also of the project: never a formula.
    Text(String),
    Count(u32),
    /// To 0.1.
    Grams(f64),
    /// To 0.01.
    Money(f64),
    /// A duration in whole minutes.
    Minutes(u64),
}

/// One line, by [`COLUMNS`].
pub type Line = [Cell; COLUMNS.len()];

pub struct Table {
    pub words: &'static Words,
    pub header: Vec<String>,
    pub lines: Vec<Line>,
    /// The grams of each material, by what the row is called.
    pub filament: Vec<(String, f64)>,
    /// What everything with a price costs. `None` while nothing has one.
    pub total: Option<f64>,
    /// How many minutes everything with a print time prints, as the column
    /// adds up. `None` while nothing has one.
    pub minutes: Option<u64>,
    pub notes: Vec<String>,
}

/// The table of `list` in `language`.
pub fn of(state: &ProjectState, list: &ShoppingList, language: Language) -> Table {
    let words = language.words();
    let names = display::of_parts(state);
    let mut lines: Vec<Line> = Vec::new();
    for printed in &list.printed {
        lines.push(COLUMNS.map(|column| match column {
            Column::Group => text(words.printed),
            Column::Item => text(&printed.name),
            Column::Count => Cell::Count(printed.count),
            Column::Material => printed.material.as_deref().map_or(Cell::Empty, text),
            Column::GramsEach => printed.mass_g.map_or(Cell::Empty, Cell::Grams),
            Column::Grams => printed.total_g.map_or(Cell::Empty, Cell::Grams),
            Column::TimeEach => time(printed.time_s),
            Column::Time => time(printed.total_time_s),
            _ => Cell::Empty,
        }));
    }
    // A bought gear stands with the motor it goes on, not with the screws, and
    // so does a part of the project that is bought.
    let (components, fasteners): (Vec<_>, Vec<_>) = (list.bought.iter())
        .partition(|r| r.item.component.is_some() || ["gear", "part"].contains(&r.item.kind));
    for (group, rows) in [(words.components, components), (words.fasteners, fasteners)] {
        for row in rows {
            lines.push(COLUMNS.map(|column| match column {
                Column::Group => text(group),
                Column::Item => text(&words.bought(&row.item)),
                Column::Standard => row.standard.as_deref().map_or(Cell::Empty, text),
                Column::Count => Cell::Count(row.count),
                Column::UsedIn => text(&words.used_in(&row.at, &names)),
                Column::Supplier => row.supplier.as_deref().map_or(Cell::Empty, text),
                Column::PackPrice => row.price.map_or(Cell::Empty, Cell::Money),
                Column::Pack => Cell::Count(row.pack),
                Column::Packs => Cell::Count(row.packs),
                Column::Cost => row.cost.map_or(Cell::Empty, Cell::Money),
                _ => Cell::Empty,
            }));
        }
    }
    let minutes = list
        .printed
        .iter()
        .filter_map(|printed| printed.total_time_s)
        .map(to_minutes)
        .reduce(u64::saturating_add);
    let mut notes = words.notes(list, &names);
    notes.extend(words.untimed(list));
    let priced = list.bought.iter().any(|row| row.cost.is_some());
    Table {
        words,
        header: COLUMNS
            .iter()
            .map(|column| header(*column, words, &list.currency))
            .collect(),
        lines,
        filament: list
            .filament
            .iter()
            // One without any grams yet has a note alone.
            .filter(|f| f.mass_g > 0.0)
            .map(|f| (words.filament_of(&f.material), f.mass_g))
            .collect(),
        total: priced.then_some(list.total),
        minutes,
        notes,
    }
}

/// A spreadsheet cuts the seconds off a time it shows in minutes, so each is
/// rounded here.
fn to_minutes(seconds: u64) -> u64 {
    seconds.saturating_add(30) / 60
}

fn time(seconds: Option<u64>) -> Cell {
    seconds.map_or(Cell::Empty, |s| Cell::Minutes(to_minutes(s)))
}

fn text(text: &str) -> Cell {
    Cell::Text(text.to_string())
}

fn header(column: Column, words: &Words, currency: &str) -> String {
    let name = match column {
        Column::Group => words.group,
        Column::Item => words.item,
        Column::Standard => words.standard,
        Column::Count => words.count,
        Column::Material => words.material,
        Column::GramsEach => words.grams_each,
        Column::Grams => words.grams,
        Column::TimeEach => words.time_each,
        Column::Time => words.time,
        Column::UsedIn => words.used_in,
        Column::Supplier => words.supplier,
        Column::PackPrice => words.pack_price,
        Column::Pack => words.pack,
        Column::Packs => words.packs,
        Column::Cost => words.cost,
    };
    match column {
        Column::PackPrice | Column::Cost => format!("{name} ({currency})"),
        Column::TimeEach | Column::Time => format!("{name} ({})", words.time_unit),
        _ => name.to_string(),
    }
}
