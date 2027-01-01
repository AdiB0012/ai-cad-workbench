//! The shopping list (F-706, F-409; architecture, "Shopping list"): every
//! printed part with its material and grams, every bought component, and
//! every screw, nut, insert, bearing and shaft, with what the user typed in
//! about price and supplier.
//!
//! The counts are [`acw_core::shopping`]'s, the prices
//! [`acw_core::prices`]', and the grams [`crate::mass`]'s, so the window, the
//! assistant and a file show the same numbers, and none of them adds
//! anything up (AD-04). [`of`] puts them together. Three tools use it:
//!
//! - `get_shopping_list@1` reads the list, for the assistant;
//! - `set_prices@1` takes the user's prices ([`set_prices`]);
//! - `export_shopping_list@1` writes it as CSV or XLSX ([`table`],
//!   [`file`]).
//!
//! The names on the list are text of the project: a component's, a part's
//! and a supplier's may come with a project from another computer. They are
//! data (NF-12), and no spreadsheet may run one as a formula ([`file`]).

pub mod file;
pub mod table;
pub mod words;

use std::collections::{BTreeMap, BTreeSet};

use acw_core::gist::{Holder, Item, Named};
use acw_core::prices::{amount, cents};
use acw_core::shopping::{Passing, needed, pieces};
use acw_core::{ChangeSet, Price, ProjectState, display, standard};
use serde::Serialize;

use crate::envelope::Outcome;
use crate::error::ToolError;
use crate::geometry::Gate;
use crate::mass::{Missing, Weight};
use crate::references::is_made;
use crate::target;
use crate::tools::export_shopping_list::{ExportShoppingListInput, ExportedList};
use crate::tools::get_shopping_list::{BuyLine, PrintedLine, ShoppingMeasure};
use crate::tools::set_prices::{PricesMeasure, SetPricesInput};
use words::Language;

/// The whole list.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ShoppingList {
    /// Every part to print, in the model's order.
    pub printed: Vec<Printed>,
    /// What the printed parts take of each material, by its name.
    pub filament: Vec<Filament>,
    /// How long everything with a print time prints, in seconds.
    pub time_s: Option<u64>,
    /// How many of the parts to print have none.
    pub untimed: u32,
    /// Everything to buy, components last.
    pub bought: Vec<Row>,
    /// The threads with more clearance holes than screws on the list.
    pub passing: Vec<Passing>,
    /// The currency of every price.
    pub currency: String,
    /// What everything with a price costs together.
    pub total: f64,
    /// The keys of what has no price, in the list's order.
    pub unpriced: Vec<String>,
}

impl Default for ShoppingList {
    /// The list of an empty project.
    fn default() -> Self {
        of(&ProjectState::new(), &mut |_| Err(Missing::Empty))
    }
}

/// A part to print.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Printed {
    pub part: String,
    /// What it is called (D-03).
    pub name: String,
    /// How many pieces the project holds ([`pieces`]).
    pub count: u32,
    /// The material it is made of, once it is made for a printer.
    pub material: Option<String>,
    /// The estimated grams of one piece.
    pub mass_g: Option<f64>,
    /// The estimated grams of all of them.
    pub total_g: Option<f64>,
    /// Why there are none.
    pub missing: Option<Missing>,
    /// How long one piece prints by itself, in seconds, once the user's
    /// slicer worked it out ([`ShoppingList::timed`]).
    pub time_s: Option<u64>,
    /// How long all of them print, one after the other.
    pub total_time_s: Option<u64>,
}

/// How long one piece of each part prints, in seconds, by the part's id.
pub type PrintTimes = BTreeMap<String, u64>;

impl ShoppingList {
    /// The list with what the user's slicer says of the parts (F-510). The
    /// slicer runs beside the app, so a part may have no time yet.
    #[must_use]
    pub fn timed(mut self, times: &PrintTimes) -> Self {
        (self.time_s, self.untimed) = (None, 0);
        for printed in &mut self.printed {
            printed.time_s = times.get(&printed.part).copied();
            printed.total_time_s = printed
                .time_s
                .map(|time| time.saturating_mul(u64::from(printed.count)));
            match printed.total_time_s {
                Some(time) => {
                    self.time_s = Some(self.time_s.unwrap_or_default().saturating_add(time));
                }
                // A part without a shape does not print yet.
                None => self.untimed += u32::from(printed.missing != Some(Missing::Empty)),
            }
        }
        self
    }
}

