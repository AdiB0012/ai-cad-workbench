// The glTF files of the core (F-703), read by Khronos' own validator. The core
// writes `plates.glb` in a test of `crates/acw-picture`, which fails when the
// file is out of date.
import { readFileSync } from 'node:fs';
import { validateBytes } from 'gltf-validator';
import { expect, it } from 'vitest';

const plates = () => new Uint8Array(readFileSync(new URL('./viewport/fixtures/plates.glb', import.meta.url)));

it('passes the validator without a remark', async () => {
  const { issues, info } = await validateBytes(plates());
  expect(issues.messages).toEqual([]);
  expect([issues.numErrors, issues.numWarnings]).toEqual([0, 0]);
  // A plate and a pyramid: the plate is in the file once, though it stands in two places.
  expect(info).toMatchObject({ drawCallCount: 2, materialCount: 2 });
});

it('would hear of a file that is broken', async () => {
  const file = plates();
  // The number of points of the first mesh: more than the file holds.
  const text = new TextDecoder('latin1').decode(file);
  const at = text.indexOf('"count":') + '"count":'.length;
  file[at] = '9'.charCodeAt(0);
  const { issues } = await validateBytes(file);
  expect(issues.numErrors).toBeGreaterThan(0);
});
