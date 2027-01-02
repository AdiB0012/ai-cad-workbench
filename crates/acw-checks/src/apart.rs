//! Whether the placed parts can be put together (F-112, F-708;
//! architecture, "Putting the parts together").
//!
//! What comes apart one thing at a time in straight lines goes together the
//! same way back. So this module takes the assembly apart in thought:
//!
//! - **A screw comes out** once nothing is left in the way of it and of the
//!   key behind its head ([`tools`]). Until then it holds what it goes
//!   through together.
//! - **A part comes out** along a way on which nothing that is left stops it.
//!   Where no single part does, a group may: a gear box leaves the car as one
//!   and is taken apart on the bench (Wilson and Latombe, "Geometric
//!   reasoning about mechanical assembly", Artificial Intelligence 71, 1994).
//! - **Each part by itself** is taken apart too: its motor, its bearings and
//!   its nuts have to go in before the part is mounted, and the soldering
//!   iron has to reach every heat insert.
//!
//! What does not come out is a finding, and the rest goes on as if it had.
//! So one mistake is one finding: a finding without which everything still
//! comes apart is dropped again.
//!
//! Nothing here measures. [`Ways`] says what stops what, as far as the
//! geometry worker was asked, and [`take_apart`] says [`Waits`] when it needs
//! to know more. The same answers give the same findings in the same order,
//! whatever was asked first (NF-09).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::Error;

/// The room the tool of each standard part of `request` needs, as the worker
/// takes it: round bars out of the part's top, by the feature that places it.
/// A screw needs its head's width for its own length to come out, and its
/// key behind that; a heat insert needs its iron. The others need no tool.
pub fn tools(request: &Value) -> Result<Map<String, Value>, Error> {
    let tables = acw_rules::standard::builtin().map_err(Error::Rules)?;
    let bar = |d_mm: f64, length_mm: f64| json!({ "d_mm": d_mm, "length_mm": length_mm });
    let features = request.get("features").and_then(Value::as_array);
    let standard = features
        .into_iter()
        .flatten()
        .filter(|feature| feature["type"] == "standard_part");
    Ok(standard
        .filter_map(|feature| {
            let size = |name: &str| feature["nominal"][name].as_f64();
            let bars = match feature["kind"].as_str()? {
                "screw" => {
                    let mut bars = vec![bar(size("head_d_mm")?, size("length_mm")?)];
                    // A size without a key still has to come out.
                    if let Some(key) = tables.key(size("hex_mm")?) {
                        bars.push(bar(key.across_mm, key.arm_mm - size("hex_depth_mm")?));
                    }
                    bars
                }
                "heat_insert" => {
                    let iron = tables.iron();
                    vec![bar(iron.d_mm.max(size("outer_d_mm")?), iron.length_mm)]
                }
                _ => return None,
            };
            Some((feature["id"].as_str()?.to_string(), Value::Array(bars)))
        })
        .collect())
}

// ---- The worker's answers ------------------------------------------------------

/// Two items, of which at least one stops the other along a way.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Stops {
    pub a: Option<String>,
    pub b: Option<String>,
    #[serde(default)]
    pub a_body: Option<String>,
    #[serde(default)]
    pub b_body: Option<String>,
    /// `b` is in the way of `a`.
    pub stops_a: bool,
    /// `a` is in the way of `b`.
    pub stops_b: bool,
}

/// Which of the two parts of an ask a bought part is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Of {
    A,
    B,
}

/// What stands in the way of a tool.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Reach {
    pub of: Of,
    pub item: String,
    pub by: Option<String>,
    #[serde(default)]
    pub by_body: Option<String>,
    #[serde(flatten)]
    pub blocked: Blocked,
}

/// Where a tool's way ends.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Blocked {
    /// How far it is free, from the top of the bought part.
    pub free_mm: f64,
    /// The middle of what is in its way, in the space of the first part.
    pub at_mm: [f64; 3],
}

/// What a screw goes through.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Holds {
    pub of: Of,
    pub item: String,
    pub by: Option<String>,
    #[serde(default)]
    pub by_body: Option<String>,
}

/// What the kernel could not look at.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct NotSeen {
    pub message: String,
}

/// The worker's answer to one ask: along a way, or about the tools.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Seen {
    Along {
        found: Vec<Stops>,
        #[serde(default)]
        failed: Vec<NotSeen>,
    },
    Tools {
        reach: Vec<Reach>,
        holds: Vec<Holds>,
        #[serde(default)]
        failed: Vec<NotSeen>,
    },
}

impl Seen {
    /// Why something could not be looked at.
    pub fn failed(&self) -> Option<&str> {
        let (Self::Along { failed, .. } | Self::Tools { failed, .. }) = self;
        failed.first().map(|one| one.message.as_str())
    }
}

