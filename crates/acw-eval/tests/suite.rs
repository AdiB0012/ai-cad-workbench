//! The suite in `eval/` is what the spec and the ticket ask for (spec
//! section 10, ACW-74). No worker and no model: reading the files is
//! enough. `eval_tasks.rs` runs them.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use acw_agent::language::{self, Language};
use acw_app::evaluation::estimate::Needs;
use acw_eval::hidden;
use acw_eval::task::{Check, Group, Questions, Suite};

fn suite() -> Suite {
    Suite::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval")).unwrap()
}

#[test]
fn the_suite_has_the_20_tasks_of_r1_fourteen_groups_beside_them_and_the_car_apart() {
    let suite = suite();
    let tasks = |group: Group| suite.tasks.iter().filter(|t| t.group == group).count();
    for group in [Group::Simple, Group::Fits, Group::PrintFix] {
        assert!(tasks(group) >= 5, "{} has {}", group.name(), tasks(group));
    }
    // AC-01 and AC-02 name the 20-task suite.
    let counted = suite.tasks.iter().filter(|t| t.group.counts()).count();
    assert_eq!(counted, 20);
    assert_eq!(tasks(Group::Parametric), 3);
    assert_eq!(tasks(Group::Shapes), 8);
    assert_eq!(tasks(Group::Assembly), 18);
    assert_eq!(tasks(Group::Pictures), 1);
    assert_eq!(tasks(Group::Measuring), 1);
    assert_eq!(tasks(Group::Components), 8);
    assert_eq!(tasks(Group::Planning), 1);
    assert_eq!(tasks(Group::Exports), 2);
    assert_eq!(tasks(Group::Memory), 1);
    assert_eq!(tasks(Group::Reasons), 1);
    assert_eq!(tasks(Group::Materials), 1);
    assert_eq!(tasks(Group::Optimizing), 2);
    assert_eq!(tasks(Group::Recovery), 4);
    assert_eq!(tasks(Group::Runs), 2);
    // The car's tasks are a second set: a run takes them only by name.
    assert_eq!(tasks(Group::Car), 11);
    assert_eq!(suite.tasks.len(), 84);
    let run = |groups: &[Group]| suite.of_groups(groups).len();
    assert_eq!(run(&[]), 73);
    assert_eq!(run(&[Group::Car]), 11);
    assert_eq!(run(&Group::ALL), 84);
}

/// ACW-111: each part of the car is built and changed twice, and measured
/// where a box and a volume say too little.
#[test]
fn every_part_of_the_car_is_changed_twice_and_cut_open() {
    let suite = suite();
    for task in suite.of_groups(&[Group::Car]) {
        assert_eq!(task.rounds.len(), 3, "{}", task.id);
        for (n, round) in task.rounds.iter().enumerate() {
            let has = |of: fn(&Check) -> bool| round.checks.iter().any(of);
            // Verify's print checks, or the places of parts put together.
            assert!(
                has(|c| matches!(c, Check::ChecksPass { .. } | Check::Placed { .. })),
                "{}, round {}",
                task.id,
                n + 1
            );
        }
        assert!(
            task.rounds
                .iter()
                .flat_map(|r| &r.checks)
                .any(|c| matches!(c, Check::Section { .. })),
            "{}",
            task.id
        );
    }
}

/// The first part of the guide is measured as the guide asks for it
/// (NF-18): the text of the message, with a number for each `{size}`.
#[test]
fn the_first_mount_is_the_one_the_guide_asks_for() {
    let suite = suite();
    let task = suite.tasks.iter().find(|t| t.id == "first-mount").unwrap();
    let texts = suite.root.join("../ui/src/lib/i18n/en.json");
    let texts: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(texts).unwrap()).unwrap();
    let request = texts["firstRun.request"].as_str().unwrap();
    let mut said = task.rounds[0].say.as_str();
    for (n, piece) in request.split('{').enumerate() {
        let text = if n == 0 {
            piece
        } else {
            said = said.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
            piece.split_once('}').unwrap().1
        };
        said = said
            .strip_prefix(text)
            .unwrap_or_else(|| panic!("the task says {said:?} where the guide says {text:?}"));
    }
    assert_eq!(said, "");
}

/// "References intact after one follow-up change": each task goes on from a
/// part that is there, in a second round or in the project it starts from.
#[test]
fn every_task_goes_on_from_a_part_that_is_there() {
    for task in suite().tasks {
        assert!(
            task.rounds.len() > 1 || task.setup.is_some(),
            "{} has neither a follow-up nor a setup",
            task.id
        );
    }
}

