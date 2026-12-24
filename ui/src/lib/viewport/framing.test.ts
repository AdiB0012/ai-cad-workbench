import { describe, expect, it } from 'vitest';
import { Framing } from './framing';

/** The picture holds every part, or none: all these tests need of it. */
const fits = () => true;
const outgrown = () => false;

/** A project that has opened with `parts`, all built. */
function opened(parts: string[] = []): Framing {
  const framing = new Framing();
  framing.open();
  framing.showModel(parts, false, fits);
  return framing;
}

describe('a project that opens', () => {
  it('is framed again with each part that is built, whichever comes first', () => {
    const framing = new Framing();
    framing.open();
    expect(framing.showModel([], true, fits)).toEqual([]);
    expect(framing.showModel(['knob'], true, fits)).toEqual(['knob']);
    // A patch that builds nothing new moves nothing.
    expect(framing.showModel(['knob'], true, fits)).toEqual([]);
    expect(framing.showModel(['knob', 'plate'], true, fits)).toEqual(['knob', 'plate']);
    expect(framing.showModel(['knob', 'lid', 'plate'], false, fits)).toEqual(['knob', 'lid', 'plate']);
  });

  it('stays where the user puts the view meanwhile, until they fit it', () => {
    const framing = new Framing();
    framing.open();
    framing.showModel(['knob'], true, fits);
    framing.move();
    expect(framing.showModel(['knob', 'lid'], true, outgrown)).toEqual([]);
    framing.fitted();
    expect(framing.showModel(['knob', 'lid', 'plate'], false, fits)).toEqual(['knob', 'lid', 'plate']);
  });

  it('keeps the view of a user who then opens a form while parts are still built', () => {
    const framing = new Framing();
    framing.open();
    framing.showModel(['knob'], true, fits);
    framing.move();
    framing.begin();
    expect(framing.showModel(['knob', 'lid'], true, outgrown)).toEqual([]);
    // The form's own new part is framed all the same.
    expect(framing.showGhost(['plate'], fits)).toEqual(['plate']);
  });

  it('starts anew after another project', () => {
    const framing = opened(['plate']);
    framing.move();
    framing.open();
    expect(framing.showModel(['plate'], false, fits)).toEqual(['plate']);
  });

  it('is left alone once it is open, also when a part grows out of the picture', () => {
    const framing = opened(['knob', 'plate']);
    expect(framing.showModel(['knob', 'plate'], true, outgrown)).toEqual([]);
    expect(framing.showModel(['knob', 'plate'], false, outgrown)).toEqual([]);
    expect(framing.showGhost(['plate'], outgrown)).toEqual([]);
  });
});

describe('the first preview of a new part', () => {
  it('is framed once, alone, and accepting it moves nothing', () => {
    const framing = opened(['chassis']);
    framing.begin();
    expect(framing.showGhost(['chassis', 'wheel'], fits)).toEqual(['wheel']);
    expect(framing.showGhost(['chassis', 'wheel'], fits)).toEqual([]);
    framing.move();
    expect(framing.showModel(['chassis', 'wheel'], false, outgrown)).toEqual([]);
    expect(framing.showGhost([], outgrown)).toEqual([]);
    // Later previews change a part that has a shape.
    framing.begin();
    expect(framing.showGhost(['wheel'], outgrown)).toEqual([]);
  });

  it('is framed though the user moved the view before the build', () => {
    const framing = opened();
    framing.move();
    framing.begin();
    expect(framing.showGhost(['plate'], fits)).toEqual(['plate']);
  });

  it('is not framed when the user moved the view during the build, nor is the part it becomes', () => {
    const framing = opened();
    framing.begin();
    framing.move();
    expect(framing.showGhost(['plate'], outgrown)).toEqual([]);
    expect(framing.showModel(['plate'], false, outgrown)).toEqual([]);
  });

  it('is followed while its sizes grow, but not once the user moved the view', () => {
    const framing = opened();
    framing.begin();
    expect(framing.showGhost(['plate'], fits)).toEqual(['plate']);
    expect(framing.showGhost(['plate'], outgrown)).toEqual(['plate']);
    framing.move();
    expect(framing.showGhost(['plate'], outgrown)).toEqual([]);
  });

  it('after a rejected one moves only a view the user left alone', () => {
    const framing = opened();
    framing.begin();
    framing.showGhost(['plate'], fits);
    framing.showGhost([], fits);
    framing.begin();
    expect(framing.showGhost(['plate'], outgrown)).toEqual(['plate']);
    framing.move();
    framing.showGhost([], fits);
    framing.begin();
    expect(framing.showGhost(['plate'], outgrown)).toEqual([]);
  });

  it('counts a part that was deleted as new, but only at the next build or form', () => {
    const framing = opened(['plate']);
    framing.showModel([], false, fits);
    framing.move();
    framing.begin();
    expect(framing.showGhost(['plate'], fits)).toEqual(['plate']);
  });

  it('fits again when the picture gets another shape, while the view is as the app left it', () => {
    const framing = opened();
    expect(framing.resized(outgrown)).toEqual([]);
    framing.begin();
    framing.showGhost(['plate'], fits);
    expect(framing.resized(fits)).toEqual([]);
    expect(framing.resized(outgrown)).toEqual(['plate']);
    framing.move();
    expect(framing.resized(outgrown)).toEqual([]);
  });

  it('leaves the camera alone once the part is saved, whatever shape the picture gets', () => {
    const framing = opened(['chassis']);
    expect(framing.resized(outgrown)).toEqual([]);
    framing.begin();
    framing.showGhost(['chassis', 'wheel'], fits);
    framing.showModel(['chassis', 'wheel'], false, fits);
    framing.showGhost([], fits);
    expect(framing.resized(outgrown)).toEqual([]);
  });
});

describe('a part made by hand', () => {
  it('is framed when it had no preview, wherever the user looked', () => {
    const framing = opened(['chassis']);
    framing.move();
    expect(framing.showModel(['chassis', 'plate'], false, fits)).toEqual(['plate']);
  });

  it('is not framed again when it comes back with an undo', () => {
    const framing = opened(['plate']);
    framing.fitted();
    framing.showModel([], false, fits);
    expect(framing.showModel(['plate'], false, outgrown)).toEqual([]);
  });
});
