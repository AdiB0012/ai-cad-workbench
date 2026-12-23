//! Joints between two pieces, planned and built through the core on the
//! real geometry worker (F-507): `suggest_joints` and `add_joint` on cuts
//! of several forms.
//!
//! The tests need the geometry worker's Python in `ACW_PYTHON`, as those of
//! `rebuild.rs` do.

// Tests may unwrap (.claude/rules/rust.md).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use acw_core::transaction::NoJournal;
use acw_tools::{CommandPath, Confirmation, Context, Envelope, MemoryLog, Phase, Request, Sinks};
use common::open;
use serde_json::{Map, Value, json};

const AT: &str = "2026-12-23T10:00:00Z";

/// A project with one turn of the agent open, so each joint can be taken
/// back again.
struct Bench {
    path: CommandPath,
    agent: Context,
    log: MemoryLog,
    _scratch: tempfile::TempDir,
}

impl Bench {
    /// The golden bracket's project, made for PLA on a P1S, whose default
    /// fit table gives the clearances (sliding 0.2 mm).
    fn new() -> Self {
        let scratch = tempfile::tempdir().unwrap();
        let mut path = open("bracket", scratch.path());
        let target = json!({ "printer": "bambu-lab-p1s", "material": "pla" });
        let checked = path
            .registry()
            .check(&Context::user(), "set_target", &target)
            .unwrap();
        let confirmation = Confirmation::user_clicked(&checked);
        let targeted = path.hand(
            Request {
                tool: "set_target",
                input: &target,
                confirmation: Some(&confirmation),
                at: AT,
            },
            "Target",
            path.transactions().revision(),
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        );
        assert!(targeted.ok, "{targeted:?}");
        let agent = Context::agent(Phase::Act);
        let mut log = MemoryLog::default();
        path.begin(&agent, path.transactions().revision(), AT, &mut log)
            .unwrap();
        Self {
            path,
            agent,
            log,
            _scratch: scratch,
        }
    }

    fn run(&mut self, tool: &str, input: &Value) -> Envelope {
        self.path.call(
            &self.agent,
            Request {
                tool,
                input,
                confirmation: None,
                at: AT,
            },
            &mut self.log,
        )
    }

    fn call(&mut self, tool: &str, input: Value) -> Map<String, Value> {
        let envelope = self.run(tool, &input);
        assert!(envelope.ok, "{tool} {input}: {:?}", envelope.error);
        envelope.measure
    }

    /// Two parts, `<name>_a` and `<name>_b`, with the section `lines` and
    /// `long` mm long each, which meet on the plane x = 0.
    fn pieces(&mut self, name: &str, lines: &[Vec<[f64; 2]>], long: f64) {
        for (piece, direction) in [("a", "reverse"), ("b", "normal")] {
            let part = format!("{name}_{piece}");
            self.call("create_part", json!({ "part": part }));
            let entities: Vec<Value> = lines
                .iter()
                .enumerate()
                .flat_map(|(l, line)| {
                    line.iter()
                        .zip(line.iter().cycle().skip(1))
                        .enumerate()
                        .map(move |(i, (p, q))| {
                            json!({ "id": format!("l{l}_{i}"), "line": { "from_mm": p, "to_mm": q } })
                        })
                })
                .collect();
            self.call(
                "add_sketch",
                json!({ "part": part, "id": "section", "intent": "The section at the cut",
                    "on": { "plane": "YZ" }, "entities": entities }),
            );
            self.call(
                "add_extrude",
                json!({ "part": part, "id": "base", "intent": "One half", "profile": "section",
                    "distance_mm": long, "direction": direction, "operation": "new" }),
            );
        }
    }
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// A wing's section, 90 mm long and 9 mm thick.
fn wing() -> Vec<[f64; 2]> {
    let half = |up: f64| {
        (0..12).map(move |i| {
            let t = f64::from(i) / 12.0;
            let x = if up > 0.0 { t } else { 1.0 - t };
            [90.0 * x, up * 4.5 * (4.0 * x * (1.0 - x)).powf(0.6)]
        })
    };
    half(1.0).chain(half(-1.0)).collect()
}

fn sections() -> Vec<(&'static str, Vec<Vec<[f64; 2]>>)> {
    vec![
        ("plate", vec![rect(-45.0, 0.0, 45.0, 6.0)]),
        ("thin", vec![rect(-45.0, 0.0, 45.0, 2.0)]),
        ("block", vec![rect(-40.0, 0.0, 40.0, 40.0)]),
        (
            "box",
            vec![rect(-45.0, 0.0, 45.0, 60.0), rect(-42.6, 2.4, 42.6, 57.6)],
        ),
        (
            "tub",
            vec![vec![
                [-45.0, 0.0],
                [45.0, 0.0],
                [45.0, 40.0],
                [42.0, 40.0],
                [42.0, 3.0],
                [-42.0, 3.0],
                [-42.0, 40.0],
                [-45.0, 40.0],
            ]],
        ),
        ("wing", vec![wing()]),
    ]
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn scratch() {
    let mut bench = Bench::new();
    let dump = std::env::var_os("JOINT_DUMP").map(std::path::PathBuf::from);
    for (name, lines) in sections() {
        bench.pieces(name, &lines, 60.0);
        let a = json!({ "part": format!("{name}_a"), "face": "base.start" });
        let b = json!({ "part": format!("{name}_b"), "face": "base.start" });
        let start = std::time::Instant::now();
        let found = bench.call("suggest_joints", json!({ "a": a, "b": b }));
        println!(
            "== {name}: t {} L {} in place {} ({} ms)",
            found["thickness_mm"],
            found["length_mm"],
            found["in_place"],
            start.elapsed().as_millis()
        );
        for joint in found["joints"].as_array().unwrap() {
            let kind = joint["kind"].as_str().unwrap();
            println!(
                "  {kind}{}: {} {} count {} adds {}",
                if joint["recommended"] == true {
                    " *"
                } else {
                    ""
                },
                joint["fits"],
                joint["why_not"],
                joint["count"],
                joint["adds_mm"]
            );
            if joint["fits"] != true {
                continue;
            }
            let start = std::time::Instant::now();
            let made = bench.run(
                "add_joint",
                &json!({ "id": "j", "intent": "Joins the halves", "a": a, "b": b, "kind": kind }),
            );
            if !made.ok {
                println!("    FAILED {:?}", made.error);
                continue;
            }
            println!(
                "    {} ms {} {:?}",
                start.elapsed().as_millis(),
                Value::Object(made.measure.clone()),
                made.warnings.iter().map(|w| &w.code).collect::<Vec<_>>()
            );
            if let Some(dir) = &dump {
                let state = bench.path.transactions().view();
                for piece in ["a", "b"] {
                    let part = format!("{name}_{piece}");
                    let build =
                        acw_core::rebuild::part_build(state, &part, &state.params().evaluate())
                            .unwrap()
                            .unwrap();
                    std::fs::write(
                        dir.join(format!("{name}-{kind}-{piece}.json")),
                        serde_json::to_string_pretty(&build.request).unwrap(),
                    )
                    .unwrap();
                }
            }
            bench
                .path
                .step_back(&bench.agent, AT, &mut bench.log)
                .unwrap();
        }
    }
}
