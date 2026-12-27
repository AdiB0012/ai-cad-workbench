// Gears and their pairs in the window (F-410; docs/architecture.md, "Design
// tool bar"): which gears the project has, which two to start a pair with,
// and the call that works the pair out. The core and its rules engine give
// every number (AD-04); this file only reads and words them.
import type { FeatureView, InputValue, PartView, ParameterView } from './core/types';
import { quantityValue } from './edit/fields';

/** One gear of the project. */
export interface GearOf {
  /** Its part and its feature in one word, for a list to pick from. */
  key: string;
  part: string;
  id: string;
  /** What it is called where gears are sold, such as `48P 20T`; empty when the core gives none. */
  size: string;
  teeth: number;
}

/** What the core calls a gear: a printed one by its size, a bought one with its shaft too. */
function sizeOf({ gist }: FeatureView): string {
  const main = gist?.main;
  if (typeof main !== 'object' || main === null) return '';
  if ('size' in main) return main.size;
  return 'bought' in main ? (main.bought.size ?? '') : '';
}

/** The project's gears, in the order of its parts. One that is suppressed runs with none. */
export function gearsOf(parts: readonly PartView[]): GearOf[] {
  return parts.flatMap(({ id: part, features }) =>
    features
      .filter(({ kind, suppressed }) => kind === 'gear' && !suppressed)
      .map((feature) => {
        const size = sizeOf(feature);
        return { key: `${part}/${feature.id}`, part, id: feature.id, size, teeth: Number(/(\d+)T/.exec(size)?.[1] ?? 0) };
      }),
  );
}

/** The pitch in a gear's size: `48P`, or `mod 0.5`. */
const pitchOf = ({ size }: GearOf) => size.replace(/ ?\d+T.*$/, '');

/**
 * The pair a form starts with: the newest gear and the one before it with
 * its pitch, the one with fewer teeth as the pinion. `null` while no two
 * gears of the project have the same pitch.
 */
export function firstPair(gears: readonly GearOf[]): { pinion: string; gear: string } | null {
  for (const last of [...gears].reverse()) {
    const other = [...gears].reverse().find((gear) => gear !== last && pitchOf(gear) === pitchOf(last));
    if (!other) continue;
    const [pinion, gear] = other.teeth <= last.teeth ? [other, last] : [last, other];
    return { pinion: pinion.key, gear: gear.key };
  }
  return null;
}

/** The first of `drive`, `drive_2` and so on whose parameters no other pair has. */
export function freePairName(parameters: readonly Pick<ParameterView, 'name'>[]): string {
  const taken = (name: string) => parameters.some((p) => p.name.startsWith(`${name}_`) || p.name === name);
  let n = 1;
  while (taken(n === 1 ? 'drive' : `drive_${n}`)) n += 1;
  return n === 1 ? 'drive' : `drive_${n}`;
}

/** What the form of a pair holds, as typed. */
export interface PairTyped {
  pinion: string;
  gear: string;
  name: string;
  from: string;
  to: string;
  play: string;
}

/** A whole number of teeth, or `null` when the text is none. */
const count = (text: string) => (/^\d+$/.test(text.trim()) ? Number(text) : null);

/** The call that works a pair out, or `null` while a field it needs is empty or is no number. */
export function pairCall(gears: readonly GearOf[], typed: PairTyped): { tool: string; input: Record<string, InputValue> } | null {
  const [pinion, gear] = [typed.pinion, typed.gear].map((key) => gears.find((one) => one.key === key));
  const name = typed.name.trim();
  if (!pinion || !gear || name === '') return null;
  const input: Record<string, InputValue> = {
    name,
    pinion: { part: pinion.part, id: pinion.id },
    gear: { part: gear.part, id: gear.id },
  };
  if (typed.from.trim() !== '' || typed.to.trim() !== '') {
    const [from, to] = [count(typed.from), count(typed.to)];
    if (from === null || to === null) return null;
    input.pinion_teeth = { from, to };
  }
  if (typed.play.trim() !== '') {
    const play = quantityValue(typed.play, []);
    if (typeof play !== 'number') return null;
    input.backlash_mm = play;
  }
  return { tool: 'gear_mesh', input };
}

/** What the core worked out for a pair. */
export interface PairSizes {
  centre_mm: number;
  backlash_mm: number;
  ratio: number;
  contact_ratio: number;
  /** How far the motor has to slide for the range of pinions. */
  slot_length_mm?: number;
  parameters: string[];
}

/** The tool's answer as sizes, or `null` when it is none. */
export function pairSizes(measure: Record<string, unknown>): PairSizes | null {
  const numbers = ['centre_mm', 'backlash_mm', 'ratio', 'contact_ratio'].every((name) => typeof measure[name] === 'number');
  return numbers && Array.isArray(measure.parameters) ? (measure as unknown as PairSizes) : null;
}