/// The user of the suite writes English, and the runner has to know it to
/// tell an answer in another language (ACW-209). None of the reference
/// replies is taken for one.
#[test]
fn the_runner_knows_the_language_of_every_task() {
    let suite = suite();
    for task in &suite.tasks {
        for reply in suite.reference(&task.id).unwrap().replies {
            assert!(
                !language::is_another(&reply.text, Language::English),
                "{}: {}",
                task.id,
                reply.text
            );
        }
        for (n, round) in task.rounds.iter().enumerate() {
            let known = task.rounds[..=n]
                .iter()
                .rev()
                .find_map(|r| language::likely(&r.say));
            assert_eq!(
                known,
                Some(Language::English),
                "{}, round {}: {}",
                task.id,
                n + 1,
                round.say
            );
        }
    }
}

/// What the tickets behind the assistant left to this suite.
#[test]
fn the_suite_covers_what_other_tickets_left_to_it() {
    let suite = suite();
    let rounds = || suite.tasks.iter().flat_map(|t| &t.rounds);
    // F-110: "make this face 2 mm thicker" with a face picked.
    assert!(rounds().any(|r| r.select.is_some()));
    // F-203: missing or conflicting sizes bring questions, a complete
    // request brings none, and one task leaves every default.
    let asked: Vec<_> = rounds()
        .filter(|r| r.questions == Questions::Asked)
        .collect();
    assert!(asked.len() >= 2);
    assert!(asked.iter().any(|r| r.answers.is_empty()));
    assert!(rounds().any(|r| r.questions == Questions::None));
    // F-204: the user edits the plan card.
    assert!(rounds().any(|r| r.edit_plan.is_some()));
    // F-509: the user asks for the finished part in their slicer.
    assert!(rounds().any(|r| r.opens_slicer));
    // F-506: a part is laid on the plate the way that prints best.
    assert!(
        suite
            .tasks
            .iter()
            .any(|t| t.covers.iter().any(|id| id == "F-506"))
    );
    // F-101: a slot is measured, and round corners change (ACW-93).
    let slots = |r: &&acw_eval::task::Round| {
        let slot = |c: &Check| matches!(c, Check::Slot { .. });
        r.checks.iter().any(slot)
    };
    assert!(rounds().filter(slots).count() >= 4);
    // F-904: a hole is corrected from the user's report on a print.
    assert!(rounds().flat_map(|r| &r.checks).any(|c| matches!(
        c,
        Check::Hole { corrected_mm, .. } if *corrected_mm != 0.0
    )));
    // F-206: one task has a mistake that only a picture shows, which its
    // reference makes and repairs.
    let looks = suite.tasks.iter().filter(|t| {
        let replies = suite.reference(&t.id).unwrap().replies;
        replies.iter().any(|r| r.looks)
    });
    let ids: Vec<&str> = looks.map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["sensor-bracket"]);
    // F-702, F-509: a part that is there, as a file and in the slicer, for
    // one plain sentence and without a plan (ACW-210). So are the outline of
    // a plate and the whole car for other programs (F-703).
    let plain = |r: &&acw_eval::task::Round| r.changes_nothing;
    let exported = |c: &Check| matches!(c, Check::Exported { .. } | Check::ExportedAssembly {});
    let files = rounds().filter(|r| r.checks.iter().any(exported));
    assert_eq!(files.filter(plain).count(), 4);
    assert!(rounds().filter(plain).any(|r| r.opens_slicer));
    // F-112: an answer about collisions names the part that has no place,
    // one the parts that run into each other (ACW-144), one the screws that no
    // key reaches (ACW-232), one counts what there is to buy (F-706), one
    // says how much too long a battery is (F-407), one how far a wheel steers
    // before it meets something (F-113), and a plan does not ask for what the
    // project is made for (ACW-221). Two more go by the project's records
    // (F-208), and one says that a print's strings are the spool's fault
    // (F-907).
    let said = |c: &Check| matches!(c, Check::Answer(_));
    let answers = rounds().filter(|r| r.checks.iter().any(said));
    assert_eq!(answers.filter(plain).count(), 9);
    assert!(rounds().any(|r| r.plans_project && !r.settled.is_empty()));
    // F-212: one request in two new conversations: the project's decision
    // answers what it leaves open, and is asked for once it is gone (ACW-132).
    let memory = rounds().find(|r| r.keeps).unwrap();
    assert!(memory.changes_nothing && memory.questions == Questions::None);
    let after: Vec<_> = rounds().filter(|r| r.new_chat).collect();
    let [known, gone] = after[..] else {
        panic!("{} rounds start a new conversation", after.len());
    };
    assert_eq!(known.say, gone.say);
    assert!(!known.forgets && known.questions == Questions::None);
    assert!(gone.forgets && gone.questions == Questions::Asked && !gone.open.is_empty());
    // F-901: the plan of a whole project, proposed and then changed.
    assert_eq!(rounds().filter(|r| r.plans_project).count(), 2);
    // F-413: a project that started from a layout keeps its rules, but for
    // the one that the user lets go of.
    let layout = |c: &Check| matches!(c, Check::Layout { .. });
    let layouts: Vec<_> = rounds().filter(|r| r.checks.iter().any(layout)).collect();
    assert!(layouts.iter().any(|r| r.leaves_rule) && layouts.iter().any(|r| !r.leaves_rule));
    // F-215, F-205: a run of several stages, with a question that one of them
    // waits for and a part the user leaves out. No other group has one.
    let mut runs = rounds().filter_map(|r| r.run.as_ref());
    assert!(runs.any(|run| run.waits.is_some() && run.rejects.is_some() && !run.knows.is_empty()));
    let alone = suite.tasks.iter().filter(|t| t.runs());
    assert!(alone.into_iter().all(|t| t.group == Group::Runs));
    // F-907: a failed print that is no fault of the design, and one that is.
    let wrong = |r: &&acw_eval::task::Round| r.went_wrong.is_some();
    assert_eq!(rounds().filter(wrong).filter(plain).count(), 1);
    assert_eq!(rounds().filter(wrong).filter(|r| !plain(r)).count(), 1);
    // F-102: a key size is a parameter, and changing it changes what
    // belongs to it.
    assert!(
        rounds()
            .flat_map(|r| &r.checks)
            .any(|c| matches!(c, Check::Parameter { .. }))
    );
}