/// The worker's answer to asks, of which `along` says which were along a way.
pub fn read(answer: &Value, along: &[bool]) -> Result<Vec<Seen>, Error> {
    let seen = Vec::<Seen>::deserialize(&answer["asks"])
        .map_err(|err| Error::Answer(format!("does not say what is in the way: {err}")))?;
    let sound = |(seen, along): (&Seen, &bool)| match seen {
        Seen::Along { .. } => *along,
        Seen::Tools { reach, .. } => {
            !along
                && reach.iter().all(|r| {
                    r.blocked.free_mm >= 0.0
                        && r.blocked.free_mm.is_finite()
                        && r.blocked.at_mm.iter().all(|c| c.is_finite())
                })
        }
    };
    if seen.len() != along.len() || !seen.iter().zip(along).all(sound) {
        return Err(Error::Answer(
            "leaves out an ask or what was measured of it".into(),
        ));
    }
    Ok(seen)
}

// ---- Taking it apart -------------------------------------------------------------

/// What an item is to whoever takes the assembly apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A printed body. All bodies of a part stay together.
    Body,
    /// A heat insert, which stays in its body once it is melted in.
    Insert,
    /// A screw, which holds what it goes through and leaves by its head.
    Screw,
    /// Any other bought part: a bearing, a shaft, a nut or a component.
    Loose,
}

/// One item of the assembly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The place it is at, by its number.
    pub place: usize,
    pub kind: Kind,
}

/// A place of the assembly.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// Which part stands there: places with one number hold the same part.
    pub part: usize,
    /// How large the part is, to say which of two that hold each other is the
    /// one that is stuck.
    pub size: f64,
    /// The ways its own shape suggests, by number, beside the project's.
    /// Each comes with its reverse, as the project's do.
    pub ways: Vec<usize>,
}

/// What is known of the tools and screws of two places, or in one.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fastened {
    /// A bought part whose tool another item stands in the way of.
    pub reach: Vec<(usize, usize, Blocked)>,
    /// A screw and an item it goes through.
    pub holds: Vec<(usize, usize)>,
}

/// What stands in whose way, as far as it is known. Items and places go by
/// their numbers. An implementation notes what it was asked and did not know.
pub trait Ways {
    /// Of the items at the places `p` and `q`, or of those at `p` alone when
    /// the two are one: each that is stopped along `way`, with what stops it.
    fn stops(&mut self, way: usize, p: usize, q: usize) -> Option<Vec<(usize, usize)>>;
    fn fastened(&mut self, p: usize, q: usize) -> Option<Fastened>;
}

/// The search needs an answer that is not there yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Waits;

/// What does not come out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stuck {
    /// The iron does not reach this heat insert.
    Insert(usize),
    /// This screw, or its key, has no free way.
    Screw(usize),
    /// This bought part has no straight way out of its own part.
    Item(usize),
    /// The part at this place has no straight way out of the assembly.
    Place(usize),
}

/// Something that does not come out, and what is in its way.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub stuck: Stuck,
    /// The items in the way: for a tool all of them, for a part those along
    /// `way`, the one with the fewest, or the stuck screws that hold it.
    pub by: Vec<usize>,
    pub way: Option<usize>,
    /// How far a tool gets.
    pub blocked: Option<Blocked>,
}

/// One step of taking the assembly apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// These screws come out, one after the other.
    Screws(Vec<usize>),
    /// The parts at these places leave as one, along this way.
    Places(Vec<usize>, usize),
    /// This bought part leaves its part, along this way.
    Item(usize, usize),
}

/// How the assembly comes apart.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Apart {
    pub findings: Vec<Finding>,
    /// The steps, from the whole assembly on. Put together, it is the other
    /// way round. Only complete without a finding.
    pub steps: Vec<Step>,
}

/// What is known of one assembly so far. Whoever takes the same one apart
/// again, with more answers, hands it back: the search then goes on where it
/// waited and reads no answer twice. An assembly of a hundred parts has
/// hundreds of ways and waits at most of them.
#[derive(Debug, Clone, Default)]
pub struct Known {
    /// What the tools meet and the screws hold, once all of it is known.
    fastened: Option<Fastened>,
    /// What stops what, by way.
    along: BTreeMap<usize, Along>,
    /// What leaves a group first, by the group and whether it is a part alone.
    splits: BTreeMap<(Group, bool), Tried>,
}

/// What stops what along one way, as far as it was asked: an item, then what
/// is in its way.
#[derive(Debug, Clone, Default)]
struct Along {
    /// One bit for each two places whose answer is in here.
    pairs: Vec<u64>,
    /// Between two places, and in one.
    between: Vec<(usize, usize)>,
    inside: Vec<(usize, usize)>,
}

/// How far the ways of a group were tried.
#[derive(Debug, Clone, Default)]
struct Tried {
    ways: usize,
    /// The fewest nodes that leave together so far, and their way.
    best: Option<(Vec<usize>, usize)>,
    /// `best` is the answer.
    done: bool,
}

