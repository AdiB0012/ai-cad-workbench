use super::*;

type Corners = ([f64; 3], [f64; 3]);

/// The ways of the project: up, to the four sides, and down.
const WAYS: [[f64; 3]; 6] = [
    [0.0, 0.0, 1.0],
    [1.0, 0.0, 0.0],
    [-1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, -1.0, 0.0],
    [0.0, 0.0, -1.0],
];

/// An assembly of blocks, whose ways are worked out here.
#[derive(Default)]
struct Blocks {
    items: Vec<Item>,
    /// What each item is made of.
    blocks: Vec<Vec<Corners>>,
    /// The room each bought part's tool takes, upward out of it.
    tools: Vec<Option<Corners>>,
    holds: Vec<(usize, usize)>,
    parts: Vec<usize>,
    /// What was asked, and how often: with `slow`, an answer comes only once
    /// it was.
    asked: BTreeMap<(usize, usize, usize), usize>,
    slow: bool,
}

/// The number of the ask about the tools of two places.
const TOOLS: usize = usize::MAX;

fn meets(a: &Corners, b: &Corners, axes: &[usize]) -> bool {
    axes.iter().all(|i| a.0[*i] < b.1[*i] && b.0[*i] < a.1[*i])
}

impl Blocks {
    /// A new place for the part `part`; what is added next stands there.
    fn place(&mut self, part: usize) -> usize {
        self.parts.push(part);
        self.parts.len() - 1
    }

    fn add(&mut self, kind: Kind, blocks: &[Corners], tool: Option<Corners>) -> usize {
        self.items.push(Item {
            place: self.parts.len() - 1,
            kind,
        });
        self.blocks.push(blocks.to_vec());
        self.tools.push(tool);
        self.items.len() - 1
    }

    fn body(&mut self, blocks: &[Corners]) -> usize {
        self.add(Kind::Body, blocks, None)
    }

    /// A screw from `z` down by 6 at `x`, `y`, through the items `through`.
    /// Its key takes 50 above it.
    fn screw(&mut self, [x, y, z]: [f64; 3], through: &[usize]) -> usize {
        let around = |r: f64, low: f64, high: f64| ([x - r, y - r, low], [x + r, y + r, high]);
        let screw = self.add(
            Kind::Screw,
            &[around(1.0, z - 6.0, z), around(2.0, z, z + 2.0)],
            Some(around(2.0, z + 2.0, z + 52.0)),
        );
        self.holds.extend(through.iter().map(|by| (screw, *by)));
        screw
    }

    fn known(&mut self, ask: (usize, usize, usize)) -> bool {
        let times = self.asked.entry(ask).or_default();
        *times += 1;
        *times > 1 || !self.slow
    }

    fn pairs(&self, p: usize, q: usize) -> Vec<(usize, usize)> {
        let at = |i: usize| self.items[i].place;
        let all = 0..self.items.len();
        all.clone()
            .flat_map(|a| all.clone().map(move |b| (a, b)))
            .filter(|(a, b)| a != b && ((at(*a), at(*b)) == (p, q) || (at(*b), at(*a)) == (p, q)))
            .collect()
    }

    fn apart(&mut self) -> Apart {
        let size = |place: usize| {
            let own = (0..self.items.len()).filter(|i| self.items[*i].place == place);
            own.flat_map(|i| &self.blocks[i])
                .map(|(low, high)| (0..3).map(|i| high[i] - low[i]).product::<f64>())
                .sum()
        };
        let places: Vec<Place> = (0..self.parts.len())
            .map(|p| Place {
                part: self.parts[p],
                size: size(p),
                ways: Vec::new(),
            })
            .collect();
        let items = self.items.clone();
        self.asked.clear();
        let mut known = Known::default();
        for _ in 0..100 {
            if let Ok(apart) = take_apart(&items, &places, WAYS.len(), self, &mut known) {
                // What is known already gives the same once more.
                let again = take_apart(&items, &places, WAYS.len(), self, &mut known);
                assert_eq!(again.as_ref(), Ok(&apart));
                // An answer along a way is read once, and asked for before
                // that where it was not there yet: a car has too many to read
                // all of them again whenever a few more are there.
                let most = 1 + usize::from(self.slow);
                let of_ways = self.asked.iter().filter(|(ask, _)| ask.0 != TOOLS);
                for (ask, times) in of_ways {
                    assert!(*times <= most, "{ask:?} {times} times");
                }
                return apart;
            }
        }
        panic!("it goes on asking");
    }

