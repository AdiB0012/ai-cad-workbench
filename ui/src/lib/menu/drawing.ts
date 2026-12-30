// The form for the outlines of an SVG or DXF file (F-701, F-107, F-902;
// docs/architecture.md, "Outlines from drawings"): what the user types about
// them, the calls that bring them in as a sketch with what follows it, and
// the picture of what was found in the file. The core reads the file again
// for the call, so nothing the window draws gets into the model.
import type { EditCall, FeatureView, ImportsView, InputValue, PickedDrawing, PickedFile } from '../core/types';
import { numberIn } from '../component-form';
import { type BASE_PLANES, quantityValue } from '../edit/fields';
import { isMessageKey, type MessageKey } from '../i18n/index.svelte';
import { asText, keepCall, originOf, type ImportTarget, type Origin } from './imports';
import { nextSteps, type Then } from './shapes';

/** What the drawing form holds, as the user typed it. */
export interface DrawingValues extends Origin {
  on: (typeof BASE_PLANES)[number] | 'face';
  offset_mm: string;
  /** How wide the outlines are together. The height follows. */
  width_mm: string;
  centre_mm: [string, string];
  angle_deg: string;
  /** Whether the outline round all others is one of them. */
  frame: boolean;
  then: Then;
  distance_mm: string;
  through: boolean;
  id: string;
  intent: string;
}

/** The part the outlines go into, and the body they join or cut: `null` in a part without one. */
export interface DrawingTarget extends ImportTarget {
  body: string | null;
}

/** How wide an SVG without a size of its own starts, in mm: a logo that prints well. */
const AT_FIRST_MM = 40;

/** How deep an engraving starts, in mm: three layers of 0.2 mm, which read well and cost the wall little. */
const ENGRAVED_MM = 0.6;

/** The body a feature works on when it names none (Appendix B, 4). */
const MAIN_BODY = 'main';

/** Whether the file is a DXF drawing, whose numbers are lengths. Those of an SVG are not. */
export const isDxf = (file: string): boolean => file.endsWith('.dxf');

/** How wide and how high the outlines are in the file, with or without the one round all others. */
export const sizeIn = ({ size, inside }: Pick<PickedDrawing, 'size' | 'inside'>, frame: boolean): [number, number] => (frame ? size : (inside ?? size));

/** How wide they are to begin with: as wide as the file says, where it does. */
function widthOf(picked: PickedFile, drawing: PickedDrawing, frame: boolean): string {
  const unit = drawing.unit_mm ?? (isDxf(picked.file) ? 1 : null);
  return asText(unit === null ? AT_FIRST_MM : sizeIn(drawing, frame)[0] * unit);
}

/** The sketch of the extrusion `id`. A sketch alone has the name itself. */
const sketchOf = (id: string, then: Then): string => (then === 'sketch' ? id : `${id}_sketch`);

/** The first `drawing_1` that neither a feature nor its sketch has yet. */
function freeName(then: Then, features: readonly FeatureView[]): string {
  const used = new Set(features.map((f) => f.id));
  let n = 1;
  while (used.has(`drawing_${n}`) || used.has(sketchOf(`drawing_${n}`, then))) n += 1;
  return `drawing_${n}`;
}

/** What the form starts with, and what a field has that the user has not touched: an engraving on a part that is there, and a plate in a new one. */
export function startDrawing(typed: Partial<DrawingValues>, target: DrawingTarget, picked: PickedFile, drawing: PickedDrawing, features: readonly FeatureView[], imports: ImportsView, intent: string): DrawingValues {
  const steps = nextSteps(target.body);
  const then = typed.then && steps.includes(typed.then) ? typed.then : target.body === null ? 'extrude' : 'cut';
  const on = typed.on ?? (target.body === null ? 'XY' : 'face');
  const frame = typed.frame ?? true;
  return {
    offset_mm: '',
    width_mm: widthOf(picked, drawing, frame),
    centre_mm: ['0', '0'],
    angle_deg: '',
    // How thick a plate is, only the user knows.
    distance_mm: target.body === null ? '' : asText(ENGRAVED_MM),
    through: false,
    id: freeName(then, features),
    intent,
    ...originOf(imports.files.find((known) => known.file === picked.file)),
    ...typed,
    frame,
    on,
    then,
  };
}