/// What the printed parts take of one material.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Filament {
    pub material: String,
    pub mass_g: f64,
    /// How many of its parts have no mass yet, so their grams are missing.
    pub unweighed: u32,
}

/// Something to buy.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    /// What its price is kept under ([`Item::key`]).
    pub key: String,
    pub item: Item,
    /// Such as `ISO 4762`, or a heat insert's maker.
    pub standard: Option<String>,
    pub count: u32,
    /// The features that ask for it. Those of a screw without a length are
    /// the threads it may go into.
    pub at: Vec<Holder>,
    /// What one pack costs.
    pub price: Option<f64>,
    /// How many pieces a pack holds.
    pub pack: u32,
    pub supplier: Option<String>,
    /// How many packs `count` takes.
    pub packs: u32,
    /// What those cost.
    pub cost: Option<f64>,
    /// The price a component's spec holds (F-402), as the library had it
    /// when the project took the component.
    pub library: Option<LibraryPrice>,
}

/// The price of one piece from a component's spec. While the user typed
/// none in for the project, one in the project's currency counts.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LibraryPrice {
    pub amount: f64,
    pub currency: String,
    /// It is the price the row counts with.
    pub counts: bool,
}

/// The list of `state`, without print times ([`ShoppingList::timed`]).
/// `weigh` says what one piece of a part weighs.
pub fn of(
    state: &ProjectState,
    weigh: &mut dyn FnMut(&str) -> Result<Weight, Missing>,
) -> ShoppingList {
    let values = state.params().evaluate();
    let pieces = pieces(state, &values);
    let needed = needed(state, &values);
    let holds: BTreeSet<&str> = needed
        .items
        .iter()
        .flat_map(|bought| bought.at.iter().map(|holder| holder.part.as_str()))
        .collect();
    let mut names = display::of_parts(state);
    let mut printed = Vec::new();
    let mut filament: BTreeMap<String, (f64, u32)> = BTreeMap::new();
    // Nothing of a file to design around or of what is bought is printed
    // (F-704, F-404).
    // Of one that is printed in pieces, the pieces are (F-803).
    let printed_as_is =
        |part: &&str| is_made(state, part) && !acw_core::pieces::is_split(state, part);
    for part in state.part_ids().filter(printed_as_is) {
        let weight = weigh(part);
        // Nothing is printed of a part that holds bought parts alone.
        if weight == Err(Missing::Empty) && holds.contains(part) {
            continue;
        }
        let count = pieces.get(part).copied().unwrap_or(1);
        let mass_g = weight.as_ref().ok().map(|w| w.mass_g);
        let total_g = mass_g.map(|g| g * f64::from(count));
        let material = match &weight {
            Ok(weight) => Some(weight.material.clone()),
            Err(_) => target::made_for(state, part)
                .and_then(|(_, target)| Some(target.ok()?.material.name)),
        };
        // A part without a shape takes no filament yet.
        if let Some(material) = &material
            && weight != Err(Missing::Empty)
        {
            let (sum, unweighed) = filament.entry(material.clone()).or_default();
            *sum += total_g.unwrap_or_default();
            *unweighed += u32::from(total_g.is_none());
        }
        printed.push(Printed {
            part: part.to_string(),
            name: names.remove(part).unwrap_or_default(),
            count,
            material,
            mass_g,
            total_g,
            missing: weight.err(),
            time_s: None,
            total_time_s: None,
        });
    }
    let prices = state.prices();
    let bought: Vec<Row> = needed
        .items
        .into_iter()
        .map(|bought| row(state, bought))
        .collect();
    let total = bought
        .iter()
        .filter_map(|row| row.cost)
        .fold(0i64, |sum, cost| sum.saturating_add(cents(cost)));
    ShoppingList {
        printed,
        filament: filament
            .into_iter()
            .map(|(material, (mass_g, unweighed))| Filament {
                material,
                mass_g,
                unweighed,
            })
            .collect(),
        time_s: None,
        untimed: 0,
        unpriced: bought
            .iter()
            .filter(|row| row.price.is_none())
            .map(|row| row.key.clone())
            .collect(),
        bought,
        passing: needed.passing,
        currency: prices.currency().to_string(),
        total: amount(total),
    }
    .timed(&PrintTimes::new())
}