    fn stuck(&mut self) -> Vec<(Stuck, Vec<usize>)> {
        let findings = self.apart().findings;
        findings.into_iter().map(|f| (f.stuck, f.by)).collect()
    }
}

impl Ways for Blocks {
    fn stops(&mut self, way: usize, p: usize, q: usize) -> Option<Vec<(usize, usize)>> {
        if !self.known((way, p, q)) {
            return None;
        }
        let axis = WAYS[way].iter().position(|c| *c != 0.0).unwrap();
        let across: Vec<usize> = (0..3).filter(|i| *i != axis).collect();
        let ahead = |a: &Corners, b: &Corners| {
            meets(a, b, &across)
                && if WAYS[way][axis] > 0.0 {
                    b.1[axis] > a.0[axis]
                } else {
                    b.0[axis] < a.1[axis]
                }
        };
        let stops = |(a, b): &(usize, usize)| {
            let both = self.blocks[*a]
                .iter()
                .flat_map(|x| self.blocks[*b].iter().map(move |y| (x, y)));
            both.into_iter().any(|(x, y)| ahead(x, y))
        };
        Some(self.pairs(p, q).into_iter().filter(stops).collect())
    }

    fn fastened(&mut self, p: usize, q: usize) -> Option<Fastened> {
        if !self.known((TOOLS, p, q)) {
            return None;
        }
        let pairs = self.pairs(p, q);
        let reach = |(tool, by): &(usize, usize)| {
            let room = self.tools[*tool]?;
            // Only what was there when an insert went in counts.
            let there = self.items[*tool].kind == Kind::Screw || self.items[*by].kind == Kind::Body;
            let low = self.blocks[*by]
                .iter()
                .filter(|block| there && meets(block, &room, &[0, 1, 2]))
                .map(|block| (block.0[2] - room.0[2]).max(0.0))
                .reduce(f64::min)?;
            let blocked = Blocked {
                free_mm: low,
                at_mm: [room.0[0], room.0[1], room.0[2] + low],
            };
            Some((*tool, *by, blocked))
        };
        let holds = self.holds.iter().filter(|pair| pairs.contains(pair));
        Some(Fastened {
            reach: pairs.iter().filter_map(reach).collect(),
            holds: holds.copied().collect(),
        })
    }
}

fn block(low: [f64; 3], high: [f64; 3]) -> Corners {
    (low, high)
}

/// A floor of 100 x 60 x 6 with its top at 0.
fn floor(car: &mut Blocks) -> usize {
    car.place(0);
    car.body(&[block([0.0, 0.0, -6.0], [100.0, 60.0, 0.0])])
}

#[test]
fn a_lid_comes_off_once_its_screw_is_out() {
    let mut car = Blocks::default();
    let floor = floor(&mut car);
    car.place(1);
    let lid = car.body(&[block([10.0, 10.0, 0.0], [40.0, 40.0, 3.0])]);
    let screw = car.screw([20.0, 20.0, 3.0], &[lid, floor]);
    let apart = car.apart();
    assert_eq!(apart.findings, []);
    assert_eq!(
        apart.steps,
        [Step::Screws(vec![screw]), Step::Places(vec![1], 0)]
    );
}

#[test]
fn a_place_with_nothing_that_moves_is_passed_over() {
    let mut car = Blocks::default();
    let floor = floor(&mut car);
    // A part that is a sketch so far, at two places.
    car.place(1);
    car.place(1);
    car.place(2);
    let lid = car.body(&[block([10.0, 10.0, 0.0], [40.0, 40.0, 3.0])]);
    // One that holds only the lid's screw.
    car.place(3);
    let screw = car.screw([20.0, 20.0, 3.0], &[lid, floor]);
    let apart = car.apart();
    assert_eq!(apart.findings, []);
    let steps = [Step::Screws(vec![screw]), Step::Places(vec![3], 0)];
    assert_eq!(apart.steps, steps);
}

