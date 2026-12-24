//! Reads a body's mesh file for its pictures (architecture, "Caches and
//! meshes"): the layout `workers/acw_geometry/mesh.py` writes and the
//! viewport reads too.

/// A point or a direction, in mm.
pub(crate) type Point = [f64; 3];

/// The mesh of one body, or of a feature's standard parts.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Mesh {
    pub points: Vec<Point>,
    /// The surface's outward direction at each point.
    pub normals: Vec<Point>,
    /// The corners of each triangle, counter-clockwise from outside.
    pub triangles: Vec<[usize; 3]>,
    pub edges: Vec<Edge>,
}

/// Where two faces meet. The seam of a round face, where it meets itself, is
/// none: nothing is there to see, and the viewport leaves it out too.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Edge {
    /// The faces run on into each other without a crease.
    pub smooth: bool,
    pub points: Vec<Point>,
}

/// The layout this reads.
const VERSION: usize = 2;

/// The file's words, 4 bytes each and little-endian, read one after another.
struct Words<'a>(std::slice::ChunksExact<'a, u8>);

impl Words<'_> {
    fn next(&mut self) -> Option<[u8; 4]> {
        self.0.next()?.try_into().ok()
    }

    fn count(&mut self) -> Option<usize> {
        usize::try_from(u32::from_le_bytes(self.next()?)).ok()
    }

    fn counts(&mut self, many: usize) -> Option<Vec<usize>> {
        (0..many).map(|_| self.count()).collect()
    }

    fn point(&mut self) -> Option<Point> {
        let mut point = [0.0; 3];
        for along in &mut point {
            let value = f64::from(f32::from_le_bytes(self.next()?));
            *along = value.is_finite().then_some(value)?;
        }
        Some(point)
    }

    fn points(&mut self, many: usize) -> Option<Vec<Point>> {
        (0..many).map(|_| self.point()).collect()
    }
}