impl Known {
    /// What stops what along `way`, with the answers about each two of the
    /// places `pairs` in it, of `count` places. Waits for those that are not
    /// there yet, which are all asked for.
    fn along(
        &mut self,
        ways: &mut dyn Ways,
        way: usize,
        count: usize,
        pairs: impl Iterator<Item = (usize, usize)>,
    ) -> Result<&Along, Waits> {
        let along = self.along.entry(way).or_default();
        along.pairs.resize((count * count).div_ceil(64), 0);
        let mut waits = false;
        for (p, q) in pairs {
            let (word, bit) = ((p * count + q) / 64, 1 << ((p * count + q) % 64));
            if along.pairs[word] & bit != 0 {
                continue;
            }
            let Some(found) = ways.stops(way, p, q) else {
                waits = true;
                continue;
            };
            along.pairs[word] |= bit;
            let of = if p == q {
                &mut along.inside
            } else {
                &mut along.between
            };
            of.extend(found);
        }
        if waits { Err(Waits) } else { Ok(along) }
    }
}

/// Takes the assembly apart: `items` at `places`, along the first `common`
/// ways and those of each place. `known` is what came of the last time for
/// this same assembly, or nothing.
pub fn take_apart(
    items: &[Item],
    places: &[Place],
    common: usize,
    ways: &mut dyn Ways,
    known: &mut Known,
) -> Result<Apart, Waits> {
    let mut search = Search::new(items, places, common, ways, known);
    search.look_at_screws()?;
    let mut out = Apart {
        findings: search.inserts(),
        ..Apart::default()
    };
    // Each part by itself first: what never leaves its own part is one
    // thing with it when the assembly is taken apart.
    let alone: Vec<usize> = (0..places.len())
        .filter(|p| places[..*p].iter().all(|q| q.part != places[*p].part))
        .collect();
    let mut inner = Vec::new();
    for p in alone {
        let done = search.solve(&Level::Part(p))?;
        search.grown_in(p, &done.findings);
        out.findings.extend(done.findings);
        inner.extend(done.steps);
    }
    let whole = search.solve(&Level::Assembly)?;
    out.findings.extend(whole.findings);
    // A part may have come apart in the assembly already, where it could not
    // leave as a whole.
    let mut gone = BTreeSet::new();
    for step in &whole.steps {
        match step {
            Step::Screws(screws) => gone.extend(screws.iter().map(|i| search.in_part(*i))),
            Step::Item(item, _) => gone.extend([search.in_part(*item)]),
            Step::Places(..) => {}
        }
    }
    out.steps = whole.steps;
    for step in inner {
        let open = |i: &usize| !gone.contains(&search.in_part(*i));
        match step {
            Step::Screws(mut screws) => {
                screws.retain(open);
                if !screws.is_empty() {
                    out.steps.push(Step::Screws(screws));
                }
            }
            Step::Item(item, _) if !open(&item) => {}
            step => out.steps.push(step),
        }
    }
    Ok(out)
}

/// How one thing comes out by itself, with everything else where it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Alone {
    /// The first way that is free, else the one with the least in it.
    pub way: Option<usize>,
    /// What is in its way there, and the screws that go through it. Nothing
    /// for a thing that comes out.
    pub by: Vec<usize>,
}

/// Whether the thing `item` comes out in one straight line while nothing else
/// is taken off, as a battery has to (F-406): along the first `common` ways
/// and those of its place, the first that is free. `known` is as for
/// [`take_apart`].
pub fn out_alone(
    item: usize,
    items: &[Item],
    places: &[Place],
    common: usize,
    ways: &mut dyn Ways,
    known: &mut Known,
) -> Result<Alone, Waits> {
    let own = items[item].place;
    let pair = |q: usize| (own.min(q), own.max(q));
    let mut screws = BTreeSet::new();
    let mut waits = false;
    for (p, q) in (0..places.len()).map(pair) {
        match ways.fastened(p, q) {
            None => waits = true,
            Some(found) => {
                let through = found.holds.iter().filter(|(_, by)| *by == item);
                screws.extend(through.map(|(screw, _)| *screw));
            }
        }
    }
    if waits {
        return Err(Waits);
    }
    let mut least: Option<Alone> = None;
    for way in each_once((0..common).chain(places[own].ways.iter().copied())) {
        let mut by = screws.clone();
        let pairs = (0..places.len()).map(pair);
        let along = known.along(ways, way, places.len(), pairs)?;
        let stops = along.between.iter().chain(&along.inside);
        by.extend(
            stops
                .filter(|(stopped, _)| *stopped == item)
                .map(|(_, by)| *by),
        );
        if least.as_ref().is_none_or(|least| by.len() < least.by.len()) {
            least = Some(Alone {
                way: Some(way),
                by: by.into_iter().collect(),
            });
        }
        if least.as_ref().is_some_and(|least| least.by.is_empty()) {
            break;
        }
    }
    Ok(least.unwrap_or_default())
}

