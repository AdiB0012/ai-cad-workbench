//! `export@1` as glTF, for programs that make pictures (F-703): one part as
//! it was modeled, or every part where it stands.
//!
//! The core writes the file itself, from the meshes that the rebuilds left in
//! the project's cache for the window (architecture, "Caches and meshes"), so
//! a picture made of it looks like the app. Nothing is rebuilt that is kept.
//!
//! The whole assembly shows what was bought as well, such as a motor and its
//! screws, or its wheels would be missing. A file the user brought in stays
//! out, also of what the project may not pass on (F-709), and one part alone
//! is its own bodies, as in every other export.

use std::collections::BTreeMap;
use std::sync::Arc;

use acw_core::{ProjectState, display, gist, pieces, rebuild};
use acw_picture::gltf::{self, Color, Model, Piece, Stand};
use serde_json::{Map, Value, json};

use acw_core::rebuild::Build;

use super::{FileLabel, Gate, Placed, Request, export_error, is_imported};
use crate::envelope::{Outcome as Envelope, Warning};
use crate::error::{ErrorCode, ToolError};
use crate::references::license_warning;
use crate::tools::export::{Exported, Format, NOT_PLACED, VERSION_DIGITS};

/// The colours of the parts, which take turns by the part's number in the
/// project: those of the window's section view on a light ground, `--cut-0` to
/// `--cut-7` in `ui/src/app.css`. A test holds the two together.
const PARTS: [Color; 8] = [
    [0x12, 0xa5, 0x94],
    [0xe8, 0x74, 0x3a],
    [0x7a, 0x62, 0xd8],
    [0x5f, 0x9f, 0x1c],
    [0xe0, 0x7f, 0xae],
    [0xa8, 0x55, 0x10],
    [0x4a, 0xa3, 0xdf],
    [0xc9, 0x3a, 0x4a],
];

/// The colours of what was bought, by its kind: `--cut-screw` and so on.
const BOUGHT: [(&str, Color); 7] = [
    ("screw", [0x66, 0x70, 0x7f]),
    ("nut", [0xa3, 0xab, 0xb8]),
    ("heat_insert", [0xd9, 0xb0, 0x2c]),
    ("bearing", [0x5f, 0x86, 0xad]),
    ("shaft", [0x82, 0x8b, 0x99]),
    ("gear", [0xa8, 0x84, 0x57]),
    ("component", COMPONENT),
];
const COMPONENT: Color = [0x94, 0x8c, 0x80];

/// The name of the whole assembly's file, before its version, and of its
/// scene.
const ASSEMBLY: &str = "assembly";

/// A part to draw: its bodies and what stands in it, each a mesh in the
/// cache with its colour.
struct Drawn {
    build: Arc<Build>,
    name: String,
    color: Color,
    /// The bought parts of the features named here are drawn too.
    bought: Option<BTreeMap<String, Color>>,
}

impl Gate {
    /// `part` alone, or everything that is placed, as one glTF file.
    pub(super) fn export_gltf(
        &mut self,
        state: &ProjectState,
        part: Option<&str>,
    ) -> Result<Envelope, ToolError> {
        match part {
            Some(part) => self.part_as_gltf(state, part),
            None => self.assembly_as_gltf(state),
        }
    }

    fn part_as_gltf(&mut self, state: &ProjectState, part: &str) -> Result<Envelope, ToolError> {
        let build = match Self::request(state, part, &state.params().evaluate()) {
            Request::Made(build) => build,
            Request::Absent => return Err(super::no_part(part)),
            Request::Refused(err) => return Err(export_error(part, err)),
        };
        let label = FileLabel::of(state, part, &build);
        let drawn = Drawn {
            build,
            name: display::of_part(state, part),
            color: PARTS[number_of(state, part) % PARTS.len()],
            bought: None,
        };
        let files = self.meshes_of(part, &drawn)?;
        if files.is_empty() {
            return Err(ToolError::invalid("part", "the part has no body to export").in_part(part));
        }
        let title = drawn.name.clone();
        let models = [model(&drawn, &files)];
        let stands = [Stand::as_modeled(drawn.name.clone(), 0)];
        let stem = format!("{}-{}", label.name, label.version);
        self.saved(
            &title,
            &models,
            &stands,
            &stem,
            label.version,
            state,
            &[part],
        )
        .map_err(|err| err.in_part(part))
    }

