// The pictures of a build as the mocked core answers them (F-206): the ones
// the core drew of a plate like the mocked motor mount, for every part.
// Which parts get some follows crates/acw-app/src/pictures.rs.
import drawn from './mock-pictures.json';
import type { BuildPictures, PartPicture, PreviewView } from './types';

/** How many parts get pictures, as in the core (`acw-agent`). */
const MAX_LOOK_PARTS = 3;

const PICTURES: PartPicture[] = [
  { view: 'front', cut: null, png: drawn.front },
  { view: 'right', cut: null, png: drawn.right },
  { view: 'top', cut: null, png: drawn.top },
  { view: 'isometric', cut: null, png: drawn.isometric },
  { view: 'section', cut: { axis: 'Y', at_mm: 0 }, png: drawn.section },
];

/** The pictures of the parts `preview` changes. */
export function mockPictures(preview: PreviewView | null): BuildPictures {
  const parts = (preview?.meshes ?? []).filter((m) => m.bodies.length > 0).map((m) => m.part);
  return {
    parts: parts.slice(0, MAX_LOOK_PARTS).map((part) => ({ part, pictures: structuredClone(PICTURES) })),
    others: parts.slice(MAX_LOOK_PARTS),
  };
}