/// `ways` in their order, without those that were there before.
fn each_once(ways: impl Iterator<Item = usize>) -> Vec<usize> {
    let mut there = BTreeSet::new();
    ways.filter(|way| there.insert(*way)).collect()
}

/// What is taken apart.
enum Level {
    /// The assembly, part by part.
    Assembly,
    /// The part at this place, by itself.
    Part(usize),
}

/// Some things that are still together.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Group {
    /// The items that move as one, at least one in each.
    nodes: Vec<Vec<usize>>,
    /// The screws that hold nodes of the group together.
    screws: Vec<usize>,
    /// The nodes are single things and no longer whole parts.
    fine: bool,
}

struct Search<'a> {
    items: &'a [Item],
    places: &'a [Place],
    common: usize,
    ways: &'a mut dyn Ways,
    /// What stands in the way of the tool of a bought part.
    reach: BTreeMap<usize, Vec<(usize, Blocked)>>,
    /// What a screw goes through.
    holds: BTreeMap<usize, Vec<usize>>,
    /// The screws that go through more than one place.
    across: BTreeSet<usize>,
    /// The same for each part, whichever of its places it is so at.
    across_in: BTreeSet<(usize, usize)>,
    /// What is stuck in its own part, by part and by its number there.
    grown: BTreeSet<(usize, usize)>,
    known: &'a mut Known,
    /// Each item's number in its place.
    nth: Vec<usize>,
    /// The bodies at each place.
    bodies: Vec<Vec<usize>>,
}

/// Something went on that was not allowed to: the search is stuck.
enum End {
    Waits,
    Stuck,
}

impl From<Waits> for End {
    fn from(_: Waits) -> Self {
        Self::Waits
    }
}

/// The nodes in the way of each node of a group, along one way.
type Edges = Vec<BTreeSet<usize>>;

impl<'a> Search<'a> {
    fn new(
        items: &'a [Item],
        places: &'a [Place],
        common: usize,
        ways: &'a mut dyn Ways,
        known: &'a mut Known,
    ) -> Self {
        let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
        let nth = items
            .iter()
            .map(|item| {
                let count = counts.entry(item.place).or_default();
                *count += 1;
                *count - 1
            })
            .collect();
        let mut bodies = vec![Vec::new(); places.len()];
        for (i, item) in items.iter().enumerate() {
            if item.kind == Kind::Body {
                bodies[item.place].push(i);
            }
        }
        Self {
            items,
            places,
            common,
            ways,
            reach: BTreeMap::new(),
            holds: BTreeMap::new(),
            across: BTreeSet::new(),
            across_in: BTreeSet::new(),
            grown: BTreeSet::new(),
            known,
            nth,
            bodies,
        }
    }

    /// Asks about the tools and screws of every two places, all at once.
    fn look_at_screws(&mut self) -> Result<(), Waits> {
        if self.known.fastened.is_none() {
            let (mut all, mut waits) = (Fastened::default(), false);
            for p in 0..self.places.len() {
                for q in p..self.places.len() {
                    match self.ways.fastened(p, q) {
                        None => waits = true,
                        Some(found) => {
                            all.reach.extend(found.reach);
                            all.holds.extend(found.holds);
                        }
                    }
                }
            }
            if waits {
                return Err(Waits);
            }
            self.known.fastened = Some(all);
        }
        let all = self.known.fastened.iter();
        for (tool, by, blocked) in all.clone().flat_map(|all| &all.reach) {
            self.reach.entry(*tool).or_default().push((*by, *blocked));
        }
        for (screw, by) in all.flat_map(|all| &all.holds) {
            self.holds.entry(*screw).or_default().push(*by);
        }
        for (&screw, through) in &self.holds {
            let other = |by: &usize| self.items[*by].place != self.items[screw].place;
            if through.iter().any(other) {
                self.across.insert(screw);
                self.across_in.insert(self.in_part(screw));
            }
        }
        Ok(())
    }

    /// An item by its part and its number there: the same for each place of
    /// the part.
    fn in_part(&self, item: usize) -> (usize, usize) {
        (self.places[self.items[item].place].part, self.nth[item])
    }

    /// The heat inserts their iron does not reach, each once for its part.
    /// It is melted in before the part is mounted, so only its own part counts.
    fn inserts(&self) -> Vec<Finding> {
        let mut told = BTreeSet::new();
        (0..self.items.len())
            .filter(|i| self.items[*i].kind == Kind::Insert)
            .filter_map(|i| {
                let place = self.items[i].place;
                let by = |other: usize| self.items[other].place == place;
                let (by, blocked) = self.in_the_way(i, by)?;
                told.insert(self.in_part(i)).then_some(Finding {
                    stuck: Stuck::Insert(i),
                    by,
                    way: None,
                    blocked: Some(blocked),
                })
            })
            .collect()
    }