/// The mesh in `bytes`, or `None` when they are not one: cut off, of another
/// layout, or naming a point that is not there. The cache is a folder anyone
/// can write to, so nothing in the file is taken on trust.
pub(crate) fn read(bytes: &[u8]) -> Option<Mesh> {
    let bytes = bytes.strip_prefix(b"ACWM")?;
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut words = Words(bytes.chunks_exact(4));
    if words.count()? != VERSION {
        return None;
    }
    let head = words.counts(6)?;
    let &[points, triangles, faces, edges, along, _] = head.as_slice() else {
        return None;
    };
    // The words that must follow, before anything takes room for them.
    let need = [
        points.checked_mul(6)?,
        triangles.checked_mul(3)?,
        faces.checked_add(1)?,
        edges.checked_mul(4)?.checked_add(1)?,
        along.checked_mul(3)?,
    ]
    .into_iter()
    .try_fold(0_usize, usize::checked_add)?;
    if words.0.len() != need {
        return None;
    }
    let corners = points;
    let points = words.points(corners)?;
    let normals = words.points(corners)?;
    let triangles = (0..triangles)
        .map(|_| {
            let corner = [words.count()?, words.count()?, words.count()?];
            corner.iter().all(|&at| at < corners).then_some(corner)
        })
        .collect::<Option<_>>()?;
    // The first triangle of each face: a picture names no face.
    words.counts(faces + 1)?;
    let between = words.counts(edges * 2)?;
    let smooth = words.counts(edges)?;
    let starts = words.counts(edges + 1)?;
    let line = words.points(along)?;
    let mut seen = Vec::new();
    for (edge, smooth) in smooth.into_iter().enumerate() {
        let points = line.get(starts[edge]..starts[edge + 1])?.to_vec();
        if between[edge * 2] != between[edge * 2 + 1] {
            seen.push(Edge {
                smooth: smooth == 1,
                points,
            });
        }
    }
    let edges = seen;
    Some(Mesh {
        points,
        normals,
        triangles,
        edges,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// `mesh` as the worker writes it, all its triangles in one face, and
    /// each edge between it and an empty one.
    pub fn written(mesh: &Mesh) -> Vec<u8> {
        let along: usize = mesh.edges.iter().map(|e| e.points.len()).sum();
        let mut bytes = b"ACWM".to_vec();
        let mut words = |all: &[usize]| {
            for &word in all {
                bytes.extend(u32::try_from(word).unwrap().to_le_bytes());
            }
        };
        let (points, triangles) = (mesh.points.len(), mesh.triangles.len());
        words(&[VERSION, points, triangles, 2, mesh.edges.len(), along, 0]);
        let floats = |bytes: &mut Vec<u8>, points: &[Point]| {
            for along in points.iter().flatten() {
                bytes.extend((*along as f32).to_le_bytes());
            }
        };
        floats(&mut bytes, &mesh.points);
        floats(&mut bytes, &mesh.normals);
        let mut words = |all: &[usize]| {
            for &word in all {
                bytes.extend(u32::try_from(word).unwrap().to_le_bytes());
            }
        };
        words(mesh.triangles.as_flattened());
        words(&[0, triangles, triangles]);
        for _ in &mesh.edges {
            words(&[0, 1]);
        }
        for edge in &mesh.edges {
            words(&[usize::from(edge.smooth)]);
        }
        let mut start = 0;
        words(&[0]);
        for edge in &mesh.edges {
            start += edge.points.len();
            words(&[start]);
        }
        for edge in &mesh.edges {
            floats(&mut bytes, &edge.points);
        }
        bytes
    }

    /// A box between two corners, with its twelve edges.
    pub fn block(low: Point, high: Point) -> Mesh {
        let ends = [low, high];
        let corner = |x: usize, y: usize, z: usize| [ends[x][0], ends[y][1], ends[z][2]];
        let mut mesh = Mesh {
            points: Vec::new(),
            normals: Vec::new(),
            triangles: Vec::new(),
            edges: Vec::new(),
        };
        for axis in 0..3 {
            for side in 0..2 {
                // Counter-clockwise from outside: turned round on the side
                // where the axis points into the box.
                let mut around = [[0, 0], [1, 0], [1, 1], [0, 1]];
                if side == 0 {
                    around.reverse();
                }
                let start = mesh.points.len();
                for [a, b] in around {
                    let mut at = [0; 3];
                    at[axis] = side;
                    at[(axis + 1) % 3] = a;
                    at[(axis + 2) % 3] = b;
                    mesh.points.push(corner(at[0], at[1], at[2]));
                    let mut normal = [0.0; 3];
                    normal[axis] = if side == 0 { -1.0 } else { 1.0 };
                    mesh.normals.push(normal);
                }
                mesh.triangles.push([start, start + 1, start + 2]);
                mesh.triangles.push([start, start + 2, start + 3]);
            }
            for (a, b) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let points = [0, 1].map(|end| {
                    let mut at = [0; 3];
                    at[axis] = end;
                    at[(axis + 1) % 3] = a;
                    at[(axis + 2) % 3] = b;
                    corner(at[0], at[1], at[2])
                });
                mesh.edges.push(Edge {
                    smooth: false,
                    points: points.to_vec(),
                });
            }
        }
        mesh
    }

    /// The inside of a hollow: `mesh` with its faces turned round.
    pub fn turned_out(mut mesh: Mesh) -> Mesh {
        for corners in &mut mesh.triangles {
            corners.reverse();
        }
        for along in mesh.normals.iter_mut().flatten() {
            *along = -*along;
        }
        mesh
    }

    /// `meshes` as one.
    pub fn joined(meshes: &[Mesh]) -> Mesh {
        let mut whole = meshes[0].clone();
        for mesh in &meshes[1..] {
            let start = whole.points.len();
            whole.points.extend(&mesh.points);
            whole.normals.extend(&mesh.normals);
            let moved = mesh.triangles.iter().map(|t| t.map(|at| at + start));
            whole.triangles.extend(moved);
            whole.edges.extend(mesh.edges.iter().cloned());
        }
        whole
    }

    fn corner() -> Mesh {
        Mesh {
            points: vec![[0.0; 3], [4.0, 0.0, 0.0], [0.0, 2.5, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            triangles: vec![[0, 1, 2]],
            edges: vec![
                Edge {
                    smooth: false,
                    points: vec![[0.0; 3], [4.0, 0.0, 0.0]],
                },
                Edge {
                    smooth: true,
                    points: vec![[4.0, 0.0, 0.0], [2.0, 1.25, 0.0], [0.0, 2.5, 0.0]],
                },
            ],
        }
    }

    #[test]
    fn a_mesh_file_is_read_as_the_worker_writes_it() {
        assert_eq!(read(&written(&corner())), Some(corner()));
    }

    #[test]
    fn the_seam_of_a_round_face_is_no_edge() {
        let mut bytes = written(&corner());
        // The second face of the first edge: the same as its first.
        let at = 8 + (3 * 6) + 3 + 3 + 1;
        bytes[at * 4..at * 4 + 4].copy_from_slice(&0_u32.to_le_bytes());
        let mesh = read(&bytes).unwrap();
        assert_eq!(mesh.edges, corner().edges[1..]);
    }

    #[test]
    fn a_file_that_is_not_a_mesh_is_refused_and_not_guessed_at() {
        let whole = written(&corner());
        // Cut off anywhere, or with something after its end.
        for end in 0..whole.len() {
            assert_eq!(read(&whole[..end]), None, "{end}");
        }
        assert_eq!(read(&[whole.clone(), vec![0; 4]].concat()), None);
        let with = |word: usize, value: u32| {
            let mut bytes = whole.clone();
            bytes[word * 4..word * 4 + 4].copy_from_slice(&value.to_le_bytes());
            read(&bytes)
        };
        assert_eq!(with(0, 0), None, "another file");
        assert_eq!(with(1, 1), None, "the layout before");
        // A count far beyond the file takes no room.
        for count in 2..7 {
            assert_eq!(with(count, u32::MAX), None, "{count}");
        }
        assert_eq!(with(8, f32::NAN.to_bits()), None, "a point nowhere");
        let first_corner = 8 + 3 * 6;
        assert_eq!(with(first_corner, 3), None, "a corner that is not there");
    }
}
