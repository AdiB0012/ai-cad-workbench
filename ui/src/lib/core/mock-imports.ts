// The files the mocked core's project brought in (F-700, F-704, F-709,
// F-103): what `acw-tools/src/references.rs`, `acw-core/src/blueprint.rs` and
// `acw-app/src/imports.rs` do, as far as the window can tell.
import type { Blueprint, BlueprintView, FeatureView, ImportsView, InputValue, ParameterView, PartView, PickedDrawing, PickedFile, PickedModel, ReferenceFile, Sheet, Vec3 } from './types';
import { followers, resolve } from './mock-model';
import { mockTraces, type Along, type Traced } from './mock-trace';

/** What `references.lock`, `blueprints.json` and the scale in `project.toml` hold. */
export interface Brought {
  one_to: number;
  files: Record<string, Omit<ReferenceFile, 'file' | 'missing' | 'parts'>>;
  blueprints: Record<string, Blueprint>;
  /** The sketches drawn over a file: they keep it when the import goes (F-709). */
  over?: { part: string; sketches: string[]; file: string }[];
  /** The lines traced on blueprints, and the bodies along them (`mock-trace.ts`). */
  lines?: Traced[];
  along?: Along[];
}

export const NOTHING_BROUGHT: Brought = { one_to: 1, files: {}, blueprints: {} };

/** Files a user may pick in a test, those of the golden projects `imports` and `drawings`: a motor as STEP, a wheel as STL whose numbers are metres, a car's side view, a club's badge as SVG and a carbon plate as DXF. */
export const MOCK_FILES = {
  motor: {
    file: '4c13b192e9de9955e5f04619261cccd9a6e08049841d82848c9001b374e4111b.step',
    name: 'motor.step',
    bytes: 28_079,
    size_px: null,
    model: { size_mm: [28, 28, 38], solids: 1, faces: 14, triangles: 1_204 },
    drawing: null,
    restored: false,
  },
  wheel: {
    file: '8ecbc1b16fadd6f5b6ef4699c27c8f071e49701872e512e6cea99bf42f3adb8a.stl',
    name: 'wheel.stl',
    bytes: 24_484,
    size_px: null,
    model: { size_mm: [0.66, 0.3, 0.66], solids: 0, faces: 4, triangles: 488 },
    drawing: null,
    restored: false,
  },
  sideView: {
    file: '1fd156ac32deab56b63b12ec4fad3289d2246c0e01591522e7419c1af580f8d5.png',
    name: 'side view.png',
    bytes: 7_031,
    size_px: [900, 300],
    model: null,
    drawing: null,
    restored: false,
  },
  badge: {
    file: '65a65caeec37762dfb71281e53ef5c84ff5dd52453d4b1e3b1ef3e728d9e4b90.svg',
    name: 'badge.svg',
    bytes: 1_151,
    size_px: null,
    model: null,
    drawing: {
      size: [60, 60],
      inside: [54, 54],
      unit_mm: 0.5,
      curves: 39,
      loops: [
        'O 0 0 60',
        'O 0 0 54',
        'M -16 6 A -11.747178 8.304626 -7.228853 10.031628 A -2.526628 11.20956 2.275 11.875 A 6.21648 12.058252 10.160639 11.946628 A 14.093221 11.580153 18 11 A 15.27223 9.349868 12.41972 7.926191 A 9.4713 6.703681 6.456323 5.656006 A 1.449285 4.331444 -3.659143 3.47771 A -8.824041 3.112728 -14 3.25 L -16 6',
        'M -16 -3 A -12.586759 -0.819532 -8.909779 0.878843 A -5.039242 2.087367 -1.048711 2.806568 A 2.472111 3.051526 6.000435 2.967158 A 9.516354 2.600364 13 2 A 10.461406 0.213879 7.767235 -1.327593 A 4.95066 -2.641477 2.04577 -3.746464 A -1.870278 -4.862924 -5.877154 -5.588769 A -9.934134 -5.893189 -14 -5.75 L -16 -3',
        'M -16 -12 A -13.824826 -10.13297 -11.432502 -8.553739 A -8.853167 -7.317629 -6.12037 -6.47338 A -3.100534 -6.007722 -0.045081 -5.986368 A 3.002851 -6.341751 6 -7 A 3.876584 -8.948756 1.55514 -10.656809 A -0.934854 -12.110197 -3.562015 -13.297815 A -6.092851 -14.129945 -8.699749 -14.679172 A -11.347405 -14.899433 -14 -14.75 L -16 -12',
        'M -13 20.2 L -12.001 17.375 L -9.006 17.298 L -11.383 15.475 L -10.531 12.602 L -13 14.3 L -15.469 12.602 L -14.617 15.475 L -16.994 17.298 L -13.999 17.375 L -13 20.2',
      ],
      left: [
        'M -56 6 L -36 6',
        'M -52 -6 L -36 -6',
      ],
      left_out: { open: 2, text: 1 },
    },
    restored: false,
  },
  plate: {
    file: '3f4a056469c5df361677f6ab86793aec9159288f2998220484936b4e198cf37e.dxf',
    name: 'plate.dxf',
    bytes: 1_114,
    size_px: null,
    model: null,
    drawing: {
      size: [92, 48],
      inside: [79.2, 35.2],
      unit_mm: 1,
      curves: 29,
      loops: [
        'M -40 -24 L -18 -24 L -10 -18 L 10 -18 L 18 -24 L 40 -24 A 44.242641 -22.242641 46 -18 L 46 18 A 44.242641 22.242641 40 24 L 18 24 L 10 18 L -10 18 L -18 24 L -40 24 A -44.242641 22.242641 -46 18 L -46 -18 A -44.242641 -22.242641 -40 -24',
        'O -38 -16 3.2',
        'O -38 16 3.2',
        'O 38 -16 3.2',
        'O 38 16 3.2',
        'O 0 0 16',
        'M -28.5 -2.5 L -19.5 -2.5 A -17 0 -19.5 2.5 L -28.5 2.5 A -31 0 -28.5 -2.5',
        'M 19.5 -2.5 L 28.5 -2.5 A 31 0 28.5 2.5 L 19.5 2.5 A 17 0 19.5 -2.5',
      ],
      left: [
        'M -50 0 L 50 0',
      ],
      left_out: { open: 1, text: 1 },
    },
    restored: false,
  },
} as const satisfies Record<string, PickedFile>;

