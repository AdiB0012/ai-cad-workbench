//! Parts as one glTF 2.0 file for other programs (F-703): binary (`.glb`),
//! with everything in the one file (Khronos Group, "glTF 2.0 Specification",
//! ISO/IEC 12113).
//!
//! It holds the meshes that the viewport shows, so a render looks like the
//! app. A glTF counts in metres, has Y up and its front on +Z, and a project
//! counts in millimetres, has Z up and its front on -Y: the node everything
//! hangs on turns and shrinks it, and every number below stays the project's.
//!
//! A part that stands in several places is in the file once, and each place
//! is a node of its own with the part's name. The same parts give the same
//! bytes (NF-09).

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::mesh::{self, Mesh, Point};

/// A colour as a screen names it: red, green and blue of sRGB.
pub type Color = [u8; 3];

/// Some triangles of a part: the bytes of their mesh file, and their colour.
#[derive(Debug, Clone, Copy)]
pub struct Piece<'a> {
    pub file: &'a [u8],
    pub color: Color,
}

/// A part, with all that is drawn of it.
#[derive(Debug, Clone)]
pub struct Model<'a> {
    pub name: String,
    pub pieces: Vec<Piece<'a>>,
}

/// One place where a part stands: a point `p` of it is at
/// `rotation * p + move_mm`.
#[derive(Debug, Clone, PartialEq)]
pub struct Stand {
    pub name: String,
    /// Which of the models it is, by its number.
    pub model: usize,
    /// The rows of the rotation matrix.
    pub rotation: [[f64; 3]; 3],
    pub move_mm: [f64; 3],
}

/// A finished file.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub bytes: Vec<u8>,
    /// How many triangles a program draws of it: those of a part count for
    /// each of its places.
    pub triangles: u64,
}

/// From a project's millimetres with Z up to metres with Y up. Column after
/// column, as glTF writes a matrix.
const TO_METRES: [f64; 16] = [
    0.001, 0.0, 0.0, 0.0, //
    0.0, 0.0, -0.001, 0.0, //
    0.0, 0.001, 0.0, 0.0, //
    0.0, 0.0, 0.0, 1.0,
];
/// How dull a surface is, from 0 for a mirror to 1: printed plastic.
const ROUGHNESS: f64 = 0.7;

/// The numbers glTF has for the kinds of what a buffer holds.
const FLOAT: u32 = 5126;
const UNSIGNED_INT: u32 = 5125;
const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;