/**
 * The calls that bring the outlines into the part and make something of them,
 * with `parameters` the names an expression may use, or `null` while
 * something they need is missing. A sketch on a face looks out of the part,
 * so an extrusion runs forward from it and a cut backward.
 */
export function drawingCalls(values: DrawingValues, picked: PickedFile, target: DrawingTarget, imports: ImportsView, parameters: string[]): EditCall[] | null {
  const quantity = (text: string) => (text.trim() === '' ? null : quantityValue(text.trim(), parameters));
  const [id, intent] = [values.id.trim(), values.intent.trim()];
  const [x, y] = values.centre_mm.map(quantity);
  const [width, offset, angle] = [values.width_mm, values.offset_mm, values.angle_deg].map(quantity) as [InputValue, InputValue, InputValue];
  const onFace = values.on === 'face';
  if (!picked.drawing?.loops.length || id === '' || intent === '' || width === null || x == null || y == null || (onFace && target.face === null)) return null;

  const cuts = values.then === 'cut';
  const distance = cuts && values.through ? 'through' : quantity(values.distance_mm);
  if (values.then !== 'sketch' && distance === null) return null;

  const { part, body } = target;
  const sketch = sketchOf(id, values.then);
  const ofBody = body === null || body === MAIN_BODY ? {} : { body };
  const keep = keepCall(picked, values, imports.files.find((known) => known.file === picked.file));
  const calls: EditCall[] = [
    ...(target.made ? [target.made] : []),
    ...(keep ? [keep] : []),
    {
      tool: 'add_drawing',
      input: {
        part,
        id: sketch,
        intent,
        ...ofBody,
        file: picked.file,
        on: (onFace ? target.face : { plane: values.on, ...(offset !== null && { offset_mm: offset }) }) as InputValue,
        width_mm: width,
        // What each leaves out is what the tool takes by itself.
        ...((x !== 0 || y !== 0) && { centre_mm: [x, y] }),
        ...(angle !== null && angle !== 0 && { angle_deg: angle }),
        ...(!values.frame && { frame: false }),
      },
    },
  ];
  if (values.then === 'sketch') return calls;
  calls.push({
    tool: 'add_extrude',
    input: {
      part,
      id,
      intent,
      ...ofBody,
      profile: sketch,
      distance_mm: distance,
      operation: cuts ? 'cut' : body === null ? 'new' : 'add',
      ...(onFace && cuts && { direction: 'reverse' }),
    },
  });
  return calls;
}

/** How high the outlines are at the typed width, in mm, or `null` while that is no plain number. */
export function heightOf(values: Pick<DrawingValues, 'width_mm' | 'frame'>, drawing: PickedDrawing): number | null {
  const width = numberIn(values.width_mm);
  const [wide, high] = sizeIn(drawing, values.frame);
  return width === null || width <= 0 || wide <= 0 ? null : (width * high) / wide;
}

// ----------------------------------------------------------------- picture

type Spot = [number, number];

const shown = (value: number): string => String(Number(value.toPrecision(7)));

/** The arc from `a` over `m` to `b` in the words of an SVG path. Three points in a row are a line. */
function arcTo([ax, ay]: Spot, [mx, my]: Spot, [bx, by]: Spot): string {
  // Twice the area of the triangle: its sign says which way the arc turns.
  const turn = (mx - ax) * (by - ay) - (my - ay) * (bx - ax);
  const [toM, toB, fromM] = [Math.hypot(mx - ax, my - ay), Math.hypot(bx - ax, by - ay), Math.hypot(bx - mx, by - my)];
  const end = `${shown(bx)} ${shown(by)}`;
  if (Math.abs(turn) <= 1e-9 * toM * toB) return `L ${end}`;
  const r = shown((toM * toB * fromM) / (2 * Math.abs(turn)));
  // It is more than half a circle where the point on the way sees both ends within a right angle.
  const large = (ax - mx) * (bx - mx) + (ay - my) * (by - my) > 0 ? 1 : 0;
  return `A ${r} ${r} 0 ${large} ${turn > 0 ? 1 : 0} ${end}`;
}

