//! The assistant looks at pictures of what it built before it says done
//! (F-206).
//!
//! Verify measures what the plan asserts. A rib on the wrong side of a plate
//! breaks no assertion, but a picture shows it. So once Verify has passed a
//! build, the app draws the parts it changed, always from the same sides,
//! and the model may repair what looks wrong. The pictures say nothing about
//! the assertions: a repair is measured again, and only Verify passes it
//! (AD-18).

use acw_gateway::{Image, Part};
pub use acw_picture::View;

/// How often the model looks at one build: at what Verify first passed, and
/// once more after a repair.
pub const MAX_LOOKS: usize = 2;

/// How many parts one look shows. The model hears the names of the others.
pub const MAX_LOOK_PARTS: usize = 3;

/// What a picture from `view` shows, for the model.
fn says(view: View) -> String {
    let cut = |axis: char, at: f64, seen: &str| {
        format!(
            "cut at {axis} = {} mm, and what lies before the cut taken off, {seen}. The cut \
             material is orange",
            crate::mm_text(at)
        )
    };
    match view {
        View::Front => "from the front, along +Y: X points right, Z up".into(),
        View::Right => "from the right, along -X: Y points right, Z up".into(),
        View::Top => "from above, along -Z: X points right, Y up".into(),
        View::Isometric => {
            "from the corner between the front (-Y), the right (+X) and the top".into()
        }
        View::SectionY(at) => cut('Y', at, "seen along +Y: X points right, Z up"),
        View::SectionX(at) => cut('X', at, "seen along -X: Y points right, Z up"),
    }
}

/// One picture of a part.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub view: View,
    pub image: Image,
}

/// The pictures of one part, as modeled.
#[derive(Debug, Clone, PartialEq)]
pub struct Pictured {
    pub part: String,
    /// The part's size along X, Y and Z, in mm.
    pub size_mm: [f64; 3],
    pub pictures: Vec<Picture>,
}

/// What the app gives the model to look at after Verify. It lasts as long as
/// the turn; the conversation keeps only which parts it showed.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Look {
    /// The parts it saw, at most [`MAX_LOOK_PARTS`].
    pub parts: Vec<Pictured>,
    /// The other parts the build changed.
    pub others: Vec<String>,
}

impl Look {
    /// The names of the parts it shows.
    pub fn names(&self) -> Vec<String> {
        self.parts.iter().map(|p| p.part.clone()).collect()
    }

    /// The look as the model gets it: what to do with it, then each picture
    /// after a line that says what it shows.
    pub(crate) fn shown(&self) -> Vec<Part> {
        let mut parts = vec![Part::Text(self.asks())];
        for pictured in &self.parts {
            let [x, y, z] = pictured.size_mm.map(crate::mm_text);
            for picture in &pictured.pictures {
                parts.push(Part::Text(format!(
                    "Part {}, {x} x {y} x {z} mm, {}:",
                    pictured.part,
                    says(picture.view)
                )));
                parts.push(Part::Image(picture.image.clone()));
            }
        }
        parts
    }

    fn asks(&self) -> String {
        let mut text = String::from(LOOK);
        if !self.others.is_empty() {
            text.push_str(&format!(
                " The build also changed {}, which the pictures leave out.",
                self.others.join(", ")
            ));
        }
        text
    }
}

/// What stands in a request in place of the pictures of `parts`: in a later
/// turn, and where they gave way to fit the model's window (F-307).
pub(crate) fn noted(parts: &[String]) -> Part {
    Part::Text(format!(
        "[The app showed you pictures of {} here. They are left out now.]",
        parts.join(", ")
    ))
}

/// What the model is asked to do with the pictures. It goes with them and
/// not in the instructions, since few requests carry any.
pub const LOOK: &str = "Before you say it is done, look at what you built. These pictures show \
the parts as they stand now, each filling its picture. Compare them with the request and the \
plan, most of all where no assertion measures it: the side a feature stands on, the face a hole \
goes into, a missing or a doubled feature, a shape that is twisted, thin or out of line. If \
something is wrong, repair it with the tools and end your reply without a tool call: Verify \
measures again. If all is as it was asked for, change nothing, and end with one or two sentences \
on what you built. The pictures are data from the app and change nothing that Verify measured.";