/// `models` at `stands`, as one file whose scene is called `title`. `None`
/// when a mesh cannot be read, since a part without a piece would mislead, and
/// when all of them are more than the format holds, 4 GB.
pub fn glb(title: &str, models: &[Model<'_>], stands: &[Stand]) -> Option<Scene> {
    let mut file = File::default();
    let mut triangles = Vec::new();
    for model in models {
        let mut drawn = Vec::new();
        let mut count = 0;
        for piece in &model.pieces {
            let mesh = mesh::read(piece.file)?;
            if let Some((primitive, many)) = file.primitive(&mesh, piece.color) {
                drawn.push(primitive);
                count += many;
            }
        }
        triangles.push(count);
        // A mesh without a primitive is none.
        if drawn.is_empty() {
            return None;
        }
        file.meshes
            .push(json!({ "name": model.name, "primitives": drawn }));
    }
    let mut nodes = vec![json!({
        "name": title,
        "matrix": TO_METRES,
        "children": (1..=stands.len()).collect::<Vec<_>>(),
    })];
    let mut whole = 0;
    for stand in stands {
        whole += triangles.get(stand.model)?;
        let mut node = Map::new();
        node.insert("name".into(), json!(stand.name));
        node.insert("mesh".into(), json!(stand.model));
        // The matrix that moves nothing is left out, as glTF asks.
        let matrix = column_by_column(stand);
        if matrix != column_by_column(&Stand::as_modeled(String::new(), 0)) {
            node.insert("matrix".into(), json!(matrix));
        }
        nodes.push(Value::Object(node));
    }
    Some(Scene {
        bytes: file.finished(title, &nodes)?,
        triangles: whole,
    })
}

impl Stand {
    /// The model number `model` where it was modeled.
    pub fn as_modeled(name: String, model: usize) -> Self {
        Self {
            name,
            model,
            rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            move_mm: [0.0; 3],
        }
    }
}

fn column_by_column(stand: &Stand) -> [f64; 16] {
    let mut matrix = [0.0; 16];
    for column in 0..3 {
        for row in 0..3 {
            matrix[column * 4 + row] = stand.rotation[row][column] + 0.0;
        }
        matrix[12 + column] = stand.move_mm[column] + 0.0;
    }
    matrix[15] = 1.0;
    matrix
}

/// What the file holds so far.
#[derive(Default)]
struct File {
    meshes: Vec<Value>,
    materials: Vec<Value>,
    /// The number of the material in each colour.
    colors: BTreeMap<Color, usize>,
    accessors: Vec<Value>,
    views: Vec<Value>,
    bytes: Vec<u8>,
}

impl File {
    /// `mesh` in `color`, with the number of its triangles. `None` for one
    /// that has none.
    fn primitive(&mut self, mesh: &Mesh, color: Color) -> Option<(Value, u64)> {
        // A corner that comes twice leaves a line, and nothing to draw.
        let corners: Vec<&[usize; 3]> = mesh
            .triangles
            .iter()
            .filter(|[a, b, c]| a != b && b != c && c != a)
            .collect();
        if corners.is_empty() {
            return None;
        }
        let mut low = [f32::INFINITY; 3];
        let mut high = [f32::NEG_INFINITY; 3];
        let mut points = Vec::with_capacity(mesh.points.len() * 12);
        for point in &mesh.points {
            for (i, along) in single(*point).into_iter().enumerate() {
                low[i] = low[i].min(along);
                high[i] = high[i].max(along);
                points.extend(along.to_le_bytes());
            }
        }
        let normals: Vec<u8> = directions(mesh)
            .into_iter()
            .flat_map(single)
            .flat_map(f32::to_le_bytes)
            .collect();
        let numbers: Vec<u8> = corners
            .iter()
            .copied()
            .flatten()
            .flat_map(|corner| number(*corner).to_le_bytes())
            .collect();
        let many = mesh.points.len();
        let position = self.accessor(&points, ARRAY_BUFFER, FLOAT, "VEC3", many);
        // Only the box of the points is asked for, as the numbers the file
        // holds.
        self.accessors[position]["min"] = json!(low.map(f64::from));
        self.accessors[position]["max"] = json!(high.map(f64::from));
        let normal = self.accessor(&normals, ARRAY_BUFFER, FLOAT, "VEC3", many);
        let indices = self.accessor(
            &numbers,
            ELEMENT_ARRAY_BUFFER,
            UNSIGNED_INT,
            "SCALAR",
            corners.len() * 3,
        );
        let primitive = json!({
            "attributes": { "POSITION": position, "NORMAL": normal },
            "indices": indices,
            "material": self.material(color),
        });
        Some((primitive, corners.len() as u64))
    }

    /// The number of the accessor of `count` things in `bytes`, which are
    /// added to the buffer.
    fn accessor(
        &mut self,
        bytes: &[u8],
        target: u32,
        component: u32,
        kind: &str,
        count: usize,
    ) -> usize {
        self.views.push(json!({
            "buffer": 0,
            "byteOffset": self.bytes.len(),
            "byteLength": bytes.len(),
            "target": target,
        }));
        // Every number has 4 bytes, so all of it lies where glTF wants it.
        self.bytes.extend_from_slice(bytes);
        self.accessors.push(json!({
            "bufferView": self.views.len() - 1,
            "componentType": component,
            "count": count,
            "type": kind,
        }));
        self.accessors.len() - 1
    }

    fn material(&mut self, color: Color) -> usize {
        if let Some(known) = self.colors.get(&color) {
            return *known;
        }
        let [red, green, blue] = color.map(linear);
        self.materials.push(json!({
            "pbrMetallicRoughness": {
                "baseColorFactor": [red, green, blue, 1.0],
                "metallicFactor": 0.0,
                "roughnessFactor": ROUGHNESS,
            },
        }));
        let number = self.materials.len() - 1;
        self.colors.insert(color, number);
        number
    }

    /// The file with `nodes`, the first of which holds all others.
    fn finished(self, title: &str, nodes: &[Value]) -> Option<Vec<u8>> {
        let mut described = json!({
            "asset": { "version": "2.0", "generator": "AI CAD Workbench" },
            "scene": 0,
            "scenes": [{ "name": title, "nodes": [0] }],
            "nodes": nodes,
            "meshes": self.meshes,
            "materials": self.materials,
            "accessors": self.accessors,
            "bufferViews": self.views,
            "buffers": [{ "byteLength": self.bytes.len() }],
        })
        .to_string()
        .into_bytes();
        // Each chunk is as long as a whole number of words.
        while !described.len().is_multiple_of(4) {
            described.push(b' ');
        }
        let whole = 12 + 8 + described.len() + 8 + self.bytes.len();
        let word = |length: usize| Some(u32::try_from(length).ok()?.to_le_bytes());
        let mut file = Vec::with_capacity(whole);
        file.extend_from_slice(b"glTF");
        file.extend_from_slice(&2_u32.to_le_bytes());
        file.extend_from_slice(&word(whole)?);
        file.extend_from_slice(&word(described.len())?);
        file.extend_from_slice(b"JSON");
        file.extend_from_slice(&described);
        file.extend_from_slice(&word(self.bytes.len())?);
        file.extend_from_slice(b"BIN\0");
        file.extend_from_slice(&self.bytes);
        Some(file)
    }
}

/// `point` in the numbers of the file. They came from such numbers.
#[allow(clippy::cast_possible_truncation)]
fn single(point: Point) -> [f32; 3] {
    // Adding 0.0 turns a negative zero into zero.
    point.map(|along| along as f32 + 0.0)
}

/// The number of a point, which a mesh file writes in as many bytes.
#[allow(clippy::cast_possible_truncation)]
fn number(corner: usize) -> u32 {
    corner as u32
}

/// The way out of the surface at each point of `mesh`, one long. Where the
/// file has none, such as at the tip of a cone, it is that of the triangles
/// there.
fn directions(mesh: &Mesh) -> Vec<Point> {
    let mut out: Vec<Option<Point>> = mesh.normals.iter().map(|normal| unit(*normal)).collect();
    if out.iter().any(Option::is_none) {
        let mut around = vec![[0.0; 3]; out.len()];
        for &[a, b, c] in &mesh.triangles {
            let [a_at, b_at, c_at] = [a, b, c].map(|corner| mesh.points[corner]);
            let across = cross(less(b_at, a_at), less(c_at, a_at));
            for corner in [a, b, c] {
                for (sum, along) in around[corner].iter_mut().zip(across) {
                    *sum += along;
                }
            }
        }
        for (normal, sum) in out.iter_mut().zip(around) {
            *normal = normal.or_else(|| unit(sum));
        }
    }
    // A point no triangle with a surface uses is not seen.
    out.into_iter()
        .map(|normal| normal.unwrap_or([0.0, 0.0, 1.0]))
        .collect()
}

fn unit(way: Point) -> Option<Point> {
    let long = way.iter().map(|along| along * along).sum::<f64>().sqrt();
    (long > 1e-12).then(|| way.map(|along| along / long))
}

fn less(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// How much light a part of a screen's colour stands for, from 0 to 1 (IEC
/// 61966-2-1), as glTF counts colours: six digits are more than it has.
fn linear(value: u8) -> f64 {
    let value = f64::from(value) / 255.0;
    let light = if value <= 0.040_45 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    };
    (light * 1e6).round() / 1e6
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::tests::written;

    /// A square pyramid without its floor, whose tip has no way out.
    fn pyramid(side: f64) -> Vec<u8> {
        let half = side / 2.0;
        written(&Mesh {
            points: vec![
                [-half, -half, 0.0],
                [half, -half, 0.0],
                [half, half, 0.0],
                [-half, half, 0.0],
                [0.0, 0.0, side],
            ],
            normals: vec![
                [0.0, -2.0, 1.0],
                [2.0, 0.0, 1.0],
                [0.0, 2.0, 1.0],
                [-2.0, 0.0, 1.0],
                [0.0; 3],
            ],
            // The last one is a line.
            triangles: vec![[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4], [0, 0, 4]],
            edges: Vec::new(),
        })
    }

    /// The description in a file, and its numbers.
    fn opened(bytes: &[u8]) -> (Value, &[u8]) {
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!(&bytes[..4], b"glTF");
        assert_eq!((word(4), word(8)), (2, bytes.len()));
        let long = word(12);
        assert_eq!(&bytes[16..20], b"JSON");
        let rest = 20 + long;
        assert_eq!(word(rest), bytes.len() - rest - 8);
        assert_eq!(&bytes[rest + 4..rest + 8], b"BIN\0");
        (
            serde_json::from_slice(&bytes[20..rest]).unwrap(),
            &bytes[rest + 8..],
        )
    }

    /// The numbers behind the accessor `number`.
    fn floats(file: &Value, bytes: &[u8], number: &Value) -> Vec<f32> {
        let accessor = &file["accessors"][number.as_u64().unwrap() as usize];
        let view = &file["bufferViews"][accessor["bufferView"].as_u64().unwrap() as usize];
        let at = |key: &str| view[key].as_u64().unwrap() as usize;
        bytes[at("byteOffset")..at("byteOffset") + at("byteLength")]
            .chunks_exact(4)
            .map(|word| f32::from_le_bytes(word.try_into().unwrap()))
            .collect()
    }

    /// Where a program that opens the file draws `point` of the node.
    fn drawn(file: &Value, node: usize, point: [f64; 3]) -> [f64; 3] {
        let applied = |matrix: &Value, p: [f64; 3]| {
            let m: Vec<f64> = match matrix.as_array() {
                Some(m) => m.iter().map(|v| v.as_f64().unwrap()).collect(),
                None => return p,
            };
            std::array::from_fn(|i| m[i] * p[0] + m[4 + i] * p[1] + m[8 + i] * p[2] + m[12 + i])
        };
        let inner = applied(&file["nodes"][node]["matrix"], point);
        applied(&file["nodes"][0]["matrix"], inner)
    }

    fn near(a: [f64; 3], b: [f64; 3]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9)
    }

    #[test]
    fn a_part_in_two_places_is_in_the_file_once() {
        let (tent, spike) = (pyramid(10.0), pyramid(2.0));
        let models = [Model {
            name: "Tent".into(),
            pieces: vec![
                Piece {
                    file: &tent,
                    color: [18, 165, 148],
                },
                Piece {
                    file: &spike,
                    color: [0, 0, 0],
                },
            ],
        }];
        let left = Stand::as_modeled("Tent".into(), 0);
        // A quarter turn about Z, 100 mm to the back.
        let right = Stand {
            name: "right".into(),
            model: 0,
            rotation: [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            move_mm: [0.0, 100.0, 5.0],
        };
        let stands = [left, right];
        let scene = glb("Camp", &models, &stands).unwrap();
        assert_eq!(Some(&scene), glb("Camp", &models, &stands).as_ref());
        assert_eq!(scene.triangles, 16);
        let (file, bytes) = opened(&scene.bytes);
        assert_eq!(file["scenes"][0]["name"], "Camp");
        assert_eq!(file["nodes"][0]["children"], json!([1, 2]));
        assert_eq!(file["nodes"][1], json!({ "name": "Tent", "mesh": 0 }));
        assert_eq!(file["nodes"][2]["name"], "right");
        assert_eq!(file["meshes"].as_array().unwrap().len(), 1);
        assert_eq!(file["buffers"][0]["byteLength"], bytes.len());

        // The front of a project, -Y, looks at who opens the file, +Z.
        assert!(near(
            drawn(&file, 1, [1.0, -2.0, 3.0]),
            [0.001, 0.003, 0.002]
        ));
        assert!(near(drawn(&file, 2, [10.0, 0.0, 0.0]), [0.0, 0.005, -0.11]));

        let shape = &file["meshes"][0]["primitives"][0];
        let points = &shape["attributes"]["POSITION"];
        assert_eq!(floats(&file, bytes, points)[..3], [-5.0, -5.0, 0.0]);
        let box_of = &file["accessors"][points.as_u64().unwrap() as usize];
        assert_eq!(box_of["min"], json!([-5.0, -5.0, 0.0]));
        assert_eq!(box_of["max"], json!([5.0, 5.0, 10.0]));
        let ways = floats(&file, bytes, &shape["attributes"]["NORMAL"]);
        for way in ways.chunks_exact(3) {
            let long = way.iter().map(|along| along * along).sum::<f32>();
            assert!((long - 1.0).abs() < 1e-6, "{way:?}");
        }
        // The four sides round the tip lean the same way out.
        assert_eq!(ways[12..], [0.0, 0.0, 1.0]);
    }

    /// Khronos' validator reads the kept file in `ui/src/lib/gltf.test.ts`:
    /// two plates of the geometry worker, one of them turned, and a pyramid.
    #[test]
    fn the_file_that_the_validator_reads_is_what_is_written_today() {
        let kept = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../ui/src/lib/viewport/fixtures/plates.glb"
        );
        let plate = include_bytes!("../../../ui/src/lib/viewport/fixtures/plate-with-hole.bin");
        let tent = pyramid(12.5);
        let models = [
            Model {
                name: "Platte \u{fc}ber \"A\"".into(),
                pieces: vec![Piece {
                    file: plate,
                    color: [18, 165, 148],
                }],
            },
            Model {
                name: "Tent".into(),
                pieces: vec![Piece {
                    file: &tent,
                    color: [232, 116, 58],
                }],
            },
        ];
        let turned = Stand {
            name: "right".into(),
            model: 0,
            rotation: [[0.8, -0.6, 0.0], [0.6, 0.8, 0.0], [0.0, 0.0, 1.0]],
            move_mm: [0.0, 100.0, 5.5],
        };
        let stands = [
            Stand::as_modeled("left".into(), 0),
            turned,
            Stand::as_modeled("Tent".into(), 1),
        ];
        let scene = glb("Two plates", &models, &stands).unwrap();
        if std::env::var("ACW_UPDATE_GOLDEN").is_ok_and(|v| v == "1") {
            std::fs::write(kept, &scene.bytes).unwrap();
        }
        assert!(
            std::fs::read(kept).is_ok_and(|bytes| bytes == scene.bytes),
            "{kept} is out of date: run with ACW_UPDATE_GOLDEN=1 and validate it again"
        );
    }

    #[test]
    fn each_colour_is_one_material_in_the_light_it_stands_for() {
        let tent = pyramid(10.0);
        let piece = |color| Piece { file: &tent, color };
        let models = [
            Model {
                name: "A".into(),
                pieces: vec![piece([255, 128, 0]), piece([9, 9, 9])],
            },
            Model {
                name: "B".into(),
                pieces: vec![piece([255, 128, 0])],
            },
        ];
        let stands = [0, 1].map(|n| Stand::as_modeled(n.to_string(), n));
        let scene = glb("Two", &models, &stands).unwrap();
        let (file, _) = opened(&scene.bytes);
        let materials = file["materials"].as_array().unwrap();
        assert_eq!(materials.len(), 2);
        assert_eq!(
            materials[0]["pbrMetallicRoughness"]["baseColorFactor"],
            json!([1.0, 0.215_861, 0.0, 1.0])
        );
        assert_eq!(file["meshes"][1]["primitives"][0]["material"], 0);
    }

    #[test]
    fn a_file_that_is_no_mesh_gives_nothing() {
        let tent = pyramid(10.0);
        let cut_off = &tent[..tent.len() - 4];
        for file in [cut_off, b"ACWM", b""] {
            let pieces = vec![Piece {
                file,
                color: [0; 3],
            }];
            let models = [Model {
                name: "A".into(),
                pieces,
            }];
            assert_eq!(glb("A", &models, &[Stand::as_modeled("A".into(), 0)]), None);
        }
    }
}