fn row(state: &ProjectState, bought: acw_core::gist::Bought) -> Row {
    let acw_core::gist::Bought { item, count, at } = bought;
    let key = item.key();
    let prices = state.prices();
    let mut noted = prices.items.get(&key).cloned().unwrap_or_default();
    let library = library_price(state, &item).map(|price| {
        let counts = noted.price.is_none() && price.currency == prices.currency();
        LibraryPrice {
            amount: amount(cents(price.amount)),
            currency: price.currency,
            counts,
        }
    });
    if let Some(price) = library.as_ref().filter(|price| price.counts) {
        // The spec's price is for one piece, so a pack costs as many of it.
        let pack = cents(price.amount).saturating_mul(i64::from(noted.pack));
        noted.price = Some(amount(pack));
    }
    Row {
        standard: standard_of(&item),
        price: noted.price,
        pack: noted.pack,
        packs: noted.packs(count),
        cost: noted.cost(count).map(amount),
        supplier: noted.supplier,
        key,
        item,
        count,
        at,
        library,
    }
}

fn library_price(state: &ProjectState, item: &Item) -> Option<acw_rules::component::Price> {
    let id = &item.component.as_ref()?.id;
    let spec = state.component(id)?;
    acw_core::component::pinned(id, spec).ok()?.price
}

/// What one piece of the component `spec` costs: what the user noted for it in
/// the project, else what its spec says.
pub(crate) fn price_of(
    state: &ProjectState,
    spec: &acw_rules::component::Component,
) -> Option<acw_rules::component::Price> {
    let prices = state.prices();
    let noted = prices.items.get(&format!("component.{}", spec.id));
    let paid = noted.and_then(|noted| {
        Some(acw_rules::component::Price {
            amount: amount(cents(noted.price?) / i64::from(noted.pack.max(1))),
            currency: prices.currency().to_string(),
        })
    });
    paid.or_else(|| spec.price.clone())
}

/// The standard a screw or a nut is made to, or who makes an insert.
fn standard_of(item: &Item) -> Option<String> {
    use acw_core::graph::{StandardKind, StandardStyle};
    let kind = match item.kind {
        "screw" => StandardKind::Screw,
        "nut" => StandardKind::Nut,
        "heat_insert" => StandardKind::HeatInsert,
        _ => return None,
    };
    let style = match item.style {
        Some("button_head") => Some(StandardStyle::ButtonHead),
        Some("countersunk") => Some(StandardStyle::Countersunk),
        Some("thin") => Some(StandardStyle::Thin),
        _ => None,
    };
    // A screw nobody chose has no head yet either.
    if kind == StandardKind::Screw && item.length_mm.is_none() {
        return None;
    }
    standard::size(kind, style, item.size.as_deref()?)
        .ok()?
        .standard
}

impl Gate {
    /// The list of `state`, with every part rebuilt that is not kept.
    fn shopping_list(&mut self, state: &ProjectState) -> ShoppingList {
        of(state, &mut |part| {
            let target = target::made_for(state, part)
                .and_then(|(_, target)| target.ok())
                .ok_or(Missing::NoTarget);
            let result = match self.rebuilt(state, part) {
                Ok(Some(result)) => result,
                Ok(None) => return Err(Missing::Empty),
                Err(_) => return Err(Missing::NotBuilt),
            };
            crate::mass::bodies_of(&result).map_err(|why| Missing::from(&why))?;
            crate::mass::weigh(&result, &target?, None).map_err(|why| Missing::from(&why))
        })
    }

    /// `get_shopping_list@1`. `known` says which components the user's
    /// library holds under the name they have in the project.
    pub(crate) fn read_shopping_list(
        &mut self,
        state: &ProjectState,
        known: &dyn Fn(&Named) -> bool,
    ) -> Outcome {
        let list = self.shopping_list(state);
        let mut outcome = Outcome::measured(&measure(state, &list));
        // NF-12: both may have come with a project from somebody else. The
        // project does not say who typed a supplier in.
        outcome.quotes_outside_text = list.bought.iter().any(|row| {
            let component = row.item.component.as_ref();
            row.supplier.is_some() || component.is_some_and(|named| !known(named))
        });
        outcome
    }