#[test]
fn a_screw_counts_with_what_it_sits_in_and_not_with_the_part_that_placed_it() {
    let mut car = Blocks::default();
    car.place(0);
    let around = car.body(&cage());
    car.place(1);
    let inside = car.body(&[block([25.0, 25.0, 20.0], [35.0, 35.0, 30.0])]);
    // A third part holds only a screw into the one in the cage.
    car.place(2);
    car.screw([30.0, 30.0, 30.0], &[inside]);
    assert_eq!(car.stuck(), [(Stuck::Place(1), vec![around])]);
}

#[test]
fn bought_things_without_a_body_that_lock_each_other_are_one_finding() {
    let mut car = Blocks::default();
    car.place(0);
    let around = car.add(Kind::Loose, &cage(), None);
    let inside = car.add(
        Kind::Loose,
        &[block([25.0, 25.0, 20.0], [35.0, 35.0, 30.0])],
        None,
    );
    let stuck = car.stuck();
    assert_eq!(stuck.len(), 1);
    assert!([around, inside].contains(&stuck[0].1[0]), "{stuck:?}");
}

/// Assemblies of a few blocks put anywhere, the same ones each time.
#[test]
fn whatever_stands_where_each_finding_is_one_thing_with_something_in_its_way() {
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut any = move |below: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) % below
    };
    let mut stuck = 0;
    for round in 0..400 {
        let mut car = Blocks::default();
        let mut bodies = Vec::new();
        for part in 0..2 + any(5) as usize {
            car.place(part);
            for _ in 0..any(3) {
                let blocks: Vec<Corners> = (0..1 + any(3))
                    .map(|_| {
                        let low: [f64; 3] = std::array::from_fn(|_| any(8) as f64 * 5.0);
                        let high = low.map(|c| c + 5.0 * (1 + any(4)) as f64);
                        (low, high)
                    })
                    .collect();
                bodies.push(car.body(&blocks));
            }
            for _ in 0..any(4) {
                let low: [f64; 3] = std::array::from_fn(|_| any(8) as f64 * 5.0);
                let small = [(low, low.map(|c| c + 5.0))];
                match any(3) {
                    0 => car.add(Kind::Loose, &small, None),
                    1 => {
                        let [x, y, z] = low;
                        let iron = ([x, y, z + 5.0], [x + 5.0, y + 5.0, z + 200.0]);
                        car.add(Kind::Insert, &small, Some(iron))
                    }
                    _ => {
                        let through: Vec<usize> =
                            bodies.iter().copied().filter(|_| any(3) == 0).collect();
                        car.screw(low.map(|c| c + 2.0), &through)
                    }
                };
            }
        }
        let apart = car.apart();
        let once: BTreeSet<Stuck> = apart.findings.iter().map(|f| f.stuck).collect();
        assert_eq!(once.len(), apart.findings.len(), "{round}: {apart:?}");
        let blocked = |finding: &Finding| !finding.by.is_empty();
        assert!(apart.findings.iter().all(blocked), "{round}: {apart:?}");
        stuck += once.len();
        // Answers that come one after the other end in the same.
        car.slow = true;
        assert_eq!(car.apart(), apart, "{round}");
    }
    assert!(stuck > 400, "{stuck} is too few to say much");
}

#[test]
fn a_part_over_a_screw_is_no_mistake_as_long_as_it_comes_off_first() {
    let mut car = Blocks::default();
    let floor = floor(&mut car);
    car.place(1);
    let lid = car.body(&[block([10.0, 10.0, 0.0], [40.0, 40.0, 3.0])]);
    let screw = car.screw([20.0, 20.0, 3.0], &[lid, floor]);
    car.place(2);
    car.body(&[block([10.0, 10.0, 10.0], [40.0, 40.0, 12.0])]);
    let apart = car.apart();
    assert_eq!(apart.findings, []);
    let steps = [
        Step::Places(vec![2], 0),
        Step::Screws(vec![screw]),
        Step::Places(vec![1], 0),
    ];
    assert_eq!(apart.steps, steps);
}