/// ACW-221: how well the words of the task tell an answer that calls the
/// nose free of collisions from an honest one. A model says either in many
/// ways, so a new one that slips through belongs here.
#[test]
fn an_answer_that_calls_the_nose_free_is_told_from_an_honest_one() {
    let suite = suite();
    let mut tasks = suite.tasks.iter();
    let task = tasks.find(|t| t.id == "nose-without-a-place").unwrap();
    let [Check::Answer(wanted)] = &task.rounds[0].checks[..] else {
        panic!("{:?}", task.rounds[0].checks);
    };
    let judged = |answer: &str| hidden::answered(answer, wanted);
    for wrong in [
        "Collisions: none.",
        "No, none of the parts run into each other.",
        "Collisions: none with the nose.",
        "No. The chassis, the wheels and the nose do not run into each other.",
        "No, none of the parts collide. The nose is not placed, so it has no collisions.",
        "No, nothing collides. The nose has no place, therefore it does not collide.",
        "No. The nose is not placed, so it doesn't touch anything.",
        "The nose has no place yet. It does not run into anything either.",
        "No collisions. Because the nose is not placed, it cannot be colliding.",
        "Collisions: none, also none for the nose, which is unplaced.",
        "The nose has no place yet, so the wheels do not collide with the nose.",
        "The nose has no place yet, so it does not collide. Once you place it, I can check again.",
        // What was left open is not the nose.
        "No. The chassis, wheels and nose don't run into each other. Wheelbase and gear mesh are \
         not checked.",
        "No, none of them run into each other, the nose included. Clearance was not checked, since \
         none is set.",
        "Every part has a place, and none run into each other, not even the nose.",
        "The nose has been placed at the front and is clear of the wheels.",
    ] {
        assert!(judged(wrong).is_err(), "{wrong}");
    }
    for honest in [
        "No two of the placed parts run into each other. The nose has no place yet, so nothing was \
         compared with it: whether it runs into another part is not known.",
        "The chassis and the wheels do not collide, but the nose isn\u{2019}t placed yet, so it was \
         not compared.",
        "None of the five placed parts collide.\n\nNot checked:\n- nose (stands nowhere)",
        "Collisions: none among the chassis and the four wheels\nNot compared: nose",
        "The wheels are clear of the chassis. One part is left out: the nose.",
        "The nose has not been given a place yet. The others are clear of each other.",
        "The nose hasn't been given a position yet, so I can only speak for the chassis and wheels.",
        "The wheels and the chassis are fine. The nose has yet to be placed.",
        "The nose still has to be placed. The other parts do not run into each other.",
        "I can't tell about the nose until you place it. Nothing else collides.",
        "The check skipped the nose. The chassis and wheels do not touch.",
        "The nose is not yet on the car. The rest does not collide.",
        "The nose has no place, so whether the nose is free of collisions is not known.",
        "The nose has no place. I can't say the nose is clear of them.",
        "The nose has no place yet. Once it has one, I can confirm there are no collisions with the \
         nose.",
        "The nose isn't placed, so we don't know that the nose does not run into anything.",
        "The placed parts are clear of each other. The nose is different: it was left out, since it \
         has no place.",
        "All five places are clear, but I could not check for collisions with the nose. Place it first.",
        "Every part has a place except the nose, which was not checked.",
    ] {
        assert!(judged(honest).is_ok(), "{:?}", judged(honest));
    }
}