    fn assembly_as_gltf(&mut self, state: &ProjectState) -> Result<Envelope, ToolError> {
        let values = state.params().evaluate();
        let names = display::of_parts(state);
        let mut bought: BTreeMap<String, BTreeMap<String, Color>> = BTreeMap::new();
        for kind in gist::bought(state, &values) {
            let known = BOUGHT.iter().find(|(name, _)| *name == kind.item.kind);
            let color = known.map_or(COMPONENT, |(_, color)| *color);
            for at in kind.at {
                bought.entry(at.part).or_default().insert(at.feature, color);
            }
        }
        // The parts that stand somewhere, each once, in the project's order.
        let mut parts: Vec<(&str, Drawn)> = Vec::new();
        for (number, part) in state.part_ids().enumerate() {
            if !state
                .placements()
                .any(|(_, placement)| placement.part == part)
            {
                continue;
            }
            let build = match Self::request(state, part, &values) {
                Request::Made(build) => build,
                Request::Absent => return Err(super::no_part(part)),
                Request::Refused(err) => return Err(export_error(part, err)),
            };
            let drawn = Drawn {
                build,
                name: names.get(part).cloned().unwrap_or_default(),
                color: PARTS[number % PARTS.len()],
                bought: Some(bought.remove(part).unwrap_or_default()),
            };
            parts.push((part, drawn));
        }
        // Side by side, where there are several workers (AD-12).
        let builds: Vec<&Build> = parts.iter().map(|(_, drawn)| &*drawn.build).collect();
        self.rebuild_all(&builds, &|_, err| err.is_none());

        let mut files = Vec::new();
        for (part, drawn) in &parts {
            files.push(self.meshes_of(part, drawn)?);
        }
        let (mut models, mut model_of) = (Vec::new(), BTreeMap::new());
        for ((part, drawn), files) in parts.iter().zip(&files) {
            // Sketches alone have nothing to show.
            if !files.is_empty() {
                model_of.insert(*part, models.len());
                models.push(model(drawn, files));
            }
        }
        let (mut stands, mut standing) = (Vec::new(), Vec::new());
        let mut left_out: Vec<String> = Vec::new();
        for (place, placed) in self.places(state) {
            let Some(placement) = state.placement(&place) else {
                continue;
            };
            let part = placement.part.as_str();
            // As the window calls it: the first place has the part's own id.
            let name = match names.get(part) {
                Some(name) if place == part => name.clone(),
                _ => place.clone(),
            };
            match (placed, model_of.get(part)) {
                (Placed::At(pose), Some(&model)) => {
                    standing.push(json!([place, parts_version(&parts, part), pose]));
                    stands.push(Stand {
                        name,
                        model,
                        rotation: pose.rotation,
                        move_mm: pose.move_mm,
                    });
                }
                (Placed::At(_), None) => {}
                (Placed::Waits | Placed::Nowhere(_), _) => left_out.push(place),
            }
        }
        if stands.is_empty() {
            return Err(ToolError::invalid(
                "part",
                "no part stands anywhere yet: name one, or place the parts with place_part",
            ));
        }
        // A piece of a split part stands where the whole one does (F-803).
        left_out.extend(
            state
                .part_ids()
                .filter(|part| pieces::whole(state, part).is_none())
                .filter(|part| !parts.iter().any(|(id, _)| id == part))
                .map(str::to_owned),
        );
        let colors: Vec<_> = models
            .iter()
            .map(|model| {
                json!([
                    model.name,
                    model.pieces.iter().map(|p| p.color).collect::<Vec<_>>()
                ])
            })
            .collect();
        let mut version = rebuild::sha256_hex(json!([standing, colors]).to_string().as_bytes());
        version.truncate(VERSION_DIGITS);
        let stem = format!("{ASSEMBLY}-{version}");
        let ids: Vec<&str> = parts.iter().map(|(part, _)| *part).collect();
        let mut outcome = self.saved(ASSEMBLY, &models, &stands, &stem, version, state, &ids)?;
        if !left_out.is_empty() {
            outcome
                .warnings
                .push(Warning::new(NOT_PLACED).saying(format!(
                "the file is without {}: a part is in it where it stands, and these stand nowhere",
                left_out.join(", ")
            )));
        }
        Ok(outcome)
    }