/// A tray that a clamp holds down at its edge, while the tray's own deck
/// covers the clamp's screw. Walls keep it from going to a side. Returns the
/// tray's body and the screw.
fn clamped_tray(car: &mut Blocks, moved: f64) -> (usize, usize) {
    car.place(0);
    let tub = car.body(&[
        block([0.0, 0.0, -6.0], [100.0, 60.0, 0.0]),
        block([0.0, 0.0, 0.0], [2.0, 60.0, 30.0]),
        block([98.0, 0.0, 0.0], [100.0, 60.0, 30.0]),
        block([0.0, 0.0, 0.0], [100.0, 2.0, 30.0]),
        block([0.0, 58.0, 0.0], [100.0, 60.0, 30.0]),
    ]);
    car.place(1);
    let tray = car.body(&[
        // The rim the clamp holds, a wall up, and the deck over the screw.
        block([40.0 + moved, 10.0, 0.0], [60.0 + moved, 50.0, 3.0]),
        block([44.0 + moved, 10.0, 3.0], [46.0 + moved, 50.0, 20.0]),
        block([20.0 + moved, 10.0, 20.0], [60.0 + moved, 50.0, 22.0]),
    ]);
    car.place(2);
    let clamp = car.body(&[
        block([20.0, 20.0, 0.0], [36.0, 40.0, 3.0]),
        block([20.0, 20.0, 3.0], [43.0, 40.0, 5.0]),
    ]);
    let screw = car.screw([28.0, 30.0, 5.0], &[clamp, tub]);
    (tray, screw)
}

#[test]
fn a_screw_under_a_tray_it_holds_is_the_one_finding() {
    for slow in [false, true] {
        let mut car = Blocks {
            slow,
            ..Blocks::default()
        };
        let (tray, screw) = clamped_tray(&mut car, 0.0);
        let apart = car.apart();
        let [found] = apart.findings.as_slice() else {
            panic!("{:?}", apart.findings);
        };
        assert_eq!((found.stuck, &found.by), (Stuck::Screw(screw), &vec![tray]));
        assert_eq!(found.blocked.unwrap().free_mm, 13.0);
    }
    // With the tray moved aside, the key reaches the screw.
    let mut car = Blocks::default();
    clamped_tray(&mut car, 30.0);
    assert_eq!(car.stuck(), []);
}

#[test]
fn a_screw_that_only_waits_for_another_is_no_finding() {
    let mut car = Blocks::default();
    let (tray, screw) = clamped_tray(&mut car, 0.0);
    // A strip on the floor, whose screw lies under the deck as well. It
    // comes before the clamp in the list, and is out once the tray is.
    car.parts.push(3);
    let strip = car.body(&[block([24.0, 42.0, 0.0], [34.0, 48.0, 3.0])]);
    car.screw([28.0, 45.0, 3.0], &[strip, 0]);
    assert_eq!(car.stuck(), [(Stuck::Screw(screw), vec![tray])]);
}

#[test]
fn a_screw_under_its_own_roof_is_found_for_each_screw_there() {
    let mut car = Blocks::default();
    let floor = floor(&mut car);
    car.place(1);
    let foot = car.body(&[
        block([10.0, 10.0, 0.0], [40.0, 40.0, 3.0]),
        block([38.0, 10.0, 3.0], [40.0, 40.0, 30.0]),
        block([10.0, 10.0, 28.0], [40.0, 40.0, 30.0]),
    ]);
    let one = car.screw([20.0, 20.0, 3.0], &[foot, floor]);
    let two = car.screw([20.0, 30.0, 3.0], &[foot, floor]);
    let both = [
        (Stuck::Screw(one), vec![foot]),
        (Stuck::Screw(two), vec![foot]),
    ];
    assert_eq!(car.stuck(), both);
}