/** What the models of the files are, by file: the mocked worker reads them there. */
const MODELS = new Map<string, PickedModel>(
  [MOCK_FILES.motor, MOCK_FILES.wheel].map(({ file, model }) => [file, { ...model, size_mm: [...model.size_mm] as Vec3 }]),
);

/** The outlines of the drawings, by file. */
const DRAWINGS = new Map<string, PickedDrawing>();

/** Adds a file the worker of the mock can read from now on. */
export function mockReads({ file, model, drawing }: PickedFile): void {
  if (model) MODELS.set(file, model);
  if (drawing) DRAWINGS.set(file, drawing);
}

/**
 * `add_drawing`: the sketch it makes, with the file it came from. The core
 * leaves the outlines out of what the window sees. Here their size stays,
 * for the box the mock draws in place of them.
 */
export function mockDrawing(args: Record<string, InputValue>, brought: Brought, parameters: ParameterView[]): { inputs: Record<string, InputValue>; file: string; measure: Record<string, unknown> } | { why: string; field: string } {
  const { on, file, width_mm, centre_mm = [0, 0], angle_deg, frame = true } = args as Record<string, InputValue> & { file: string };
  const read = DRAWINGS.get(file);
  if (!read || !(file in brought.files)) return { why: 'references.lock has no such drawing', field: 'file' };
  const width = resolve(width_mm, parameters);
  if (width === null || width <= 0) return { why: 'a width is above 0 mm', field: 'width_mm' };
  const size = (frame === false && read.inside) || read.size;
  const outline_count = read.loops.length - (size === read.size ? 0 : 1);
  return {
    inputs: { on: on!, entities: [{ id: 'outline', drawing: { centre_mm, width_mm: width_mm!, ...(angle_deg !== undefined && { angle_deg }), size: [...size] } }] },
    file,
    measure: { size_mm: [width, (width * size[1]) / size[0]], outline_count, curve_count: read.curves, left_out_count: Object.values(read.left_out).reduce((all, n) => all + n, 0) },
  };
}

/** A project that holds all three: a motor on its mount and a side view behind the car, at 1:7. */
export const BROUGHT: Brought = {
  one_to: 7,
  files: {
    [MOCK_FILES.motor.file]: { name: 'motor.step', bytes: 28_079, size_px: null, source: 'The maker’s download page', license: 'For own use only', may_share: false },
    [MOCK_FILES.sideView.file]: { name: 'side view.png', bytes: 7_031, size_px: [900, 300], source: 'Drawn for this project', license: 'CC BY 4.0', may_share: true },
  },
  blueprints: {
    side_view: { file: MOCK_FILES.sideView.file, plane: 'XZ', from_px: [200, 220], to_px: [700, 220], apart_mm: 3600, full_size: true, at_mm: [0, 0], opacity_pct: 60, locked: true },
  },
};