    /// What the user's slicer says of the parts of the committed model, for
    /// the file of the list (F-510). The app gives it before each export: a
    /// tool runs no slicer itself.
    pub fn set_print_times(&mut self, times: PrintTimes) {
        self.times = times;
    }

    /// `export_shopping_list@1`: the list as a file in `exports/`.
    pub(crate) fn export_shopping_list(
        &mut self,
        state: &ProjectState,
        input: &ExportShoppingListInput,
    ) -> Result<Outcome, ToolError> {
        let list = self.shopping_list(state).timed(&self.times);
        let table = table::of(state, &list, input.language);
        let bytes = file::bytes(&table, input.format)?;
        let (file, bytes) = self.save_export(NAME, input.format.extension(), &bytes)?;
        Ok(Outcome::measured(&ExportedList {
            file,
            bytes,
            row_count: list.printed.len() + list.bought.len(),
        }))
    }
}

/// The name of the exported file, without its extension.
const NAME: &str = "shopping-list";

/// What the assistant cannot do itself, and what it cannot see: a tool gives
/// the same answer for the same model (NF-09), and the print times are the
/// slicer's.
const IN_THE_WINDOW: &str = "The user types in prices and suppliers, sees the print times of their \
     slicer, and exports the list as CSV or Excel, in the tab Shopping list below the model.";

/// The list as the assistant reads it, in English. It answers in the user's
/// language itself.
fn measure(state: &ProjectState, list: &ShoppingList) -> ShoppingMeasure {
    let words = Language::En.words();
    let names = display::of_parts(state);
    let mut notes = words.notes(list, &names);
    notes.push(IN_THE_WINDOW.into());
    ShoppingMeasure {
        printed: list
            .printed
            .iter()
            .map(|printed| PrintedLine {
                part: printed.part.clone(),
                count: printed.count,
                material: printed.material.clone(),
                total_g: printed.total_g.map(|g| (g * 10.0).round() / 10.0),
            })
            .collect(),
        to_buy: list
            .bought
            .iter()
            .map(|row| BuyLine {
                item: words.bought(&row.item),
                count: row.count,
                // A part of the project that is bought is named by its id.
                parts: match &row.item.part {
                    Some(part) => vec![part.id.clone()],
                    None => words::parts(&row.at).into_iter().map(|(p, _)| p).collect(),
                },
                price: row.price,
                pack_count: (row.price.is_some() && row.pack > 1).then_some(row.pack),
                supplier: row.supplier.clone(),
                cost: row.cost,
            })
            .collect(),
        currency: list.currency.clone(),
        total_cost: list.total,
        notes,
    }
}

/// `set_prices@1`: what the user typed in about price and supplier.
pub fn set_prices(input: &SetPricesInput, model: &ProjectState) -> Result<Outcome, ToolError> {
    let mut prices = model.prices().clone();
    if let Some(currency) = &input.currency {
        prices.currency = Some(currency.clone());
    }
    let values = model.params().evaluate();
    let on_list: BTreeSet<String> = needed(model, &values)
        .items
        .iter()
        .map(|bought| bought.item.key())
        .collect();
    for (n, given) in input
        .items
        .iter()
        .flat_map(|items| items.iter())
        .enumerate()
    {
        let key = given.item.as_str();
        // What left the list keeps its price, so it can still be changed.
        if !on_list.contains(key) && !prices.items.contains_key(key) {
            return Err(ToolError::invalid(
                format!("items[{n}].item"),
                format!("there is nothing {key:?} on the shopping list"),
            ));
        }
        let price = Price {
            price: given.price,
            pack: given.pack_count.unwrap_or(1),
            supplier: given.supplier.as_ref().map(|s| s.as_str().to_string()),
        };
        if let Some(problem) = price.problem() {
            return Err(ToolError::invalid(format!("items[{n}]"), problem));
        }
        if price.is_empty() {
            prices.items.remove(key);
        } else {
            prices.items.insert(key.to_string(), price);
        }
    }
    if let Some(problem) = prices.problem() {
        return Err(ToolError::invalid("items", problem));
    }
    let mut outcome = Outcome::measured(&PricesMeasure {
        currency: prices.currency().to_string(),
        priced_count: prices.items.values().filter(|p| p.price.is_some()).count(),
    });
    if prices != *model.prices() {
        outcome.change = serde_json::to_value(ChangeSet::default().set_prices(prices)).ok();
    }
    Ok(outcome)
}
