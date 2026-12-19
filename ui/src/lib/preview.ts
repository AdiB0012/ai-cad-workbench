// The preview's list of changes (F-205): the rows the plan card shows from
// the core's preview slice, each with its value before and after. The core
// compares the two models; this only words and formats what it sent.
// Lengths show to 0.01 mm (NF-21).
import type { FieldChange, InputValue, Measured, PreviewView, Valued } from './core';
import type { MessageKey } from './i18n/index.svelte';

/** One row of the preview's list. */
export interface PreviewRow {
  /** What changed, such as `base_t` or `motor_mount.base: distance_mm`. */
  label: string;
  /** The value before the change, or `null` for something new. */
  before: string | null;
  /** The value after the change, or `null` for something gone. */
  after: string | null;
  /** A word for what happened, such as "new", "removed" or "moved". */
  note: string | null;
}

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

/** A length, an angle or a count as the app shows it. */
function quantity(field: string, n: number): string {
  if (field.endsWith('_mm')) return `${n.toFixed(2)} mm`;
  if (field.endsWith('_deg')) return `${n.toFixed(2)} deg`;
  return String(n);
}

function isExpr(value: InputValue): value is { expr: string } {
  return (
    typeof value === 'object' &&
    value !== null &&
    !Array.isArray(value) &&
    Object.keys(value).length === 1 &&
    typeof (value as { expr?: unknown }).expr === 'string'
  );
}

/** A field's value as the list shows it, or `null` for a list or group, which shows as changed. */
function fieldText(field: string, value: InputValue): string | null {
  const name = field.split('.').at(-1) ?? field;
  if (typeof value === 'number') return quantity(name, value);
  if (typeof value === 'string') return value;
  if (isExpr(value)) return value.expr;
  return null;
}

/** A parameter's value, or its expression when it does not evaluate. */
function valued(v: Valued): string {
  return v.value ?? v.expression;
}

const AXES = ['X', 'Y', 'Z'] as const;

function length(mm: number): string {
  return `${mm.toFixed(2)} mm`;
}

function size(m: Measured): string {
  return `${m.size_mm.map((n) => n.toFixed(2)).join(' × ')} mm`;
}

function volume(m: Measured): string {
  return `${(m.volume_mm3 / 1000).toFixed(2)} cm³`;
}

/** A field's row: before and after, or a word when the value is a list. */
function fieldRow(label: string, change: FieldChange, t: Translate): PreviewRow {
  const { field, before, after } = change;
  if (field === 'suppressed') {
    const word = (off: InputValue) => t(off === true ? 'preview.suppressed' : 'preview.active');
    return { label, before: word(before), after: word(after), note: null };
  }
  const was = before === null ? null : fieldText(field, before);
  const now = after === null ? null : fieldText(field, after);
  const listed = (before !== null && was === null) || (after !== null && now === null);
  if (listed) {
    return { label: `${label}: ${field}`, before: null, after: null, note: t('preview.changed') };
  }
  const note = before === null ? t('preview.new') : after === null ? t('preview.removed') : null;
  return { label: `${label}: ${field}`, before: was, after: now, note };
}

/**
 * The rows of the preview: the named parameters first, then each part with
 * its size along each axis and its volume where they change, its own
 * fields and its features. A new part shows its whole size.
 */
export function previewRows(preview: PreviewView, t: Translate): PreviewRow[] {
  const rows: PreviewRow[] = [];
  for (const p of preview.parameters) {
    let before = p.before ? valued(p.before) : null;
    let after = p.after ? valued(p.after) : null;
    // The same value written another way: show what was written.
    if (p.before && p.after && before === after) {
      before = p.before.expression;
      after = p.after.expression;
    }
    const note = p.before === null ? t('preview.new') : p.after === null ? t('preview.removed') : null;
    rows.push({ label: p.name, before, after, note });
  }
  for (const part of preview.parts) {
    if (part.change !== 'changed') {
      rows.push({
        label: part.part,
        before: null,
        after: null,
        note: t(part.change === 'added' ? 'preview.newPart' : 'preview.removedPart'),
      });
    }
    if (part.change === 'removed') continue;
    const [was, now] = [part.before, part.after];
    if (now && was) {
      // Only the sizes that change, axis by axis, as the plan's checks name them.
      AXES.forEach((axis, i) => {
        const [a, b] = [length(was.size_mm[i]!), length(now.size_mm[i]!)];
        if (a !== b) rows.push({ label: t('preview.sizeAlong', { part: part.part, axis }), before: a, after: b, note: null });
      });
    } else if (now) {
      rows.push({ label: t('preview.size', { part: part.part }), before: null, after: size(now), note: null });
    }
    if (now && (!was || volume(was) !== volume(now))) {
      rows.push({
        label: t('preview.volume', { part: part.part }),
        before: was ? volume(was) : null,
        after: volume(now),
        note: null,
      });
    }
    for (const field of part.fields) {
      rows.push(fieldRow(part.part, field, t));
    }
    for (const feature of part.features) {
      const label = `${part.part}.${feature.id}`;
      if (feature.change === 'added' || feature.change === 'removed') {
        const added = feature.change === 'added';
        rows.push({
          label,
          before: added ? null : feature.kind,
          after: added ? feature.kind : null,
          note: t(added ? 'preview.new' : 'preview.removed'),
        });
        continue;
      }
      if (feature.moved) {
        rows.push({ label, before: null, after: null, note: t('preview.moved') });
      }
      for (const field of feature.fields) {
        rows.push(fieldRow(label, field, t));
      }
    }
  }
  return rows;
}