    /// What of the items `left` stands in the way of the tool of `item`, the
    /// nearest first, and how far the tool gets.
    fn in_the_way(
        &self,
        item: usize,
        left: impl Fn(usize) -> bool,
    ) -> Option<(Vec<usize>, Blocked)> {
        let all = self.reach.get(&item)?;
        let mut found: Vec<(usize, Blocked)> =
            all.iter().filter(|(by, _)| left(*by)).copied().collect();
        found.sort_by(|(x, a), (y, b)| a.free_mm.total_cmp(&b.free_mm).then(x.cmp(y)));
        let first = found.first()?.1;
        Some((found.into_iter().map(|(by, _)| by).collect(), first))
    }

    /// Notes what is stuck in the part at `p`: in the assembly it moves with
    /// the part.
    fn grown_in(&mut self, p: usize, findings: &[Finding]) {
        let part = self.places[p].part;
        for finding in findings {
            match finding.stuck {
                Stuck::Item(item) => {
                    self.grown.insert((part, self.nth[item]));
                }
                // What a screw holds that never comes out stays there too.
                Stuck::Screw(screw) => {
                    let held = self.holds.get(&screw).into_iter().flatten();
                    let held = held.chain([&screw]).map(|by| (part, self.nth[*by]));
                    self.grown.extend(held);
                }
                Stuck::Insert(_) | Stuck::Place(_) => {}
            }
        }
    }

    /// Takes `level` apart, with the fewest findings that let all of it come
    /// apart.
    fn solve(&mut self, level: &Level) -> Result<Apart, Waits> {
        let mut forced: Vec<Stuck> = Vec::new();
        let out = match self.run(level, &[], None, &mut forced) {
            Ok(out) => out,
            Err(End::Waits) => return Err(Waits),
            // It lets go of whatever is stuck, so it does not end so.
            Err(End::Stuck) => return Ok(Apart::default()),
        };
        // One mistake may have stopped several things. Whatever comes out
        // once the others do is no mistake of its own.
        let first = forced.len();
        for n in (0..first).rev() {
            if forced.len() < 2 {
                break;
            }
            let mut fewer = forced.clone();
            fewer.remove(n);
            match self.run(level, &fewer, Some(&[]), &mut Vec::new()) {
                Ok(_) => forced = fewer,
                Err(End::Stuck) => {}
                Err(End::Waits) => return Err(Waits),
            }
        }
        if forced.len() == first {
            return Ok(out);
        }
        match self.run(level, &[], Some(&forced), &mut Vec::new()) {
            Ok(fewest) => Ok(fewest),
            Err(End::Waits) => Err(Waits),
            // They were enough, so they are again.
            Err(End::Stuck) => Ok(out),
        }
    }

    /// The things of `level` as they are together at first.
    fn start(&self, level: &Level) -> Group {
        let of =
            |place: usize| (0..self.items.len()).filter(move |i| self.items[*i].place == place);
        match level {
            Level::Assembly => Group {
                // A part that is a sketch so far, or that holds only screws
                // into others, has nothing that moves.
                nodes: (0..self.places.len())
                    .map(|p| of(p).filter(|i| !self.across.contains(i)).collect())
                    .filter(|node: &Vec<usize>| !node.is_empty())
                    .collect(),
                screws: self.across.iter().copied().collect(),
                fine: false,
            },
            Level::Part(p) => {
                let own = of(*p).filter(|i| !self.across_in.contains(&self.in_part(*i)));
                self.fine(own.collect(), false)
            }
        }
    }

    /// `items` one by one: each part's bodies with what stays in them, each
    /// other bought part, and the screws.
    fn fine(&self, items: Vec<usize>, in_assembly: bool) -> Group {
        let mut whole: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        let (mut nodes, mut screws) = (Vec::new(), Vec::new());
        for i in items {
            let stays = in_assembly && self.grown.contains(&self.in_part(i));
            match self.items[i].kind {
                Kind::Screw if !stays => screws.push(i),
                Kind::Loose if !stays => nodes.push(vec![i]),
                _ => whole.entry(self.items[i].place).or_default().push(i),
            }
        }
        nodes.extend(whole.into_values());
        nodes.sort();
        Group {
            nodes,
            screws,
            fine: true,
        }
    }

