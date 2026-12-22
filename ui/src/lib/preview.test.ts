import { describe, expect, it } from 'vitest';
import type { MadeFor, PreviewView } from './core';
import type { MessageKey } from './i18n/index.svelte';
import { previewRows } from './preview';

/** Names the message and its values, so a test sees what the list asked for. */
const t = (key: MessageKey, params: Record<string, string | number> = {}) =>
  Object.keys(params).length === 0 ? key : `${key}(${Object.values(params).join(',')})`;

const EMPTY: PreviewView = { parameters: [], targets: [], parts: [], meshes: [] };

function madeFor(material: string, own = false): MadeFor {
  return {
    name: `p1s_${material.toLowerCase()}`,
    own,
    target: {
      printer: { id: 'bambu-lab-p1s', name: 'P1S' },
      nozzle_mm: 0.4,
      nozzle_material: 'stainless_steel',
      plate: { id: 'textured_pei', name: 'Textured PEI' },
      material: { id: material.toLowerCase(), name: material },
      calibrated: false,
    },
    error: null,
    kept: null,
  };
}

describe('the preview list (F-205)', () => {
  it('lists each parameter with its value before and after, and new and removed ones', () => {
    const rows = previewRows(
      {
        ...EMPTY,
        parameters: [
          { name: 'base_t', before: { expression: '4 mm', value: '4.00 mm' }, after: { expression: '7 mm', value: '7.00 mm' } },
          // The same value written another way shows what was written.
          { name: 'gap', before: { expression: '1 mm', value: '1.00 mm' }, after: { expression: '0.5 mm * 2', value: '1.00 mm' } },
          { name: 'rib_t', before: null, after: { expression: 'base_t / 2', value: '3.50 mm' } },
          { name: 'old', before: { expression: 'nope + 1', value: null }, after: null },
        ],
      },
      t,
    );
    expect(rows).toEqual([
      { label: 'base_t', before: '4.00 mm', after: '7.00 mm', note: null },
      { label: 'gap', before: '1 mm', after: '0.5 mm * 2', note: null },
      { label: 'rib_t', before: null, after: '3.50 mm', note: 'preview.new' },
      { label: 'old', before: 'nope + 1', after: null, note: 'preview.removed' },
    ]);
  });

  it('lists what the project and a part are made for, before and after (F-800)', () => {
    const line = (material: string) => `P1S · target.nozzle(0.4) · ${material} · Textured PEI`;
    const rows = previewRows(
      {
        ...EMPTY,
        targets: [
          { part: null, before: madeFor('PLA'), after: madeFor('PETG') },
          { part: 'tyre', before: null, after: madeFor('TPU', true) },
          { part: 'lid', before: madeFor('PLA'), after: madeFor('PLA', true) },
          { part: 'wing', before: madeFor('PLA', true), after: madeFor('PLA') },
          { part: 'nose', before: madeFor('PLA', true), after: madeFor('PLA', true) },
        ],
      },
      t,
    );
    expect(rows).toEqual([
      { label: 'target.madeFor', before: line('PLA'), after: line('PETG'), note: null },
      { label: 'target.madeForOf(tyre)', before: null, after: line('TPU'), note: null },
      { label: 'target.madeForOf(lid)', before: null, after: line('PLA'), note: 'target.own' },
      { label: 'target.madeForOf(wing)', before: null, after: line('PLA'), note: 'preview.targetDefault' },
      { label: 'target.madeForOf(nose)', before: null, after: line('PLA'), note: 'preview.targetValues' },
    ]);
  });

  it('shows only the sizes that change, axis by axis, and the volume to 0.01 cm³', () => {
    const rows = previewRows(
      {
        ...EMPTY,
        parts: [
          {
            part: 'plate',
            change: 'changed',
            fields: [],
            features: [],
            before: { size_mm: [60, 40, 4], volume_mm3: 9600 },
            after: { size_mm: [60, 40.001, 7], volume_mm3: 16800 },
          },
          // The volume alone changes: a hole.
          {
            part: 'gear',
            change: 'changed',
            fields: [],
            features: [],
            before: { size_mm: [40, 40, 8], volume_mm3: 10000 },
            after: { size_mm: [40, 40, 8], volume_mm3: 9900 },
          },
        ],
      },
      t,
    );
    expect(rows).toEqual([
      { label: 'preview.sizeAlong(plate,Z)', before: 'preview.mm(4.00)', after: 'preview.mm(7.00)', note: null },
      { label: 'preview.volume(plate)', before: 'preview.cm3(9.60)', after: 'preview.cm3(16.80)', note: null },
      { label: 'preview.volume(gear)', before: 'preview.cm3(10.00)', after: 'preview.cm3(9.90)', note: null },
    ]);
  });

  it('words each kind of feature change, and a list that changed as changed', () => {
    const rows = previewRows(
      {
        ...EMPTY,
        parts: [
          {
            part: 'plate',
            change: 'changed',
            fields: [{ field: 'aliases.top', before: null, after: 'body.end' }],
            features: [
              {
                id: 'body',
                kind: 'extrude',
                change: 'changed',
                moved: false,
                fields: [
                  { field: 'distance_mm', before: 4, after: { expr: 'base_t' } },
                  { field: 'linear.count', before: 3, after: 4 },
                  { field: 'angle_deg', before: 0, after: 90 },
                ],
              },
              {
                id: 'outline',
                kind: 'sketch',
                change: 'changed',
                moved: true,
                fields: [
                  { field: 'suppressed', before: false, after: true },
                  { field: 'entities', before: [{ id: 'a' }], after: [{ id: 'b' }] },
                ],
              },
              { id: 'bore', kind: 'hole', change: 'added', moved: false, fields: [] },
              { id: 'round', kind: 'fillet', change: 'removed', moved: false, fields: [] },
            ],
            before: null,
            after: null,
          },
        ],
      },
      t,
    );
    expect(rows).toEqual([
      { label: 'plate: aliases.top', before: null, after: 'body.end', note: 'preview.new' },
      { label: 'plate.body: distance_mm', before: 'preview.mm(4.00)', after: 'base_t', note: null },
      { label: 'plate.body: linear.count', before: '3', after: '4', note: null },
      { label: 'plate.body: angle_deg', before: 'preview.deg(0.00)', after: 'preview.deg(90.00)', note: null },
      { label: 'plate.outline', before: null, after: null, note: 'preview.moved' },
      { label: 'plate.outline', before: 'preview.active', after: 'preview.suppressed', note: null },
      { label: 'plate.outline: entities', before: null, after: null, note: 'preview.changed' },
      { label: 'plate.bore', before: null, after: 'hole', note: 'preview.new' },
      { label: 'plate.round', before: 'fillet', after: null, note: 'preview.removed' },
    ]);
  });

  it('names a new part with its whole size, and a removed part alone', () => {
    const rows = previewRows(
      {
        ...EMPTY,
        parts: [
          {
            part: 'cover',
            change: 'added',
            fields: [],
            features: [{ id: 'lid', kind: 'extrude', change: 'added', moved: false, fields: [] }],
            before: null,
            after: { size_mm: [20, 10, 2], volume_mm3: 400 },
          },
          {
            part: 'old',
            change: 'removed',
            fields: [],
            features: [],
            before: { size_mm: [1, 1, 1], volume_mm3: 1 },
            after: null,
          },
        ],
      },
      t,
    );
    expect(rows).toEqual([
      { label: 'cover', before: null, after: null, note: 'preview.newPart' },
      { label: 'preview.size(cover)', before: null, after: 'preview.box(20.00,10.00,2.00)', note: null },
      { label: 'preview.volume(cover)', before: null, after: 'preview.cm3(0.40)', note: null },
      { label: 'cover.lid', before: null, after: 'extrude', note: 'preview.new' },
      { label: 'old', before: null, after: null, note: 'preview.removedPart' },
    ]);
  });
});