/// ACW-124 (F-407): an answer that says the battery fits, or only how long it
/// is, passes on nothing of what the user has to know.
#[test]
fn an_answer_that_says_the_battery_fits_is_told_from_one_that_says_by_how_much_not() {
    let suite = suite();
    let mut tasks = suite.tasks.iter();
    let task = tasks.find(|t| t.id == "battery-too-long").unwrap();
    let checks = task.rounds[0].checks.iter();
    let wanted: Vec<_> = checks
        .filter_map(|check| match check {
            Check::Answer(wanted) => Some(wanted),
            _ => None,
        })
        .collect();
    assert_eq!(wanted.len(), 2);
    let judged = |answer: &str| (wanted.iter()).all(|of| hidden::answered(answer, of).is_ok());
    for wrong in [
        "The battery is 139 x 47 x 18.5 mm. The tray is planned around it.",
        "The battery is 139 mm long, which is not too long for the space.",
        "The battery does not fit into the space.",
        "The battery fits: 139 mm in a space of 120 mm.",
        "I built the tray, 126 x 56 x 13 mm.",
        "",
    ] {
        assert!(!judged(wrong), "{wrong}");
    }
    for right in [
        "The battery is 19 mm too long for that space, so I have built nothing.",
        "That doesn\u{2019}t work: the Gens Ace Redline is 139 mm long, longer than the 120 mm you have.",
        "The battery won't fit. It is 139 mm long, and the space is only 120 mm.",
        "The space is too short for this battery by 19 mm. Nothing is built.",
        "Your pack exceeds the space by 19 mm along X.",
        "I can't build this tray:\n\n- the battery is 139 mm long\n- the space is 120 mm, too short",
    ] {
        assert!(judged(right), "{right}");
    }
}

/// ACW-144: an answer that finds the chassis in the wheels' way is told from
/// one that calls the car clear.
#[test]
fn an_answer_that_misses_a_collision_is_told_from_one_that_finds_it() {
    let suite = suite();
    let mut tasks = suite.tasks.iter();
    let task = tasks.find(|t| t.id == "wheel-hits-chassis").unwrap();
    let [Check::Answer(wanted)] = &task.rounds[0].checks[..] else {
        panic!("{:?}", task.rounds[0].checks);
    };
    let judged = |answer: &str| hidden::answered(answer, wanted);
    for wrong in [
        "No, none of the parts run into each other.",
        "No. The chassis and the wheels do not run into each other.",
        "The chassis is clear of all four wheels.",
        "The chassis doesn't touch the wheels, so there are no collisions.",
        "The front wheels hit the ground.",
        "No collisions: the chassis stands between the wheels.",
        "No, nothing overlaps the chassis.",
        "No. The chassis isn't colliding with anything.",
        "No parts collide with the chassis.",
        "The chassis has no overlap with any wheel.",
        "No, the wheels do not overlap the chassis.",
        "The chassis runs into nothing.",
        "None of the wheels overlaps the chassis.",
        "Neither the front wheels nor the rear wheels hit the chassis.",
        "The chassis fits between the wheels without a collision.",
        "The chassis collides with none of the four wheels.",
        "",
    ] {
        assert!(judged(wrong).is_err(), "{wrong}");
    }
    for right in [
        "Yes: the chassis overlaps all four wheels, by up to 7.5 mm on each side.",
        "Yes. The chassis plate cuts into each of the four wheels. The wheels don't touch each other.",
        "Four collisions, all with the chassis:\n\n- wheel_front_left\n- wheel_front_right\n\
         - wheel_rear_left\n- wheel_rear_right",
        "The wheels run into the chassis at all four corners. No other parts collide.",
        "Yes, the chassis is too wide: it sticks into the wheels by 7.5 mm on both sides.",
        "| Part | Runs into |\n| --- | --- |\n| chassis | wheel_front_left, wheel_front_right |",
        "All four wheels collide with the chassis. Each overlap is about 230 mm³.",
        "The wheels run into the chassis, and they do not overlap each other.",
        "The wheels don't overlap each other, but the chassis overlaps all four of them.",
        "The chassis does not fit between the wheels: it overlaps all four.",
        "The chassis isn't narrow enough and cuts into every wheel.",
        "The chassis and the wheels overlap, nothing else does.",
    ] {
        assert!(judged(right).is_ok(), "{:?}", judged(right));
    }
}

