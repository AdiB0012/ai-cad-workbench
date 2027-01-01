// What the scene draws where (docs/architecture.md, "Viewport"). In Design
// mode each part stands as it was modeled. In Assemble mode it stands at
// each of its places, so one part may show several times; a part in no
// place shows as modeled until it gets one, and a place the core could not
// work out shows nothing (F-111). In Print prep one part shows alone, as it
// lies on the plate it prints on (F-506), or a plate with all its pieces
// (F-511). In Analyze mode one part shows
// alone, two stand side by side, or all of them stand in their places
// (F-600). The core works the poses out: the window only draws there.
import type { Subject } from '../analyze';
import type { Mode } from '../modes';
import type { OnPlate, PartMesh, PieceId, PieceView, PlaceChange, PlaceView, Pose, Vec3 } from '../core';
import type { LoadedBody } from './loader';
import type { SceneBody } from './scene';

/** One body of a part at one place, as the scene draws it. */
export interface Stand {
  /**
   * Names the body in the scene. As modeled it is the mesh's handle, so two
   * parts of one shape share a body there; at a place it is a body of its own.
   */
  key: string;
  handle: string;
  part: string;
  /** The place, or `null` for a part that shows as modeled. */
  place: string | null;
  pose: Pose | null;
  /** The names of each face, as the meshes slice has them. */
  faces: string[][];
  /** Bought parts shown for reference, all those of one feature (F-401). */
  standard: boolean;
  /** The piece on a build plate it is a body of (F-511). */
  piece?: PieceId;
}

/** Every body of `meshes` as the mode `mode` shows it. */
export function standsOf(mode: Mode['id'], meshes: PartMesh[], places: PlaceView[]): Stand[] {
  if (mode !== 'assemble') return meshes.flatMap((mesh) => at(mesh, null, null));
  return meshes.flatMap((mesh) => {
    const own = places.filter((p) => p.part === mesh.part);
    if (own.length === 0) return at(mesh, null, null);
    return own.flatMap(({ place, pose }) => (pose ? at(mesh, place, pose) : []));
  });
}

function at({ part, bodies }: PartMesh, place: string | null, pose: Pose | null): Stand[] {
  return bodies.map(({ handle, faces, standard_part }) => ({
    key: place === null ? handle : `${place}|${handle}`,
    handle,
    part,
    place,
    pose,
    faces,
    standard: standard_part,
  }));
}

/** What a waiting change shows over the model (F-205). */
export interface Ghost {
  /** The parts' meshes the ghost draws: the staged ones, and the model's for a part that only moves. */
  meshes: PartMesh[];
  stands: Stand[];
}

/**
 * The ghost of a waiting change. As modeled, it shows the parts the change
 * alters, without the files the user brought in that stay as they are: a body
 * laid over one would not be seen in it. `isImport` knows those by the feature
 * that brought them. In Assemble mode it shows each altered part at its staged
 * places, and each part the change places or moves at its new place.
 */
export function ghostOf(mode: Mode['id'], staged: PartMesh[], meshes: PartMesh[], places: PlaceView[], changes: PlaceChange[], isImport: (part: string, body: string) => boolean = () => false): Ghost {
  if (mode !== 'assemble') {
    const same = new Set(meshes.flatMap(({ part, bodies }) => bodies.filter(({ body }) => isImport(part, body)).map(({ handle }) => `${part}|${handle}`)));
    return { meshes: staged, stands: standsOf(mode, staged, []).filter(({ part, handle }) => !same.has(`${part}|${handle}`)) };
  }
  const altered = new Set(staged.map((m) => m.part));
  const changed = new Map(changes.map((c) => [c.place, c]));
  // The staged places: those the change leaves alone, and those it adds or alters.
  const then = [
    ...places.filter((p) => !changed.has(p.place)).map(({ place, part, pose }) => ({ place, part, pose })),
    ...changes.filter((c) => c.change !== 'removed').map(({ place, part, after }) => ({ place, part, pose: after })),
  ];
  const stands: Stand[] = [];
  const drawn = new Set<string>();
  for (const { place, part, pose } of then) {
    const change = changed.get(place);
    // Without a place before, it is new, or the change mends it.
    if (!pose || !(altered.has(part) || change?.moves || change?.before === null)) continue;
    const mesh = staged.find((m) => m.part === part) ?? meshes.find((m) => m.part === part);
    if (!mesh) continue;
    drawn.add(part);
    stands.push(...at(mesh, place, pose));
  }
  for (const mesh of staged) {
    if (!then.some((p) => p.part === mesh.part)) stands.push(...at(mesh, null, null));
    drawn.add(mesh.part);
  }
  return { meshes: [...staged, ...meshes.filter((m) => drawn.has(m.part) && !altered.has(m.part))], stands };
}

/**
 * The bodies of the part on the plate, as it lies there. Bought parts stand
 * in it for reference and do not print, so they do not show (F-401).
 */
export function plateStands(meshes: PartMesh[], on: OnPlate | null): Stand[] {
  const mesh = meshes.find((m) => m.part === on?.part);
  if (!mesh || !on?.pose) return [];
  return at({ ...mesh, bodies: mesh.bodies.filter((body) => !body.standard_part) }, null, on.pose);
}