    /// Takes `level` without `gone` apart. What is stuck is let go and noted
    /// in `forced`; with `allowed`, only what is in there may be.
    fn run(
        &mut self,
        level: &Level,
        gone: &[Stuck],
        allowed: Option<&[Stuck]>,
        forced: &mut Vec<Stuck>,
    ) -> Result<Apart, End> {
        let mut out = Apart::default();
        let mut whole = self.start(level);
        for stuck in gone {
            self.let_go(*stuck, &mut whole);
        }
        let mut open = vec![whole];
        let alone = matches!(level, Level::Part(_));
        while let Some(mut group) = open.pop() {
            loop {
                self.unscrew(&mut group, alone, &mut out);
                // What is left of one part was taken apart by itself.
                let one = group.nodes.len() < 2 || (!alone && self.parts_of(&group).len() < 2);
                if one && (!alone || group.screws.is_empty()) {
                    break;
                }
                if let Some((nodes, way)) = self.split(&group, alone)? {
                    let piece = self.cut(&mut group, &nodes);
                    self.note(&piece, way, &mut out);
                    if piece.nodes.len() > 1 {
                        open.push(piece);
                    }
                    continue;
                }
                if !group.fine {
                    let mut items: Vec<usize> = group.nodes.concat();
                    items.extend(&group.screws);
                    items.sort_unstable();
                    group = self.fine(items, true);
                    continue;
                }
                let may = |one: &Stuck| allowed.is_none_or(|allowed| allowed.contains(one));
                let mut candidates = self.candidates(&group, alone).into_iter();
                let stuck = candidates.find(may).ok_or(End::Stuck)?;
                out.findings.push(self.finding(stuck, &group)?);
                forced.push(stuck);
                // What came out with others may hold more of the same part.
                for group in open.iter_mut().chain([&mut group]) {
                    self.let_go(stuck, group);
                }
            }
        }
        out.findings.sort_by_key(|finding| finding.stuck);
        Ok(out)
    }

    /// The places of the things in `group`.
    fn places_of(&self, group: &Group) -> BTreeSet<usize> {
        let items = group.nodes.iter().flatten();
        items.map(|i| self.items[*i].place).collect()
    }

    /// The places whose parts are in `group`.
    fn parts_of(&self, group: &Group) -> BTreeSet<usize> {
        let own = group.nodes.iter().flat_map(|node| self.makes(node));
        own.map(|i| self.items[i].place).collect()
    }

    /// The items that say whose `node` is. A screw goes with what it sits in,
    /// so one that another part placed says nothing, unless there are only
    /// screws.
    fn makes(&self, node: &[usize]) -> Vec<usize> {
        let screw = |i: &usize| self.items[*i].kind == Kind::Screw;
        let only = node.iter().all(screw);
        node.iter().copied().filter(|i| only || !screw(i)).collect()
    }

    /// The node of `group` each item is in.
    fn node_of(&self, group: &Group) -> Vec<Option<usize>> {
        let mut node = vec![None; self.items.len()];
        for (n, items) in group.nodes.iter().enumerate() {
            for item in items {
                node[*item] = Some(n);
            }
        }
        node
    }

    /// Takes out every screw of `group` that comes out, and lets go of those
    /// that hold nothing together there. In a part `alone` every screw has to
    /// come out, also one that holds only its body.
    fn unscrew(&self, group: &mut Group, alone: bool, out: &mut Apart) {
        let node = self.node_of(group);
        if !alone {
            let screws = std::mem::take(&mut group.screws);
            for screw in screws {
                let held = self.held(screw, &node);
                match held.first() {
                    Some(home) if held.len() < 2 => group.nodes[*home].push(screw),
                    Some(_) => group.screws.push(screw),
                    None => {}
                }
            }
        }
        let mut left: Vec<bool> = node.iter().map(Option::is_some).collect();
        for screw in group.nodes.iter().flatten().chain(&group.screws) {
            left[*screw] = true;
        }
        let mut gone = Vec::new();
        // One that is out may free others, so until none is.
        loop {
            let before = gone.len();
            group.screws.retain(|screw| {
                let mut meets = self.reach.get(screw).into_iter().flatten();
                let stays = meets.any(|(by, _)| left[*by]);
                if !stays {
                    left[*screw] = false;
                    gone.push(*screw);
                }
                stays
            });
            if gone.len() == before {
                break;
            }
        }
        if !gone.is_empty() {
            gone.sort_unstable();
            out.steps.push(Step::Screws(gone));
        }
    }

    /// The nodes that `screw` holds together, of those `node` gives for each
    /// item. It is drawn in its own part, so it belongs there too.
    fn held(&self, screw: usize, node: &[Option<usize>]) -> BTreeSet<usize> {
        let through = self.holds.get(&screw).into_iter().flatten();
        let own = &self.bodies[self.items[screw].place];
        through.chain(own).filter_map(|item| node[*item]).collect()
    }

    /// The ways that may take something out of `group`.
    fn ways_of(&self, group: &Group) -> Vec<usize> {
        let places = self.places_of(group).into_iter();
        let own = places.flat_map(|place| &self.places[place].ways).copied();
        each_once((0..self.common).chain(own))
    }