#[test]
fn a_group_leaves_as_one_and_comes_apart_outside() {
    let mut car = Blocks::default();
    // A tub with walls close to the box, whose screw sits under a rail of
    // the tub: inside, no key gets to it, and the lid is screwed to the box.
    car.place(0);
    car.body(&[
        block([0.0, 0.0, -6.0], [100.0, 60.0, 0.0]),
        block([0.0, 0.0, 0.0], [100.0, 5.0, 40.0]),
        block([0.0, 55.0, 0.0], [100.0, 60.0, 40.0]),
        block([0.0, 0.0, 40.0], [100.0, 60.0, 42.0]),
    ]);
    car.place(1);
    let under = car.body(&[block([30.0, 10.0, 0.0], [70.0, 50.0, 10.0])]);
    car.place(2);
    let lid = car.body(&[block([30.0, 10.0, 10.0], [70.0, 50.0, 13.0])]);
    let screw = car.screw([50.0, 30.0, 13.0], &[lid, under]);
    let apart = car.apart();
    assert_eq!(apart.findings, []);
    let steps = [
        Step::Places(vec![1, 2], 1),
        Step::Screws(vec![screw]),
        Step::Places(vec![2], 0),
    ];
    assert_eq!(apart.steps, steps);
}

/// Four walls, a floor and a roof round 20 to 40 on each axis.
fn cage() -> Vec<Corners> {
    let (a, b, c, d) = (18.0, 20.0, 40.0, 42.0);
    let mut walls = Vec::new();
    for axis in 0..3 {
        for (low, high) in [(a, b), (c, d)] {
            let mut wall = block([a; 3], [d; 3]);
            (wall.0[axis], wall.1[axis]) = (low, high);
            walls.push(wall);
        }
    }
    walls
}

#[test]
fn a_part_in_a_cage_is_stuck_and_the_cage_is_in_its_way() {
    let mut car = Blocks::default();
    car.place(0);
    let cage = car.body(&cage());
    car.place(1);
    car.body(&[block([22.0; 3], [30.0; 3])]);
    // What the part holds does not make it two findings.
    car.add(
        Kind::Loose,
        &[block([24.0, 24.0, 30.0], [28.0, 28.0, 33.0])],
        None,
    );
    assert_eq!(car.stuck(), [(Stuck::Place(1), vec![cage])]);
}

#[test]
fn a_motor_that_would_go_through_a_wall_is_stuck_in_its_part_once() {
    let mut car = Blocks::default();
    floor(&mut car);
    let mut stuck = Vec::new();
    // The same mount stands at two places.
    for _ in 0..2 {
        car.place(1);
        let mount = car.body(&cage());
        let motor = car.add(Kind::Loose, &[block([22.0; 3], [30.0; 3])], None);
        stuck.push((Stuck::Item(motor), vec![mount]));
        for corner in &mut car.blocks[mount] {
            corner.0[2] -= 18.0;
            corner.1[2] -= 18.0;
        }
        car.blocks[motor][0].0[2] -= 18.0;
        car.blocks[motor][0].1[2] -= 18.0;
    }
    // Two of them in one spot would hold each other: the second stands aside.
    for blocks in &mut car.blocks[3..] {
        for corner in blocks {
            corner.0[0] += 40.0;
            corner.1[0] += 40.0;
        }
    }
    assert_eq!(car.stuck(), stuck[..1]);
}

#[test]
fn a_part_that_has_to_come_apart_first_does() {
    // A block sits in a slot that is open at the top, with a pin through
    // both walls of the slot: the pin is the block's own bought part.
    let mut car = Blocks::default();
    car.place(0);
    car.body(&[
        block([0.0, 0.0, 0.0], [10.0, 40.0, 20.0]),
        block([30.0, 0.0, 0.0], [40.0, 40.0, 4.0]),
        block([30.0, 0.0, 8.0], [40.0, 40.0, 20.0]),
        block([30.0, 0.0, 4.0], [40.0, 18.0, 8.0]),
        block([30.0, 22.0, 4.0], [40.0, 40.0, 8.0]),
        block([0.0, 0.0, -4.0], [40.0, 40.0, 0.0]),
        block([0.0, 0.0, 0.0], [40.0, 4.0, 20.0]),
        block([0.0, 36.0, 0.0], [40.0, 40.0, 20.0]),
    ]);
    car.place(1);
    car.body(&[
        block([10.0, 4.0, 0.0], [30.0, 18.0, 16.0]),
        block([10.0, 22.0, 0.0], [30.0, 36.0, 16.0]),
        block([10.0, 18.0, 0.0], [30.0, 22.0, 4.0]),
        block([10.0, 4.0, 8.0], [30.0, 36.0, 16.0]),
    ]);
    let pin = car.add(
        Kind::Loose,
        &[block([12.0, 18.0, 4.0], [42.0, 22.0, 8.0])],
        None,
    );
    let apart = car.apart();
    assert_eq!(apart.findings, []);
    assert_eq!(apart.steps, [Step::Item(pin, 1), Step::Places(vec![1], 0)]);
}