/** An outline as the core keeps it (Appendix B, "Drawings"), as the data of an SVG path. What is none gives nothing. */
export function pathOf(loop: string): string {
  const words = loop.split(' ');
  const path: string[] = [];
  let at: Spot = [0, 0];
  let n = 0;
  const spot = (): Spot => [Number(words[n++]), Number(words[n++])];
  while (n < words.length) {
    const word = words[n++];
    if (word === 'O') {
      const [x, y] = spot();
      const r = shown(Number(words[n++]) / 2);
      const [left, right] = [shown(x - Number(r)), shown(x + Number(r))];
      path.push(`M ${right} ${shown(y)} A ${r} ${r} 0 0 1 ${left} ${shown(y)} A ${r} ${r} 0 0 1 ${right} ${shown(y)} Z`);
    } else if (word === 'M' || word === 'L') {
      at = spot();
      path.push(`${word} ${shown(at[0])} ${shown(at[1])}`);
    } else if (word === 'A') {
      const [middle, end] = [spot(), spot()];
      path.push(arcTo(at, middle, end));
      at = end;
    } else {
      return '';
    }
  }
  const text = path.join(' ');
  return /NaN|Infinity/.test(text) ? '' : text;
}

/** The picture of what the file holds: the outlines as one shape, the one round all others when it stays out, and what no sketch can use. */
export interface Picture {
  used: string;
  out: string;
  left: string;
  /** What of the plane it shows, for an SVG whose y runs down. */
  viewBox: string;
}

export function pictureOf(drawing: PickedDrawing, frame: boolean): Picture {
  const [first, ...others] = drawing.loops;
  const out = !frame && drawing.inside !== null && first !== undefined;
  const all = [...drawing.loops, ...drawing.left];
  // Each point named, and a circle by its four ends: an arc reaches little beyond its own three.
  const points = all.flatMap((loop): Spot[] => {
    const numbers = loop.split(' ').map(Number).filter((n) => !Number.isNaN(n)) as number[];
    if (loop.startsWith('O')) {
      const [x = 0, y = 0, d = 0] = numbers;
      return [[x - d / 2, y - d / 2], [x + d / 2, y + d / 2]];
    }
    return Array.from({ length: Math.floor(numbers.length / 2) }, (_, i): Spot => [numbers[2 * i]!, numbers[2 * i + 1]!]);
  });
  // One by one: a call takes no 10,000 arguments everywhere.
  let [left, low, right, high] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const [x, y] of points) [left, low, right, high] = [Math.min(left, x), Math.min(low, y), Math.max(right, x), Math.max(high, y)];
  if (points.length === 0) [left, low, right, high] = [0, 0, 1, 1];
  const edge = 0.04 * Math.max(right - left, high - low);
  const paths = (loops: readonly string[]) => loops.map(pathOf).filter((path) => path !== '').join(' ');
  return {
    used: paths(out ? others : drawing.loops),
    out: out ? pathOf(first) : '',
    left: paths(drawing.left),
    viewBox: [left - edge, -high - edge, right - left + 2 * edge, high - low + 2 * edge].map(shown).join(' '),
  };
}

/** What of the file cannot be used, each kind with its number and with what helps. A kind of a later version reads as "other". */
export function leftOut({ left_out }: Pick<PickedDrawing, 'left_out'>): { kind: string; name: MessageKey; help: MessageKey; count: number }[] {
  return Object.entries(left_out).map(([found, count]) => {
    const kind = isMessageKey(`drawing.left.${found}`) ? found : 'other';
    return { kind, name: `drawing.left.${kind}` as MessageKey, help: `drawing.help.${kind}` as MessageKey, count };
  });
}
