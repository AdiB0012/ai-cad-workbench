// What stands in the way of a preview (docs/architecture.md, "Viewport",
// "What is new shows"): every new part starts at the project's origin, so it
// often lies inside an older one, and its ghost would show nothing (F-205).
// This looks from the camera at points spread over the ghost's faces, as the
// labels do, and says which solid bodies hide too much of it. Nothing here
// is random, so the same view gives the same answer, and it needs no WebGL.
import { Matrix4, Vector3 } from 'three';
import type { Cover, Vec3 } from './cover';
import type { ParsedMesh } from './mesh';

/** A body as it stands in the view. */
export interface StandingBody {
  key: string;
  mesh: ParsedMesh;
  /** From the mesh's own frame to the view's. */
  matrix: Matrix4;
}

/** Where the view looks from, and what of it counts. */
export interface Look {
  eye: Vector3;
  /** Up to which share of the way to a point something in front hides it: what lies on its face does not. */
  reach: number;
  /** Whether the section view cuts the point away. */
  cut: (point: Vector3) => boolean;
  /** What hides points behind a mesh. */
  coverOf: (mesh: ParsedMesh) => Cover;
}

/** Others may hide this share of what the view would show of a part without them. */
const MOST_HIDDEN = 0.25;

/** How many points of a part the view looks at. */
const POINTS = 192;

/**
 * The keys of those `others` that hide some of `part`, when together they
 * hide more than {@link MOST_HIDDEN} of it, and else none.
 */
export function inTheWay(part: StandingBody[], others: StandingBody[], look: Look): string[] {
  const own = part.map((body) => coverAt(body, look));
  const before = others.map((body) => ({ key: body.key, hides: coverAt(body, look) }));
  const found = new Set<string>();
  let [seen, hidden] = [0, 0];
  for (const { point, share } of pointsOf(part, look.eye)) {
    // What the part hides itself, or a cut takes away, is not there to be seen.
    if (look.cut(point) || own.some((hides) => hides(point))) continue;
    seen += share;
    const hiders = before.filter(({ hides }) => hides(point));
    if (hiders.length > 0) hidden += share;
    for (const { key } of hiders) found.add(key);
  }
  return hidden > MOST_HIDDEN * seen ? [...found] : [];
}

/** Says of a point in the view whether `body` hides it. The boxes of its mesh are made only once a way comes near it. */
function coverAt({ mesh, matrix }: StandingBody, { eye, reach, cut, coverOf }: Look): (point: Vector3) => boolean {
  const back = matrix.clone().invert();
  const from = eye.clone().applyMatrix4(back);
  return (point) => {
    const at = point.clone().applyMatrix4(back);
    const gone = (share: number) => cut(eye.clone().lerp(point, share));
    return coverOf(mesh).crosses(vec(from), vec(at), reach, gone);
  };
}

const vec = ({ x, y, z }: Vector3): Vec3 => [x, y, z];

/**
 * {@link POINTS} points on the faces of `bodies` that look at `eye`, as
 * dense as they show from there: a face twice as large in the picture gets
 * twice as many. `share` says how much of the picture each stands for, as
 * the near end of a large triangle shows larger than its far end.
 */
function pointsOf(bodies: StandingBody[], eye: Vector3): { point: Vector3; share: number }[] {
  const [a, u, v, normal, way] = Array.from({ length: 5 }, () => new Vector3()) as [Vector3, Vector3, Vector3, Vector3, Vector3];
  /** Reads triangle `i` of a mesh: its first corner into `a`, its sides from there into `u` and `v`. */
  const read = ({ positions, triangles }: ParsedMesh, i: number) => {
    a.fromArray(positions, 3 * triangles[3 * i]!);
    u.fromArray(positions, 3 * triangles[3 * i + 1]!).sub(a);
    v.fromArray(positions, 3 * triangles[3 * i + 2]!).sub(a);
  };
  // How large the triangles show up to each one, in one row over all bodies.
  let total = 0;
  const rows = bodies.map(({ mesh, matrix }) => {
    const from = eye.clone().applyMatrix4(matrix.clone().invert());
    const sums = new Float64Array(mesh.triangles.length / 3);
    for (let i = 0; i < sums.length; i += 1) {
      read(mesh, i);
      way.copy(from).sub(a).addScaledVector(u, -1 / 3).addScaledVector(v, -1 / 3);
      const facing = normal.crossVectors(u, v).dot(way);
      if (facing > 0) total += facing / way.length() ** 3;
      sums[i] = total;
    }
    return sums;
  });
  if (total === 0) return [];
  const points: { point: Vector3; share: number }[] = [];
  let [body, triangle] = [0, 0];
  for (let i = 0; i < POINTS; i += 1) {
    const upTo = ((i + 0.5) / POINTS) * total;
    while (body < rows.length && !(rows[body]![triangle]! > upTo)) {
      triangle += 1;
      if (triangle >= rows[body]!.length) [body, triangle] = [body + 1, 0];
    }
    const { mesh, matrix } = bodies[body] ?? {};
    if (!mesh || !matrix) break;
    read(mesh, triangle);
    // Spread evenly over a triangle that holds several (Roberts' R2 sequence).
    let [s, t] = [(0.5 + i * 0.7548776662466927) % 1, (0.5 + i * 0.5698402909980532) % 1];
    if (s + t > 1) [s, t] = [1 - s, 1 - t];
    const middle = a.clone().addScaledVector(u, 1 / 3).addScaledVector(v, 1 / 3).applyMatrix4(matrix);
    const point = a.clone().addScaledVector(u, s).addScaledVector(v, t).applyMatrix4(matrix);
    points.push({ point, share: (middle.distanceTo(eye) / point.distanceTo(eye)) ** 3 });
  }
  return points;
}