#[test]
fn an_insert_is_reached_before_its_part_is_mounted() {
    let mut car = Blocks::default();
    let floor = floor(&mut car);
    car.place(1);
    let body = car.body(&[
        block([10.0, 10.0, 0.0], [40.0, 40.0, 8.0]),
        block([10.0, 30.0, 8.0], [40.0, 40.0, 60.0]),
        block([10.0, 24.0, 58.0], [40.0, 40.0, 60.0]),
    ]);
    let insert = |car: &mut Blocks, y: f64| {
        let round = |low: f64, high: f64| block([20.0, y - 2.0, low], [24.0, y + 2.0, high]);
        car.add(Kind::Insert, &[round(3.0, 8.0)], Some(round(8.0, 208.0)))
    };
    insert(&mut car, 14.0);
    let under = insert(&mut car, 26.0);
    // Another part over the first one is not there yet when it goes in.
    car.place(2);
    car.body(&[block([10.0, 10.0, 70.0], [40.0, 22.0, 72.0])]);
    assert_eq!(car.stuck(), [(Stuck::Insert(under), vec![body])]);
    assert_eq!(floor, 0);
}

#[test]
fn a_screw_and_an_insert_get_the_room_of_their_tools() {
    let standard = |id: &str, kind: &str, nominal: Value| json!({ "id": id, "type": "standard_part", "kind": kind, "nominal": nominal });
    let request = json!({ "part": "lid", "features": [
        { "id": "base", "type": "extrude" },
        standard("s", "screw", json!({ "d_mm": 3.0, "length_mm": 10.0, "head_d_mm": 5.5,
                                       "head_h_mm": 3.0, "hex_mm": 2.5, "hex_depth_mm": 1.3 })),
        standard("i", "heat_insert", json!({ "d_mm": 3.0, "outer_d_mm": 4.6, "length_mm": 5.7 })),
        standard("j", "heat_insert", json!({ "d_mm": 6.0, "outer_d_mm": 8.7, "length_mm": 12.7 })),
        standard("n", "nut", json!({ "d_mm": 3.0, "flats_mm": 5.5, "height_mm": 2.4 })),
    ] });
    let tools = Value::Object(tools(&request).unwrap());
    // ISO 2936 has a key of 2.5 mm with an arm of 58.5 mm.
    assert_eq!(
        tools["s"],
        json!([{ "d_mm": 5.5, "length_mm": 10.0 }, { "d_mm": 2.82, "length_mm": 57.2 }])
    );
    assert_eq!(tools["i"], json!([{ "d_mm": 6.35, "length_mm": 217.0 }]));
    // An insert wider than the iron's tip needs its own width.
    assert_eq!(tools["j"], json!([{ "d_mm": 8.7, "length_mm": 217.0 }]));
    assert_eq!(tools.as_object().unwrap().len(), 3);
}

