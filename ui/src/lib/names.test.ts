import { afterEach, describe, expect, it } from 'vitest';
import type { PartView, PreviewView } from './core';
import { featureName, freePartName, fullName, learnNames, nameTaken, partName, partNames, pathName, placeName, readable, tidied } from './names.svelte';

const part = (id: string, name: string, ...features: [string, string][]) =>
  ({ id, name, features: features.map(([feature, called]) => ({ id: feature, name: called })) }) as unknown as PartView;
const drafted = (id: string, name: string, ...features: [string, string][]) => {
  const view = part(id, name, ...features);
  return { part: id, name, features: view.features } as unknown as PreviewView['parts'][number];
};
const previewed = (...parts: PreviewView['parts']) => ({ parts }) as unknown as PreviewView;

const MOUNT = part('motor_mount', 'Motorhalter vorn', ['holes', 'Bearing seat']);

describe('names in the window (D-03)', () => {
  afterEach(() => learnNames([], null));

  it('makes a name of an id, as the core does', () => {
    expect(['motor_mount', 'lid', 'm3_nuts', 'joint_1_pin_holes', '_'].map(readable)).toEqual(['Motor mount', 'Lid', 'M3 nuts', 'Joint 1 pin holes', '_']);
  });

  it('says what the model calls a part and a feature, and reads an id it does not know', () => {
    learnNames([MOUNT], null);
    expect(partNames(['motor_mount', 'front_wing'])).toEqual(['Motorhalter vorn', 'Front wing']);
    expect(featureName('motor_mount', 'holes')).toBe('Bearing seat');
    expect(featureName('motor_mount', 'old_rib')).toBe('Old rib');
    // Another part's feature of the same id has its own name.
    expect(featureName('lid', 'holes')).toBe('Holes');
    expect(fullName('motor_mount', 'holes')).toBe('Motorhalter vorn · Bearing seat');
    expect([pathName('motor_mount/holes'), pathName('wheelbase')]).toEqual(['Motorhalter vorn · Bearing seat', 'wheelbase']);
    // The first place of a part has its id. The others were named.
    expect([placeName('motor_mount', 'motor_mount'), placeName('spare', 'motor_mount')]).toEqual(['Motorhalter vorn', 'spare']);
  });

  it('knows what a preview adds, and keeps the names of today until it is accepted', () => {
    const renamed = drafted('motor_mount', 'Motor holder', ['holes', 'Seat'], ['rib', 'Stiff rib']);
    learnNames([MOUNT], previewed(renamed, drafted('cover', 'Deckel', ['shell', 'Schale'])));
    expect(partNames(['motor_mount', 'cover'])).toEqual(['Motorhalter vorn', 'Deckel']);
    expect(['holes', 'rib'].map((id) => featureName('motor_mount', id))).toEqual(['Bearing seat', 'Stiff rib']);
    expect(featureName('cover', 'shell')).toBe('Schale');
    learnNames([MOUNT], null);
    expect(partName('cover')).toBe('Cover');
  });

  it('finds the part that has a name already, whatever its capitals and spaces', () => {
    const parts = [MOUNT, part('lid', 'Lid')];
    expect(tidied('  Motorhalter \n vorn ')).toBe('Motorhalter vorn');
    expect(nameTaken(parts, 'lid', ' motorhalter  VORN ')).toBe(MOUNT);
    expect(nameTaken(parts, null, 'LID')?.id).toBe('lid');
    // Its own name is free, and so is the id of a part that has another name.
    expect(nameTaken(parts, 'lid', 'LID')).toBeNull();
    expect(nameTaken(parts, 'lid', 'Motor mount')).toBeNull();
  });

  it('finds a name for a new part that no other one has', () => {
    const parts = [part('wheel', 'Wheel'), part('spare', 'wheel 2')];
    expect(freePartName('Tyre', parts)).toBe('Tyre');
    expect(freePartName('Wheel', parts)).toBe('Wheel 3');
  });
});