    /// Which nodes of `group` stop which along `way`: for each node, those in
    /// its way, or bound to it by a screw.
    fn edges(&mut self, group: &Group, way: usize) -> Result<Edges, Waits> {
        let node = self.node_of(group);
        let places: Vec<usize> = self.places_of(group).into_iter().collect();
        let all = places.iter().enumerate();
        let pairs = all.flat_map(|(i, p)| places[i..].iter().map(move |q| (*p, *q)));
        // Whole parts do not move against themselves.
        let pairs = pairs.filter(|(p, q)| p != q || group.fine);
        let along = (self.known).along(self.ways, way, self.places.len(), pairs)?;
        let mut edges = vec![BTreeSet::new(); group.nodes.len()];
        let inside = along.inside.iter().filter(|_| group.fine);
        for (item, by) in along.between.iter().chain(inside) {
            if let (Some(a), Some(b)) = (node[*item], node[*by])
                && a != b
            {
                edges[a].insert(b);
            }
        }
        for screw in &group.screws {
            let held = self.held(*screw, &node);
            for a in &held {
                edges[*a].extend(held.iter().filter(|b| *b != a));
            }
        }
        Ok(edges)
    }

    /// The fewest nodes of `group` that leave the others as one, and the way
    /// they go. A single one on the first way that takes one is best, and the
    /// smallest part of those. The largest part stays, and in a part `alone`
    /// its bodies do: where they could leave, the rest leaves them the other
    /// way.
    fn split(&mut self, group: &Group, alone: bool) -> Result<Option<(Vec<usize>, usize)>, Waits> {
        let body = |n: usize| {
            let mut items = group.nodes[n].iter();
            items.any(|i| self.items[*i].kind == Kind::Body)
        };
        let size = |n: usize| self.places[self.items[group.nodes[n][0]].place].size;
        let mut starts: Vec<usize> = (0..group.nodes.len()).collect();
        starts.sort_by(|a, b| size(*a).total_cmp(&size(*b)).then(a.cmp(b)));
        let bodies = || starts.iter().copied().filter(|n| body(*n));
        let mut stays: BTreeSet<usize> = if alone {
            bodies().collect()
        } else {
            bodies().next_back().into_iter().collect()
        };
        // Something always stays, also where there is no body at all.
        if stays.is_empty() {
            stays.extend(starts.last());
        }
        starts.retain(|n| !stays.contains(n));
        // Nothing may leave, whatever the worker would say.
        if starts.is_empty() {
            return Ok(None);
        }
        let key = (group.clone(), alone);
        let mut tried = self.known.splits.remove(&key).unwrap_or_default();
        let ways = self.ways_of(group);
        while !tried.done && tried.ways < ways.len() {
            let way = ways[tried.ways];
            let edges = match self.edges(group, way) {
                Ok(edges) => edges,
                Err(waits) => {
                    self.known.splits.insert(key, tried);
                    return Err(waits);
                }
            };
            tried.ways += 1;
            if let Some(free) = starts.iter().find(|n| edges[**n].is_empty()) {
                tried.best = Some((vec![*free], way));
                tried.done = true;
                break;
            }
            for start in &starts {
                // All that has to come along with it.
                let mut along = BTreeSet::from([*start]);
                let mut next = vec![*start];
                while let Some(n) = next.pop() {
                    next.extend(edges[n].iter().filter(|b| along.insert(**b)));
                }
                let leaves = along.is_disjoint(&stays);
                let smaller = |(nodes, _): &(Vec<usize>, usize)| along.len() < nodes.len();
                if leaves && tried.best.as_ref().is_none_or(smaller) {
                    tried.best = Some((along.into_iter().collect(), way));
                }
            }
        }
        tried.done = true;
        let best = tried.best.clone();
        self.known.splits.insert(key, tried);
        Ok(best)
    }

    /// Takes the nodes `nodes` out of `group`, with the screws that hold them
    /// to each other.
    fn cut(&self, group: &mut Group, nodes: &[usize]) -> Group {
        let node = self.node_of(group);
        let (mut stay, mut go) = (Vec::new(), Vec::new());
        let screws = std::mem::take(&mut group.screws);
        let (along, left): (Vec<usize>, Vec<usize>) = screws
            .into_iter()
            .partition(|screw| self.held(*screw, &node).iter().any(|n| nodes.contains(n)));
        for (n, items) in std::mem::take(&mut group.nodes).into_iter().enumerate() {
            if nodes.contains(&n) {
                go.push(items);
            } else {
                stay.push(items);
            }
        }
        group.nodes = stay;
        group.screws = left;
        Group {
            nodes: go,
            screws: along,
            fine: group.fine,
        }
    }

    /// Notes that `piece` came out along `way`.
    fn note(&self, piece: &Group, way: usize, out: &mut Apart) {
        let items: Vec<usize> = piece.nodes.concat();
        let bodies: BTreeSet<usize> = (items.iter())
            .filter(|i| self.items[**i].kind == Kind::Body)
            .map(|i| self.items[*i].place)
            .collect();
        if bodies.is_empty() {
            out.steps
                .extend(items.into_iter().map(|item| Step::Item(item, way)));
        } else {
            let places = bodies.into_iter().collect();
            out.steps.push(Step::Places(places, way));
        }
    }