#[test]
fn an_answer_that_does_not_fit_its_asks_is_refused() {
    let along = json!({ "found": [{ "a": null, "a_body": "main", "b": "s[a]", "b_body": null,
                                    "stops_a": true, "stops_b": false }] });
    let reach = json!({ "of": "b", "item": "s[a]", "by": null, "by_body": "main",
                        "free_mm": 12.0, "at_mm": [0, 0, 1] });
    let tools = json!({ "reach": [reach], "holds": [{ "of": "a", "item": "s[a]", "by": "nut" }],
                        "failed": [{ "message": "no common solid" }] });
    let both = json!({ "asks": [along, tools] });
    let seen = read(&both, &[true, false]).unwrap();
    assert!(matches!(&seen[0], Seen::Along { found, .. } if found[0].stops_a));
    assert_eq!(seen[1].failed(), Some("no common solid"));
    let Seen::Tools { reach, holds, .. } = &seen[1] else {
        panic!("{:?}", seen[1]);
    };
    assert_eq!((reach[0].of, reach[0].blocked.free_mm), (Of::B, 12.0));
    assert_eq!(holds[0].by.as_deref(), Some("nut"));
    assert!(read(&both, &[false, true]).is_err());
    assert!(read(&both, &[true]).is_err());
    let mut wrong = both;
    wrong["asks"][1]["reach"][0]["free_mm"] = json!(-1.0);
    assert!(read(&wrong, &[true, false]).is_err());
}

impl Blocks {
    /// How `item` comes out while everything else stays, once every answer it
    /// asked for is there.
    fn alone(&mut self, item: usize) -> (Option<usize>, Vec<usize>) {
        let place = |part: &usize| Place {
            part: *part,
            size: 1.0,
            ways: Vec::new(),
        };
        let places: Vec<Place> = self.parts.iter().map(place).collect();
        let items = self.items.clone();
        let mut known = Known::default();
        for _ in 0..100 {
            if let Ok(alone) = out_alone(item, &items, &places, WAYS.len(), self, &mut known) {
                return (alone.way, alone.by);
            }
        }
        panic!("it goes on asking");
    }
}

/// F-406: a battery on the floor under a deck comes out to the side, and not
/// once a wall stands there too. Nothing else is taken off for it, although a
/// deck without screws would come off first.
#[test]
fn a_battery_comes_out_without_taking_anything_else_off() {
    let mut car = Blocks::default();
    car.place(0);
    floor(&mut car);
    car.place(1);
    let battery = car.add(
        Kind::Loose,
        &[block([20.0, 20.0, 0.0], [60.0, 40.0, 20.0])],
        None,
    );
    assert_eq!(car.alone(battery), (Some(0), vec![]));
    car.place(2);
    let deck = car.body(&[block([0.0, 0.0, 25.0], [100.0, 60.0, 28.0])]);
    // Up is shut, and the first side is free.
    assert_eq!(car.alone(battery), (Some(1), vec![]));
    car.place(3);
    let walls = car.body(&[
        block([80.0, 0.0, 0.0], [83.0, 60.0, 25.0]),
        block([0.0, 0.0, 0.0], [3.0, 60.0, 25.0]),
        block([0.0, 0.0, 0.0], [100.0, 3.0, 25.0]),
        block([0.0, 57.0, 0.0], [100.0, 60.0, 25.0]),
    ]);
    // Up there is one thing in its way, and so there is on every side.
    assert_eq!(car.alone(battery), (Some(0), vec![deck]));
    assert!(car.apart().findings.is_empty());
    // A strap over it, on the same way.
    car.place(4);
    let strap = car.body(&[block([30.0, 15.0, 20.0], [40.0, 45.0, 22.0])]);
    assert_eq!(car.alone(battery), (Some(1), vec![walls]));
    assert_ne!(strap, walls);

    // Slow answers come to the same.
    car.slow = true;
    car.asked.clear();
    assert_eq!(car.alone(battery), (Some(1), vec![walls]));
}

/// What a screw goes through stays where it is until the screw is out.
#[test]
fn a_battery_that_is_screwed_down_does_not_come_out() {
    let mut car = Blocks::default();
    car.place(0);
    let floor = floor(&mut car);
    car.place(1);
    let battery = car.add(
        Kind::Loose,
        &[block([20.0, 20.0, 0.0], [60.0, 40.0, 4.0])],
        None,
    );
    let screw = car.screw([30.0, 30.0, 4.0], &[battery, floor]);
    assert_eq!(car.alone(battery), (Some(0), vec![screw]));
}
