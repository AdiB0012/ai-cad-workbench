// A size as large as on the real thing (F-103): `3400 mm / scale` in an
// expression. The window shows and takes the `3400 mm` alone, and the core
// works out the rest, so nobody divides by a scale here (AD-04).
import type { ParameterView } from '../core/types';

/** What a size of the real thing is divided by, at the end of its expression. */
const TIED = /^(.+?)\s*\/\s*scale$/;
/** A number with its unit, or a name: it needs no brackets before the `/`. */
const ONE = /^(?:-?\d+(?:\.\d+)?(?:\s*[A-Za-z]+)?|[A-Za-z_]\w*)$/;

/** Whether the bracket that opens `text` closes at its end, so the two hold all of it. */
function inBrackets(text: string): boolean {
  if (!text.startsWith('(') || !text.endsWith(')')) return false;
  let depth = 0;
  for (const [i, letter] of [...text].entries()) {
    depth += letter === '(' ? 1 : letter === ')' ? -1 : 0;
    if (depth === 0) return i === text.length - 1;
  }
  return false;
}

/** The size on the real thing that `parameter` is written as, such as `3400 mm`, or `null` where it is written another way. */
export function realSize({ expression, to_scale }: Pick<ParameterView, 'expression' | 'to_scale'>): string | null {
  const size = to_scale === 'follows' ? TIED.exec(expression.trim())?.[1] : undefined;
  if (size === undefined) return null;
  if (ONE.test(size)) return size;
  return inBrackets(size) ? size.slice(1, -1).trim() : null;
}

/** Whether the user can let `parameter` follow the scale of a project at 1 to `one_to`, or keep it from that. */
export function canFollow(parameter: ParameterView, one_to: number): boolean {
  const { to_scale } = parameter;
  return one_to !== 1 && (to_scale === 'can' || to_scale === 'proposed' || realSize(parameter) !== null);
}

/** The expression of a size that is `real` on the real thing. One that names the scale itself stays as it is. */
export function scaled(real: string): string {
  if (real === '' || /\bscale\b/.test(real)) return real;
  return `${ONE.test(real) ? real : `(${real})`} / scale`;
}

/** The expression that keeps the size a parameter has now at 1 to `one_to`, and no longer follows the scale. */
export function untied(real: string, one_to: number): string {
  return `${ONE.test(real) ? real : `(${real})`} / ${one_to}`;
}