    /// The files with the meshes of `part`, each with its colour. The window
    /// may have cleared one that a kept rebuild names, so the part is rebuilt
    /// once for it.
    fn meshes_of(&mut self, part: &str, drawn: &Drawn) -> Result<Vec<(Vec<u8>, Color)>, ToolError> {
        let mut again = true;
        loop {
            let rebuilt = self
                .rebuild(&drawn.build)
                .map_err(|err| export_error(part, err))?;
            let mut files = Vec::new();
            let mut missing = None;
            for (body, color) in shown(&rebuilt, drawn) {
                match handle(body) {
                    Ok(handle) => match self.geometry.mesh(handle) {
                        Some(file) => files.push((file, color)),
                        None => missing = Some("its mesh is gone from the cache".to_owned()),
                    },
                    Err(why) => missing = Some(why),
                }
            }
            let Some(why) = missing else {
                return Ok(files);
            };
            if !again {
                return Err(ToolError::new(
                    ErrorCode::CheckFailed,
                    format!("{part} cannot be drawn: {why}"),
                )
                .in_part(part));
            }
            again = false;
            self.forget(drawn.build.key());
        }
    }

    /// Writes `models` at `stands` to `<stem>.glb` and says what it holds.
    #[allow(clippy::too_many_arguments)]
    fn saved(
        &mut self,
        title: &str,
        models: &[Model<'_>],
        stands: &[Stand],
        stem: &str,
        version: String,
        state: &ProjectState,
        parts: &[&str],
    ) -> Result<Envelope, ToolError> {
        let scene = gltf::glb(title, models, stands).ok_or_else(|| {
            ToolError::new(
                ErrorCode::CheckFailed,
                "a mesh in the project's cache cannot be read, or all of them are too large for \
                 one glTF file",
            )
        })?;
        let (file, bytes) =
            self.geometry
                .save_export(stem, Format::Glb.extension(), &scene.bytes)?;
        let mut outcome = Envelope::measured(&Exported {
            file,
            version,
            bytes,
            triangles: Some(scene.triangles),
            volume_mm3: None,
            outline: None,
        });
        outcome.affected = parts.iter().map(|part| (*part).to_owned()).collect();
        outcome
            .warnings
            .extend(parts.iter().filter_map(|part| license_warning(state, part)));
        Ok(outcome)
    }
}

/// The number of `part` in the project, as the window counts them for their
/// colours.
fn number_of(state: &ProjectState, part: &str) -> usize {
    state.part_ids().position(|id| id == part).unwrap_or(0)
}

fn parts_version<'p>(parts: &'p [(&str, Drawn)], part: &str) -> Option<&'p str> {
    let (_, drawn) = parts.iter().find(|(id, _)| *id == part)?;
    Some(drawn.build.version())
}

fn model<'f>(drawn: &Drawn, files: &'f [(Vec<u8>, Color)]) -> Model<'f> {
    Model {
        name: drawn.name.clone(),
        pieces: files
            .iter()
            .map(|(file, color)| Piece {
                file,
                color: *color,
            })
            .collect(),
    }
}

/// What of a rebuild is drawn, each body with its colour.
fn shown<'r>(rebuilt: &'r Value, drawn: &Drawn) -> Vec<(&'r Value, Color)> {
    let group = |name: &str| {
        let group = rebuilt.get(name).and_then(Value::as_object);
        group.into_iter().flat_map(Map::iter)
    };
    let bodies = group("bodies").map(|(_, body)| (body, drawn.color));
    let bought = group("standard_parts")
        .filter(|(_, one)| !is_imported(one))
        .filter_map(|(feature, one)| {
            let colors = drawn.bought.as_ref()?;
            Some((one, colors.get(feature).copied().unwrap_or(COMPONENT)))
        });
    bodies.chain(bought).collect()
}

/// The name of a body's mesh in the cache, or why it has none.
fn handle(body: &Value) -> Result<&str, String> {
    if let Some(why) = body.get("mesh_error").and_then(Value::as_str) {
        return Err(why.to_owned());
    }
    body.get("mesh")
        .and_then(|mesh| mesh.get("handle")?.as_str())
        .ok_or_else(|| "it has no mesh".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The colours in the window's style sheet, in its light theme.
    #[test]
    fn the_colours_are_those_of_the_section_view() {
        let css = include_str!("../../../../ui/src/app.css");
        let of = |name: &str| {
            let at = css.find(&format!("--cut-{name}: #")).unwrap();
            let hex = css[at..].split('#').nth(1).unwrap();
            [0, 2, 4].map(|n| u8::from_str_radix(&hex[n..n + 2], 16).unwrap())
        };
        for (number, color) in PARTS.iter().enumerate() {
            assert_eq!(*color, of(&number.to_string()), "part {number}");
        }
        assert!(!css.contains(&format!("--cut-{}:", PARTS.len())));
        for (kind, color) in BOUGHT {
            assert_eq!(color, of(kind), "{kind}");
        }
    }
}