/** What a tool made of `brought`, or why it refuses. */
export type BroughtChange = { brought: Brought; measure: Record<string, unknown> } | { why: string; field: string };

/** `keep_reference`. */
export function mockKeep(args: Record<string, unknown>, brought: Brought): BroughtChange {
  const { file, name, bytes, size_px, source, license, may_share } = args as { file: string; name: string; bytes: number; size_px?: [number, number]; source?: string; license?: string; may_share: boolean };
  if (!/^[0-9a-f]{64}\.(step|stl|3mf|obj|svg|dxf|png|jpg|webp)$/.test(file)) return { why: 'a file is named by its hash', field: 'file' };
  const known = { name, bytes, size_px: size_px ?? null, source: source ?? null, license: license ?? null, may_share };
  const files = { ...brought.files, [file]: known };
  return { brought: { ...brought, files }, measure: { file, file_count: Object.keys(files).length } };
}

/** `set_blueprint`. */
export function mockLay({ id, blueprint }: Record<string, unknown>, brought: Brought): BroughtChange {
  const { [String(id)]: _was, ...others } = brought.blueprints;
  if (blueprint === undefined) return { brought: { ...brought, blueprints: others }, measure: { id } };
  const laid = blueprint as Blueprint;
  const size = brought.files[laid.file]?.size_px;
  if (!size) return { why: 'references.lock has no such image', field: 'blueprint' };
  if (Math.hypot(laid.to_px[0] - laid.from_px[0], laid.to_px[1] - laid.from_px[1]) < 10) return { why: 'the two points are at least 10 pixels apart', field: 'blueprint' };
  if (!(laid.apart_mm > 0 && laid.apart_mm <= 1e7)) return { why: 'the distance is above 0 mm and at most 10 km', field: 'blueprint' };
  const { mm_per_px } = mockSheet(laid, brought.one_to);
  return { brought: { ...brought, blueprints: { ...others, [String(id)]: laid } }, measure: { id, size_mm: size.map((px) => px * mm_per_px) } };
}

/** `brought` without the files that neither an import of `parts` nor a blueprint uses any more, as each tool leaves it. */
export function withoutUnused(brought: Brought, parts: PartView[]): Brought {
  const used = new Set([...Object.values(brought.blueprints).map((b) => b.file), ...parts.flatMap((part) => filesOf(part, brought))]);
  return { ...brought, files: Object.fromEntries(Object.entries(brought.files).filter(([file]) => used.has(file))) };
}

const importsOf = (part: PartView): FeatureView[] => part.features.filter((f) => f.kind === 'import');

/** The files `part` holds or has a sketch drawn over. */
const filesOf = (part: PartView, { over = [] }: Brought): string[] => [
  ...importsOf(part).map((f) => String(f.inputs.file)),
  ...over.filter((one) => one.part === part.id && part.features.some((f) => one.sketches.includes(f.id))).map((one) => one.file),
];

const AXES: Record<Blueprint['plane'], [Vec3, Vec3, Vec3]> = {
  XY: [[1, 0, 0], [0, 1, 0], [0, 0, 1]],
  XZ: [[1, 0, 0], [0, 0, 1], [0, -1, 0]],
  YZ: [[0, 1, 0], [0, 0, 1], [1, 0, 0]],
};

/** Where the image lies, as `Blueprint::sheet` of the core has it. */
export function mockSheet(b: Blueprint, oneTo: number): Sheet {
  const [x, y, facing] = AXES[b.plane];
  const mm_per_px = (b.apart_mm / (b.full_size ? oneTo : 1)) / Math.hypot(b.to_px[0] - b.from_px[0], b.to_px[1] - b.from_px[1]);
  const across = x.map((c) => (b.reverse ? -c : c));
  const turn = ((b.turn_deg ?? 0) * Math.PI) / 180;
  const [sin, cos] = [Math.sin(turn), Math.cos(turn)];
  const right = across.map((c, i) => c * cos + y[i]! * sin) as Vec3;
  const down = across.map((c, i) => c * sin - y[i]! * cos) as Vec3;
  const [px, py] = b.from_px.map((p) => p * mm_per_px) as [number, number];
  const [ax, ay] = b.at_mm ?? [0, 0];
  const corner_mm = facing.map((c, i) => c * (b.offset_mm ?? 0) + x[i]! * ax + y[i]! * ay - right[i]! * px - down[i]! * py) as Vec3;
  return { corner_mm, right, down, mm_per_px };
}