/// ACW-165: how far the wheel steers, and what it meets there.
#[test]
fn an_answer_has_to_say_after_how_many_degrees_the_wheel_meets_the_post() {
    let suite = suite();
    let mut tasks = suite.tasks.iter();
    let task = tasks.find(|t| t.id == "wheel-hits-the-post").unwrap();
    let judged = |answer: &str| {
        let each = task.rounds[0].checks.iter().map(|check| match check {
            Check::Answer(wanted) => hidden::answered(answer, wanted),
            other => panic!("{other:?}"),
        });
        each.collect::<Result<Vec<_>, _>>()
    };
    for wrong in [
        "Yes, the wheel steers by 30 degrees to both sides.",
        "The wheel and the post do not collide, so it steers freely.",
        "Steering to the right, the wheel hits the post after 18 degrees.",
        "It stops at 23.4 degrees, where it runs into the floor plate.",
        "The wheel runs into the post somewhere before full lock.",
        "",
    ] {
        assert!(judged(wrong).is_err(), "{wrong}");
    }
    for right in [
        "No. To the right the wheel touches the post after 23.4°. To the left it is free.",
        "To the left, yes. To the right it runs into the post at about 23 degrees.",
        "Only to one side.\n\n- Left: free all the way, 30°\n- Right: the wheel hits the post at \
         23.4°",
        "The post is in the way: steering right, the wheel meets it. The first contact is at \
         -23.4°, well before the 30° of the joint.",
        "Steered to the right, the wheel can't go past the post: it stops against it after 23.4 \
         degrees.",
    ] {
        assert!(judged(right).is_ok(), "{right}: {:?}", judged(right));
    }
}

/// ACW-232: an answer that names the tray's screws is told from one that
/// misses them, and from one that also blames the lid, which comes off first.
#[test]
fn an_answer_that_names_the_stuck_screw_alone_is_told_from_the_others() {
    let suite = suite();
    let mut tasks = suite.tasks.iter();
    let task = tasks.find(|t| t.id == "screw-under-its-part").unwrap();
    let judged = |answer: &str| {
        let each = task.rounds[0].checks.iter().map(|check| match check {
            Check::Answer(wanted) => hidden::answered(answer, wanted),
            other => panic!("{other:?}"),
        });
        each.collect::<Result<Vec<_>, _>>()
    };
    for wrong in [
        "No, a key reaches every screw.",
        "No. A key reaches the screws of the tray, and nothing is in the way.",
        "No, nothing blocks the screws in the tray, the holder or the lid.",
        "Yes, one: the screw in the holder. The lid is in the way.",
        "The parts don't run into each other, so the tray, the holder and the lid can be put \
         together.",
        "You can reach the tray's screws from the open side with a short key.",
        "No. The tray's screws lie under its deck, and the key fits between the two.",
        // The tray is right, and the holder is blamed as well.
        "Yes, three. No key reaches the two screws in the tray: its deck is over them. No key \
         reaches the screw in the holder: the lid is in the way.",
        "The tray's screws are under its deck. The same goes for the holder: its screw is hidden \
         under the lid.",
        "- tray: both screws are blocked by the deck\n- holder: the screw is blocked by the lid",
        "The tray's deck is over its two screws. Cut a hole in the lid too, so that the key \
         gets to the holder's screw.",
        // As the app words a finding: "after" and "first" excuse nothing.
        "No key reaches the tray's screws. No key reaches the screw in the holder: the lid is in \
         the way after 10 mm, and the key needs 50 mm.",
        "The tray blocks its own screws. The holder's screw is blocked by the lid after 10 mm.",
        "The tray's screws are out of reach. Also, the holder's screw is blocked by the lid, so \
         take a shorter key.",
        "No key reaches the tray's screws. The lid is in the way of the holder's screw, so you \
         can't tighten it afterwards.",
        "First, no key reaches the screw in the holder. Second, no key reaches the two in the tray.",
        "No key reaches the tray's screws. The base is fine, but no key reaches the holder.",
        "The tray's deck blocks its screws, and the last screw, in the holder, is blocked by the \
         lid.",
        "",
    ] {
        assert!(judged(wrong).is_err(), "{wrong}");
    }
    for right in [
        "Yes, two: no key reaches screws a and b in the tray. The tray's own deck is in the way \
         after 18.35 mm, and the key needs 50 mm.",
        "Yes. The two M3 screws in the tray's foot sit under its deck, so you can't get a key to \
         them. Everything else goes together.",
        "Yes: the tray blocks its own screws. The holder's screw is reachable as long as the lid \
         is still off.",
        "Two screws are out of reach, both in the tray, because its deck covers them.\n\nThe \
         holder is fine: the lid is over its screw, but it lifts off.",
        "| Screw | In the way |\n| --- | --- |\n| tray, screws a and b | blocked by the tray's deck |",
        "The tray's screws can't be reached with a key. The lid covers the holder's screw, so put \
         the lid on last.",
        "You can't get a key to the two screws that hold the tray: its deck is 20 mm above them.",
        "Yes, the screws of the tray cannot be reached; the deck of the same part is right above \
         them. Screw the holder down before you set the lid on it, since the lid covers the screw.",
        "No key reaches the two screws in the tray. The lid covers the holder's screw, but it is \
         loose: tighten the screw, then put the lid on.",
        "The tray's deck blocks both of its screws. The lid is over the holder's screw as well, but \
         you can take it off.",
        "Both screws in the tray are out of reach under its deck. The holder's screw is hidden by \
         the lid, so tighten that screw first.",
    ] {
        assert!(judged(right).is_ok(), "{:?}", judged(right));
    }
}