    /// What may be let go of in a `group` where nothing comes out, in the
    /// order to try: a screw first, since it may hold the rest, and one that
    /// what it holds covers before all, since that never comes off before it.
    /// Then the smallest thing.
    fn candidates(&self, group: &Group, alone: bool) -> Vec<Stuck> {
        let node = self.node_of(group);
        let mut screws: Vec<usize> = (group.screws.iter().copied())
            .filter(|screw| alone || self.across.contains(screw))
            .collect();
        screws.sort_by_cached_key(|screw| {
            let held = self.held(*screw, &node);
            let own = |i: usize| node[i].is_some_and(|n| held.contains(&n));
            (self.in_the_way(*screw, own).is_none(), *screw)
        });
        let mut out: Vec<Stuck> = screws.into_iter().map(Stuck::Screw).collect();
        if alone {
            let loose = |i: &&usize| self.items[**i].kind == Kind::Loose;
            let items = group.nodes.iter().flatten().filter(loose);
            out.extend(items.map(|i| Stuck::Item(*i)));
        } else {
            let mut places: Vec<usize> = self.parts_of(group).into_iter().collect();
            let size = |p: usize| self.places[p].size;
            places.sort_by(|p, q| size(*p).total_cmp(&size(*q)).then(p.cmp(q)));
            out.extend(places.into_iter().map(Stuck::Place));
        }
        out
    }

    /// What is in the way of `stuck` in `group`.
    fn finding(&mut self, stuck: Stuck, group: &Group) -> Result<Finding, Waits> {
        let own: BTreeSet<usize> = match stuck {
            Stuck::Place(place) => (0..self.items.len())
                .filter(|i| self.items[*i].place == place)
                .collect(),
            Stuck::Item(item) => BTreeSet::from([item]),
            Stuck::Screw(item) | Stuck::Insert(item) => {
                let node = self.node_of(group);
                let left = |i: usize| node[i].is_some() || group.screws.contains(&i);
                let (by, blocked) = self.in_the_way(item, left).unzip();
                return Ok(Finding {
                    stuck,
                    by: by.unwrap_or_default(),
                    way: None,
                    blocked,
                });
            }
        };
        self.stopped(stuck, &own, group)
    }

    /// What stops the items `own` in `group`, along the way with the fewest
    /// things in it, or the screws that hold them where nothing else does.
    fn stopped(
        &mut self,
        stuck: Stuck,
        own: &BTreeSet<usize>,
        group: &Group,
    ) -> Result<Finding, Waits> {
        let node = self.node_of(group);
        // What moves with it may be stopped too, and is no obstacle to it.
        let along: BTreeSet<usize> = (group.nodes.iter().enumerate())
            .filter(|(_, node)| self.makes(node).iter().any(|i| own.contains(i)))
            .map(|(n, _)| n)
            .collect();
        let mut best: Option<(Vec<usize>, usize)> = None;
        for way in self.ways_of(group) {
            self.edges(group, way)?;
            let stops = self.known.along.get(&way).into_iter();
            let by: BTreeSet<usize> = stops
                .flat_map(|along| along.between.iter().chain(&along.inside))
                .filter(|(item, by)| {
                    let with = |i: usize| node[i].map(|n| along.contains(&n));
                    with(*item) == Some(true) && with(*by) == Some(false) && !own.contains(by)
                })
                .map(|(_, by)| *by)
                .collect();
            if !by.is_empty()
                && best
                    .as_ref()
                    .is_none_or(|(least, _)| by.len() < least.len())
            {
                best = Some((by.into_iter().collect(), way));
            }
        }
        let (by, way) = best.unzip();
        Ok(Finding {
            stuck,
            by: by.unwrap_or_else(|| self.holding(own, group)),
            way,
            blocked: None,
        })
    }

    /// The screws of `group` that hold one of the items `own`.
    fn holding(&self, own: &BTreeSet<usize>, group: &Group) -> Vec<usize> {
        let node = self.node_of(group);
        let ours: BTreeSet<usize> = own.iter().filter_map(|i| node[*i]).collect();
        let screws = group.screws.iter().copied();
        screws
            .filter(|screw| !self.held(*screw, &node).is_disjoint(&ours))
            .collect()
    }

    /// Goes on as if `stuck` had come out of `group`, with the screws that
    /// sit in nothing else.
    fn let_go(&self, stuck: Stuck, group: &mut Group) {
        let gone = |i: usize| match stuck {
            Stuck::Insert(item) | Stuck::Screw(item) | Stuck::Item(item) => i == item,
            Stuck::Place(place) => self.items[i].place == place,
        };
        group.screws.retain(|i| !gone(*i));
        let screws = |node: &[usize]| node.iter().all(|i| self.items[*i].kind == Kind::Screw);
        group.nodes.retain_mut(|node| {
            let only = screws(node);
            node.retain(|i| !gone(*i));
            !node.is_empty() && (only || !screws(node))
        });
    }
}

#[cfg(test)]
mod tests;