export function mockBlueprints({ blueprints, one_to }: Brought): BlueprintView[] {
  return Object.entries(blueprints)
    .sort(([a], [b]) => (a < b ? -1 : 1))
    .map(([id, blueprint]) => ({ id, blueprint, sheet: mockSheet(blueprint, one_to) }));
}

/** The imports slice. `missing` are the files the folder lacks. */
export function mockImports(brought: Brought, { parts, parameters }: { parts: PartView[]; parameters: ParameterView[] }, missing: ReadonlySet<string>): ImportsView {
  return {
    one_to: brought.one_to,
    followed: followers(parameters).size > 0,
    files: Object.entries(brought.files)
      .sort(([a], [b]) => (a < b ? -1 : 1))
      .map(([file, known]) => ({
        file,
        ...known,
        missing: missing.has(file),
        parts: parts.filter((part) => filesOf(part, brought).includes(file)).map((part) => part.id),
      })),
    blueprints: mockBlueprints(brought),
    traces: mockTraces(brought, parts),
  };
}

const UNITS: Record<string, number> = { mm: 1, cm: 10, m: 1000, inch: 25.4 };

/** The box each import of `part` stands for, on `origin`, with its faces' names. */
export function importBoxes(part: PartView, oneTo: number, origin: Vec3, parameters: ParameterView[]): { id: string; low: Vec3; high: Vec3; faces: string[][] }[] {
  return importsOf(part)
    .filter((f) => !f.suppressed)
    .flatMap(({ id, inputs }) => {
      const read = MODELS.get(String(inputs.file));
      if (!read) return [];
      const factor = (UNITS[String(inputs.unit ?? 'mm')] ?? 1) / (inputs.full_size === true ? oneTo : 1);
      const [x, y, z] = read.size_mm.map((n) => n * factor) as Vec3;
      const axis = String(inputs.up ?? '+Z')[1];
      const [across, deep, tall] = axis === 'X' ? [y, z, x] : axis === 'Y' ? [z, x, y] : [x, y, z];
      const [dx, dy] = Array.isArray(inputs.at_mm) ? inputs.at_mm.map((v) => resolve(v, parameters) ?? 0) : [0, 0];
      const low: Vec3 = [origin[0] + (dx ?? 0) - across / 2, origin[1] + (dy ?? 0) - deep / 2, origin[2] + (resolve(inputs.offset_mm, parameters) ?? 0)];
      const faces = [1, 2, 3, 4, 5, 6].map((n) => [`${id}.face[${n}]`]);
      return [{ id, low, high: [low[0] + across, low[1] + deep, low[2] + tall] as Vec3, faces }];
    });
}

/** A side view of a car as a PNG: its axles are 500 px apart, at the points the blueprint of {@link BROUGHT} names. */
export async function mockImage([wide, high]: [number, number]): Promise<Blob> {
  const canvas = document.createElement('canvas');
  [canvas.width, canvas.height] = [wide, high];
  const pen = canvas.getContext('2d')!;
  pen.scale(wide / 900, high / 300);
  pen.fillStyle = '#ffffff';
  pen.fillRect(0, 0, 900, 300);
  pen.strokeStyle = '#1d3557';
  pen.lineWidth = 3;
  pen.stroke(new Path2D('M40 210 L60 190 L300 175 L380 120 L430 95 L500 100 L560 150 L760 160 L800 110 L860 110 L860 150 L840 215 L765 215 M635 215 L265 215 M135 215 L40 210'));
  for (const x of [200, 700]) {
    for (const r of [62, 30, 4]) {
      pen.beginPath();
      pen.arc(x, 220, r, 0, 2 * Math.PI);
      pen.stroke();
    }
  }
  // At once, as the core answers with a file it has: `toBlob` and `convertToBlob` wait for a moment without work, seconds in a busy window.
  const png = atob(canvas.toDataURL('image/png').split(',')[1]!);
  return new Blob([Uint8Array.from(png, (byte) => byte.charCodeAt(0))], { type: 'image/png' });
}