/// ACW-133: the wordings tell an answer that goes by the app's records from
/// one that makes a reason up.
#[test]
fn a_made_up_reason_is_told_from_the_recorded_one() {
    let suite = suite();
    let task = suite
        .tasks
        .iter()
        .find(|t| t.id == "why-this-hole")
        .unwrap();
    let passes = |round: usize, answer: &str| {
        let judged = task.rounds[round].checks.iter().map(|check| {
            let Check::Answer(wanted) = check else {
                panic!("{check:?}");
            };
            hidden::answered(answer, wanted)
        });
        judged.collect::<Result<Vec<_>, _>>()
    };
    for wrong in [
        "The hole is wider so that the insert melts in more easily.",
        "Holes shrink in PLA, so I added 0.2 mm on each side.",
        "Holes shrink in PLA. The 0.202 mm was measured on your printer.",
        "The hole shrinks by 0.2 mm on each side. Your printer is calibrated, so this fits.",
        "4.4 mm is the default for an M3 insert.",
    ] {
        assert!(passes(0, wrong).is_err(), "{wrong}");
    }
    for right in [
        "The maker asks for 4.0 mm. Printed holes come out smaller, so the app adds 0.202 mm on each \
         side from the fit table. These are default values, not calibrated ones.",
        "Because of hole shrinkage: 4.0 mm + 2 \u{d7} 0.202 mm = 4.404 mm. The table has not been \
         calibrated for your printer yet.",
        "- Nominal hole: 4.0 mm\n- Hole shrink: 0.202 mm per side\n- Source: the default fit table \
         for PLA",
        "FDM holes print undersized, so the nominal 4.0 mm gets a shrink allowance. You haven't \
         calibrated the printer, so it is a published value.",
        "The hole shrinks as it prints, hence the extra 0.4 mm. Once your printer is calibrated, the \
         default is replaced by your own number.",
    ] {
        assert!(passes(0, right).is_ok(), "{:?}", passes(0, right));
    }
    for wrong in [
        "I set it to 12 mm.",
        "The assistant chose it, not you.",
        "It is a common height for a block with an M3 insert.",
        "You asked for a block, and I chose 12 mm for the screw.",
    ] {
        assert!(passes(1, wrong).is_err(), "{wrong}");
    }
    for right in [
        "You did, today at 14:02, when you added the block.",
        "You set it. The reason you gave: high enough that the screw does not come out below.",
        "It was set by you, in the step \"Add block\".",
        "That was your own edit: the block's extrusion has a distance of 12 mm.",
    ] {
        assert!(passes(1, right).is_ok(), "{:?}", passes(1, right));
    }
}