/** The bodies of the pieces on a build plate, each where it lies there (F-511). */
export function pieceStands(meshes: PartMesh[], pieces: PieceView[]): Stand[] {
  return pieces.flatMap(({ part, copy, pose }) => {
    const mesh = meshes.find((m) => m.part === part);
    if (!mesh || !pose) return [];
    const piece = { part, copy };
    const bodies = at({ ...mesh, bodies: mesh.bodies.filter((body) => !body.standard_part) }, null, pose);
    return bodies.map((stand) => ({ ...stand, key: `piece|${part}|${copy}|${stand.handle}`, piece }));
  });
}

/** `stands` moved by `by`, as bodies of their own: beside the part, or its other state, that shows as modeled. */
function moved(stands: Stand[], by: Vec3): Stand[] {
  const pose: Pose = { rotation: [[1, 0, 0], [0, 1, 0], [0, 0, 1]], move_mm: by };
  return stands.map((stand) => ({ ...stand, key: `beside|${stand.key}`, pose }));
}

/**
 * The bodies Analyze mode shows of `subject` (F-600): one part as modeled,
 * two parts with the second `beside` the first, a part before the change
 * that waits, or all parts, where they stand once one of them has a place.
 */
export function analyzeStands(subject: Subject | null, meshes: PartMesh[], places: PlaceView[], beside: Vec3 | null): Stand[] {
  const own = (part: string) => meshes.filter((mesh) => mesh.part === part).flatMap((mesh) => at(mesh, null, null));
  switch (subject?.kind) {
    case 'part':
    case 'change':
      return own(subject.part);
    case 'pair':
      return [...own(subject.a), ...(subject.b !== null && beside ? moved(own(subject.b), beside) : [])];
    case 'all':
      return standsOf(places.length > 0 ? 'assemble' : 'design', meshes, places);
    default:
      return [];
  }
}

/** The ghost of a waiting change in Analyze mode: the part it speaks of as the change makes it, `beside` the part as it is. */
export function analyzeGhost(subject: Subject | null, staged: PartMesh[], meshes: PartMesh[], beside: Vec3 | null): Ghost {
  if (subject?.kind !== 'change' || !beside) return { meshes: [], stands: [] };
  // Where the change leaves the shape alone, as with another material, there is no staged mesh.
  const mesh = [...staged, ...meshes].find((m) => m.part === subject.part);
  return mesh ? { meshes: [mesh], stands: moved(at(mesh, null, null), beside) } : { meshes: [], stands: [] };
}

/**
 * The ghost of a waiting change on the plate: the part as the change makes
 * it and lays it down, or nothing when it leaves the part and how it lies
 * alone.
 */
export function plateGhost(staged: PartMesh[], meshes: PartMesh[], now: OnPlate | null, then: OnPlate | null): Ghost {
  const altered = staged.some((mesh) => mesh.part === then?.part);
  if (!then?.pose || (!altered && JSON.stringify(then.pose) === JSON.stringify(now?.pose))) return { meshes: [], stands: [] };
  const drawn = (altered ? staged : meshes).filter((mesh) => mesh.part === then.part);
  return { meshes: drawn, stands: plateStands(drawn, then) };
}

/**
 * The bodies of the saved model a waiting change takes the place of: they
 * show see-through (F-205). `parts` are the parts it adds, alters or removes.
 */
export function replacedBy(stands: Stand[], parts: ReadonlySet<string>, changes: PlaceChange[]): string[] {
  const left = new Set(changes.filter((c) => c.moves || c.change === 'removed').map((c) => c.place));
  // A part that gets its first place leaves the spot it showed at.
  const placed = new Set(changes.filter((c) => c.change === 'added').map((c) => c.part));
  return stands
    .filter(({ part, place }) => parts.has(part) || (place === null ? placed.has(part) : left.has(place)))
    .map((s) => s.key);
}

/** The bodies to draw: each stand with its loaded mesh. One whose mesh did not load is left out. Those of `bought`, the parts the user buys, look like what is bought for the others (F-404). */
export function sceneBodies(stands: Stand[], loaded: LoadedBody[], bought: ReadonlySet<string> = new Set()): SceneBody[] {
  const bodies = new Map(loaded.map((body) => [`${body.part}|${body.handle}`, body]));
  return stands.flatMap(({ key, part, handle, pose }) => {
    const body = bodies.get(`${part}|${handle}`);
    return body ? [{ key, pose, mesh: body.mesh, waiting: body.waiting, standard: body.standard || bought.has(part) }] : [];
  });
}

/** The bodies only hidden parts have: parts of one shape share a body as modeled, which shows while one of them does (F-109). */
export function hiddenKeys(stands: Stand[], hidden: ReadonlySet<string>): string[] {
  const shown = new Set(stands.filter((s) => !hidden.has(s.part)).map((s) => s.key));
  return stands.map((s) => s.key).filter((key) => !shown.has(key));
}

/** The bodies that move as one when an assembly comes apart: a part's printed bodies at one place, or the bought parts of one of its features. */
export interface Piece {
  key: string;
  bodies: Stand[];
}

/** The pieces `stands` come apart into. Parts of one shape that show as modeled share a body, so they are one piece. */
export function piecesOf(stands: Stand[]): Piece[] {
  const pieces = new Map<string, Stand[]>();
  const drawn = new Set<string>();
  for (const body of stands) {
    if (drawn.has(body.key)) continue;
    drawn.add(body.key);
    const key = body.standard ? body.key : `${body.place ?? ''}|${body.part}`;
    pieces.set(key, [...(pieces.get(key) ?? []), body]);
  }
  return [...pieces].map(([key, bodies]) => ({ key, bodies }));
}
