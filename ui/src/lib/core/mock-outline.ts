// The mocked core's outline of a flat face (F-703): the numbers of the motor
// mount, whose plate has a hole in it. A face of its side is not one of a
// sheet, so it has no thickness.
import type { ExportedOutline } from './types';

export function mockOutline(face: string): ExportedOutline {
  const flat = /\.(end|start)$/.test(face);
  return flat ? { size_mm: [60, 40], holes: 1, thickness_mm: 4 } : { size_mm: [60, 4], holes: 0 };
}