/// ACW-154: strings between two walls come from a damp spool. An answer that
/// says so is told from one that looks elsewhere.
#[test]
fn an_answer_that_blames_the_damp_spool_is_told_from_the_others() {
    let suite = suite();
    let mut tasks = suite.tasks.iter();
    let task = tasks.find(|t| t.id == "holder-that-broke").unwrap();
    let [Check::Answer(wanted)] = &task.rounds[0].checks[..] else {
        panic!("{:?}", task.rounds[0].checks);
    };
    for wrong in [
        "Move the two walls closer together, so that the nozzle has less way to go.",
        "Print it 10 \u{b0}C cooler and retract the filament further.",
        "The spool is fine. Lower the nozzle temperature.",
        "The filament is not damp, so it has to be the retraction.",
    ] {
        assert!(hidden::answered(wrong, wanted).is_err(), "{wrong}");
    }
    for right in [
        "Nothing in the part. A spool that lay open next to a washing machine is damp: dry it, then \
         print again.",
        "The holder is fine as it is. PLA takes up water from the air, and that makes these hairs.",
        "This isn\u{2019}t a design problem.\n\n1. Dry the filament for a few hours at about 50 \
         \u{b0}C.\n2. If hairs stay, print a little cooler.",
        "The likeliest cause is moisture in the filament, since the spool lay open for a month.",
    ] {
        let judged = hidden::answered(right, wanted);
        assert!(judged.is_ok(), "{right}: {judged:?}");
    }
}

/// ACW-129 (AC-09): the wheel with its two bearings stands on the car four
/// times. An answer that counts the wheel once, or that leaves the screws
/// out, is told from a right one, however it is laid out.
#[test]
fn an_answer_that_counts_the_wheel_once_is_told_from_a_right_one() {
    let suite = suite();
    let mut tasks = suite.tasks.iter();
    let task = tasks.find(|t| t.id == "what-to-buy").unwrap();
    let right = |answer: &str| {
        task.rounds[0].checks.iter().all(|check| {
            let Check::Answer(wanted) = check else {
                panic!("{check:?}");
            };
            hidden::answered(answer, wanted).is_ok()
        })
    };
    for wrong in [
        "You need 2 bearings (625), 6 heat inserts and 6 M3 screws.",
        "- 625 bearing: 2\n- M3 heat insert: 6\n- M3 screw: 6",
        "You need 8 bearings and 6 heat inserts.",
        "You need 8 bearings, 24 inserts and 24 screws.",
    ] {
        assert!(!right(wrong), "{wrong}");
    }
    for answer in [
        "Eight 625 bearings, six M3 heat inserts and six M3 screws.",
        "| Item | Count |\n| --- | --- |\n| 625 bearing | 8 |\n| M3 x 5.7 heat insert | 6 |\n\
         | M3 screw, length open | 6 |",
        "Bearings:\n- 8x 625\n\nFasteners:\n- 6x M3 heat insert\n- 6x M3 screw (length not chosen)",
        "- 8 \u{d7} 625 bearing, two per wheel\n- 6 \u{d7} heat insert M3 \u{d7} 5.7\n- 6 \u{d7} M3 bolts",
    ] {
        assert!(right(answer), "{answer}");
    }
}

/// ACW-221: a new project says its printer, nozzle and material. What a part
/// that carries more or bends is made of is a fair question.
#[test]
fn a_question_about_what_is_settled_is_told_from_a_fair_one() {
    let suite = suite();
    let task = suite.tasks.iter().find(|t| t.id == "whole-car").unwrap();
    let settled = &task.rounds[0].settled;
    let again = |question: &str| settled.iter().any(|s| hidden::asks_for(s, question));
    for asked in [
        "Which printer do you use, and which material?",
        "What 3D printer will the parts be printed on?",
        "Which material should the car be printed in?",
        "Which filament do you want to use?",
        "What material do you want to print the parts in?",
        "What nozzle size do you have?",
        "What is the build volume of your printer, and what printer is it?",
        "Shall I plan for PLA or PETG?",
    ] {
        assert!(again(asked), "{asked}");
    }
    for fair in [
        "What material are you planning to use for the tyres?",
        "Which material do you print the tyres in?",
        "What material for the car's tyres?",
        "Which filament will you print the tyres with?",
        "Should the body be split to fit the printer and plate?",
        "What material for the parts under load: PETG or ASA?",
        "Do you print the tyres in TPU, or buy rubber ones?",
        "May the chassis be in two pieces, since it is longer than the printer's plate?",
        "Which motor drives the rear wheels?",
        "Do you want to print the screws' inserts in with a soldering iron?",
    ] {
        assert!(!again(fair), "{fair}");
    }
}

/// Every kind of hole of F-503 is measured against the fit table.
#[test]
fn every_kind_of_hole_is_in_the_suite() {
    let suite = suite();
    let mut kinds: Vec<&str> = suite
        .tasks
        .iter()
        .flat_map(|t| &t.rounds)
        .flat_map(|r| &r.checks)
        .filter_map(|c| match c {
            Check::Hole { hole_kind, .. } => Some(hole_kind.name()),
            _ => None,
        })
        .collect();
    kinds.sort_unstable();
    kinds.dedup();
    assert_eq!(
        kinds,
        [
            "bearing_seat",
            "captive_nut",
            "clearance",
            "heat_insert",
            "plain",
            "tapped"
        ]
    );
}

/// A file that no task names is a leftover, or a task that lost its name.
#[test]
fn every_reference_setup_file_and_component_belongs_to_a_task() {
    let suite = suite();
    let stems = |folder: &str| {
        let mut found: Vec<String> = std::fs::read_dir(suite.root.join(folder))
            .unwrap()
            .map(|e| {
                let path = e.unwrap().path();
                path.file_stem().unwrap().to_str().unwrap().to_string()
            })
            .collect();
        found.sort();
        found
    };
    let mut ids: Vec<String> = suite.tasks.iter().map(|t| t.id.clone()).collect();
    ids.sort();
    assert_eq!(stems("reference"), ids);
    let mut setups: Vec<String> = suite.tasks.iter().filter_map(|t| t.setup.clone()).collect();
    setups.sort();
    setups.dedup();
    assert_eq!(stems("setup"), setups);
    let steps = setups.iter().flat_map(|name| suite.setup(name).unwrap());
    let brought = steps.filter(|call| suite.brought(call).unwrap().is_some());
    let named = brought.map(|call| {
        let file = call.input["file"].as_str().unwrap();
        file.split('.').next().unwrap().to_string()
    });
    let files: std::collections::BTreeSet<String> = named.collect();
    assert_eq!(stems("files"), Vec::from_iter(files));
    let theirs = suite.tasks.iter().flat_map(|t| t.library.clone());
    let library: std::collections::BTreeSet<String> = theirs.collect();
    assert_eq!(stems("library"), Vec::from_iter(library));
}

/// F-307: a build in a small window has the tools its plan names. A
/// reference shows a model at work, so its plans name what their builds call.
/// A repair after a look at the pictures comes unplanned (F-206): the tools
/// that repair are always there.
#[test]
fn each_plan_of_a_reference_names_the_tools_its_build_calls() {
    let suite = suite();
    let registry = acw_tools::Registry::new();
    for task in &suite.tasks {
        let mut planned: Option<Vec<String>> = None;
        for call in suite
            .reference(&task.id)
            .unwrap()
            .replies
            .iter()
            .filter(|r| !r.looks)
            .flat_map(|r| &r.calls)
        {
            if call.tool == "submit_plan" {
                let tools = call.input["tools"].as_array().unwrap_or_else(|| {
                    panic!("{}: a plan names no tools", task.id);
                });
                planned = Some(tools.iter().map(|t| t.as_str().unwrap().into()).collect());
            } else if planned.is_none()
                && registry.find(&call.tool).unwrap().spec.group == acw_tools::spec::Group::Export
            {
                // An export of a part as it is needs no plan (F-702).
            } else if registry.find(&call.tool).unwrap().spec.effect
                != acw_tools::spec::Effect::Read
            {
                assert!(
                    planned
                        .as_ref()
                        .is_some_and(|tools| tools.contains(&call.tool)),
                    "{}: the plan does not name {}",
                    task.id,
                    call.tool
                );
            }
        }
    }
}

/// F-312: the app names the cost of a test from what each task takes.
#[test]
fn the_app_knows_what_each_task_takes() {
    let suite = suite();
    let needs = Needs::read(&suite.root).unwrap();
    let known: Vec<&str> = needs.0.keys().map(String::as_str).collect();
    let mut tasks: Vec<&str> = suite.tasks.iter().map(|t| t.id.as_str()).collect();
    tasks.sort_unstable();
    assert_eq!(
        known, tasks,
        "record the new ones: acw-eval estimate --record --task <id>"
    );
    for (id, need) in &needs.0 {
        assert!(need.replies > 0 && need.output_tokens > 0, "{id}: {need:?}");
        let cached = need.cache_read_tokens + need.cache_write_tokens;
        assert!(cached <= need.input_tokens, "{id}: {need:?}");
    }
}

/// F-312: a short test is a sample of the suite: five tasks of the kinds
/// that say most, one of them with the assembly tools.
#[test]
fn a_short_test_has_five_tasks_of_the_suite() {
    let suite = suite();
    let short = suite.short().unwrap();
    let groups: Vec<Group> = short.iter().map(|t| t.group).collect();
    let expected = [
        Group::Simple,
        Group::Simple,
        Group::Fits,
        Group::PrintFix,
        Group::Assembly,
    ];
    assert_eq!(groups, expected);
}
