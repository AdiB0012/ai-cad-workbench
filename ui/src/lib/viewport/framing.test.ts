import { describe, expect, it } from 'vitest';
import { Framing, type Picture } from './framing';

/** The picture holds every part, or none, or every part as something small: all these tests need of it. */
const fits: Picture = { whole: () => true, share: () => 0.8 };
const outgrown: Picture = { whole: () => false, share: () => 3 };
const small: Picture = { whole: () => true, share: () => 0.1 };

/** A project that has opened with `parts`, all built. */
function opened(parts: string[] = []): Framing {
  const framing = new Framing();
  framing.open();
  framing.showModel(parts, false, fits);
  return framing;
}

describe('a component that comes to its place in Assemble mode', () => {
  it('leaves the view as it is where the picture holds it', () => {
    const framing = opened(['plate']);
    expect(framing.showModel(['plate', 'motor'], false, fits, [], ['motor'])).toEqual([]);
    expect(framing.showModel(['plate', 'motor', 'servo'], false, outgrown, [], ['motor', 'servo'])).toEqual(['servo']);
    // A part that is made without a place is framed as anywhere else.
    expect(framing.showModel(['plate', 'motor', 'servo', 'lid'], false, fits, [], ['motor', 'servo'])).toEqual(['lid']);
  });
});

describe('a part that is the mirror image of another one', () => {
  const pair = () => {
    const framing = new Framing((part) => (part === 'right' ? ['left'] : []));
    framing.open();
    framing.showModel(['left', 'plate'], false, fits);
    return framing;
  };

  it('is framed together with it, in the ghost and in the model', () => {
    const framing = pair();
    expect(framing.showGhost(['right'], fits)).toEqual(['right', 'left']);
    // The picture of the pair stays once the change is accepted.
    expect(framing.showModel(['left', 'plate', 'right'], false, fits)).toEqual([]);
    expect(pair().showModel(['left', 'plate', 'right'], false, fits)).toEqual(['right', 'left']);
  });

  it('is framed with it again when the picture gets narrower', () => {
    const framing = pair();
    framing.showGhost(['right'], fits);
    expect(framing.resized(outgrown)).toEqual(['right', 'left']);
  });
});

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

  it('after a rejected one moves the view only when it does not fit, and never one the user moved since the build began', () => {
    const framing = opened();
    framing.begin();
    framing.showGhost(['plate'], fits);
    framing.move();
    framing.showGhost([], fits);
    framing.begin();
    expect(framing.showGhost(['plate'], fits)).toEqual([]);
    expect(framing.showGhost(['plate'], outgrown)).toEqual(['plate']);
    framing.showGhost([], fits);
    framing.begin();
    framing.move();
    expect(framing.showGhost(['plate'], outgrown)).toEqual([]);
    // Nor was it seen when the user turned away from its first preview.
    framing.showGhost([], fits);
    framing.begin();
    expect(framing.showGhost(['plate'], outgrown)).toEqual(['plate']);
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

describe('a change that makes a part outgrow the picture', () => {
  /** The picture held all of `parts` until now. */
  const chassis = ['chassis'];

  it('takes the view to all that the picture held', () => {
    const framing = opened(['chassis', 'wheel']);
    framing.begin();
    expect(framing.showGhost(chassis, outgrown, ['chassis', 'wheel'])).toEqual(['chassis', 'wheel']);
    // It is asked again only when the part outgrows it once more.
    expect(framing.showGhost(chassis, fits, ['chassis', 'wheel'])).toEqual([]);
    expect(framing.showModel(['chassis', 'wheel'], false, fits, ['chassis', 'wheel'])).toEqual([]);
  });

  it('leaves a view alone that did not hold the part, such as one close to a hole', () => {
    const framing = opened(chassis);
    framing.begin();
    expect(framing.showGhost(chassis, outgrown, [])).toEqual([]);
    expect(framing.showModel(chassis, false, outgrown, [])).toEqual([]);
  });

  it('counts a move of the view since the change began, and none before', () => {
    const framing = opened(chassis);
    framing.move();
    framing.begin();
    expect(framing.showGhost(chassis, outgrown, chassis)).toEqual(chassis);
    framing.move();
    expect(framing.showGhost(chassis, outgrown, chassis)).toEqual([]);
    expect(framing.showModel(chassis, false, outgrown, chassis)).toEqual([]);
  });

  it('does the same for an edit by hand and an undo, though the user turned the view before', () => {
    const framing = opened(chassis);
    expect(framing.showModel(chassis, false, outgrown, chassis)).toEqual(chassis);
    framing.move();
    framing.edited();
    expect(framing.showModel(chassis, false, outgrown, chassis)).toEqual(chassis);
    // The user moves the view while the part is rebuilt.
    framing.edited();
    framing.move();
    expect(framing.showModel(chassis, false, outgrown, chassis)).toEqual([]);
  });

  it('asks about each part by itself, as a box around several has corners further out', () => {
    const framing = opened(['chassis', 'wheel']);
    framing.begin();
    const each: Picture = { ...fits, whole: (parts) => parts.length === 1 };
    expect(framing.showGhost(chassis, each, ['chassis', 'wheel'])).toEqual([]);
    expect(framing.resized(each, ['chassis', 'wheel'])).toEqual([]);
    expect(framing.showModel(['chassis', 'wheel'], false, each, ['chassis', 'wheel'])).toEqual([]);
  });

  it('keeps an undo from framing a part that it brings back', () => {
    const framing = opened(['chassis', 'wheel']);
    framing.edited();
    framing.showModel(chassis, false, fits, chassis);
    framing.edited();
    expect(framing.showModel(['chassis', 'wheel'], false, fits, chassis)).toEqual([]);
  });

  it('frames a new part alone, though others outgrow the picture too', () => {
    const framing = opened(chassis);
    framing.begin();
    expect(framing.showGhost(['chassis', 'wheel'], outgrown, chassis)).toEqual(['wheel']);
  });

  it('leaves the view alone for a bought part that comes to a place in the picture (F-404)', () => {
    const framing = opened(chassis);
    framing.begin();
    expect(framing.showGhost(['motor'], fits, chassis, ['motor'])).toEqual([]);
    // The user accepts, and puts another in by hand.
    expect(framing.showModel(['chassis', 'motor'], false, fits, chassis, ['motor'])).toEqual([]);
    framing.edited();
    expect(framing.showModel(['chassis', 'motor', 'servo'], false, fits, chassis, ['motor', 'servo'])).toEqual([]);
    // One that the picture does not hold is framed, and so is one that lies nowhere.
    framing.begin();
    expect(framing.showGhost(['battery'], outgrown, [], ['battery'])).toEqual(['battery']);
    expect(framing.showGhost(['receiver'], fits)).toEqual(['receiver']);
  });

  it('waits with a project that opens until all is there', () => {
    const framing = new Framing();
    framing.open();
    framing.showModel(chassis, true, fits);
    framing.move();
    framing.begin();
    expect(framing.showModel(['chassis', 'wheel'], true, outgrown, chassis)).toEqual([]);
  });

  it('is framed again when the picture gets narrower, and a saved part without a change is not', () => {
    const framing = opened(['chassis', 'wheel']);
    framing.begin();
    expect(framing.resized(outgrown, ['chassis', 'wheel'])).toEqual([]);
    framing.showGhost(chassis, fits, ['chassis', 'wheel']);
    expect(framing.resized(fits, ['chassis', 'wheel'])).toEqual([]);
    // Only the wheel does not fit, and it does not change.
    expect(framing.resized({ ...fits, whole: (parts) => !parts.includes('wheel') }, ['chassis', 'wheel'])).toEqual([]);
    expect(framing.resized(outgrown, ['chassis', 'wheel'])).toEqual(['chassis', 'wheel']);
    framing.move();
    expect(framing.resized(outgrown, ['chassis', 'wheel'])).toEqual([]);
  });
});

describe('a size that is half typed (F-107)', () => {
  it('comes back to a new part that was a thousand times larger on the way', () => {
    const framing = opened(['chassis']);
    framing.begin();
    expect(framing.showGhost(['plate'], fits)).toEqual(['plate']);
    // "5 m", and then "5 mm".
    expect(framing.showGhost(['plate'], outgrown)).toEqual(['plate']);
    expect(framing.showGhost(['plate'], small)).toEqual(['plate']);
    expect(framing.showGhost(['plate'], fits)).toEqual([]);
    // It did not have to grow first: the core may have answered "5 m" as the first value.
    expect(framing.showGhost(['plate'], small)).toEqual(['plate']);
  });

  it('leaves a view alone that the user put where it is, however small the part is in it', () => {
    const framing = opened();
    framing.begin();
    framing.showGhost(['plate'], outgrown);
    framing.move();
    expect(framing.showGhost(['plate'], small)).toEqual([]);
    framing.showGhost([], small);
    expect(framing.showModel(['plate'], false, small)).toEqual([]);
  });

  it.each(['the ghost goes', 'the model comes'])('frames what was added, though the ghost still showed the value before it: %s first', (first) => {
    for (const [picture, what] of [[small, ['plate']], [outgrown, ['plate']], [fits, []]] as [Picture, string[]][]) {
      const framing = opened(['chassis']);
      framing.begin();
      framing.showGhost(['plate'], fits);
      const ghost = () => framing.showGhost([], picture);
      const model = () => framing.showModel(['chassis', 'plate'], false, picture);
      const [one, other] = first === 'the ghost goes' ? [ghost, model] : [model, ghost];
      expect(one()).toEqual([]);
      expect(other()).toEqual(what);
      // That was it: a later edit of the part moves nothing.
      expect(framing.showModel(['chassis', 'plate'], false, small)).toEqual([]);
    }
  });

  it('knows nothing of the last form once another one begins', () => {
    const framing = opened(['chassis']);
    framing.begin();
    framing.showGhost(['plate'], outgrown);
    framing.showGhost([], fits);
    framing.begin();
    framing.showModel(['chassis', 'plate'], false, fits);
    expect(framing.showModel(['chassis', 'plate'], false, small)).toEqual([]);
  });

  it('gives the view back that it stepped away from, once the saved parts fit there again', () => {
    const framing = opened(['chassis', 'wheel']);
    framing.move();
    framing.begin();
    expect(framing.returns(fits.whole)).toBe(false);
    expect(framing.showGhost(['chassis'], outgrown, ['chassis', 'wheel'])).toEqual(['chassis', 'wheel']);
    expect(framing.returns(outgrown.whole)).toBe(false);
    expect(framing.showGhost(['chassis'], small)).toEqual(['chassis', 'wheel']);
    expect(framing.returns(fits.whole)).toBe(true);
    framing.returned(true);
    expect(framing.users).toBe(true);
    expect(framing.returns(fits.whole)).toBe(false);
    // The form is still open, and the next value may be too large again.
    expect(framing.showGhost(['chassis'], outgrown, ['chassis'])).toEqual(['chassis']);
  });

  it('gives nothing back after the user moved the view, nor with an undo later on', () => {
    for (const later of ['move', 'edited', 'begin', 'fitted'] as const) {
      const framing = opened(['chassis']);
      framing.begin();
      framing.showGhost(['chassis'], outgrown, ['chassis']);
      framing[later]();
      expect(framing.returns(fits.whole), later).toBe(false);
      expect(framing.showModel(['chassis'], false, small, ['chassis']), later).toEqual([]);
    }
  });
});

describe('the parts that are new without a preview', () => {
  it('are those a hand edit made, and none that came with the project, a ghost or an undo', () => {
    const framing = opened(['chassis']);
    expect(framing.fresh).toEqual([]);
    framing.showModel(['chassis', 'motor'], false, fits);
    expect(framing.fresh).toEqual(['motor']);
    framing.showModel(['chassis', 'motor'], false, fits);
    expect(framing.fresh).toEqual([]);
    framing.showModel(['chassis'], false, fits);
    framing.showModel(['chassis', 'motor'], false, fits);
    expect(framing.fresh).toEqual([]);
    framing.begin();
    framing.showGhost(['lid'], fits);
    framing.showModel(['chassis', 'motor', 'lid'], false, fits);
    expect(framing.fresh).toEqual([]);
  });
});

describe('a rejected change', () => {
  it('leaves its new part as one that never showed', () => {
    const framing = opened(['chassis']);
    framing.begin();
    expect(framing.showGhost(['wheel'], fits)).toEqual(['wheel']);
    framing.showGhost([], fits);
    framing.undone(false);
    expect(framing.users).toBe(false);
    framing.begin();
    expect(framing.showGhost(['wheel'], fits)).toEqual(['wheel']);
    // The saved part has shown before.
    expect(framing.showGhost(['chassis'], fits)).toEqual([]);
  });

  it('gives the view back to the user who had put it there', () => {
    const framing = opened(['chassis']);
    expect(framing.users).toBe(false);
    framing.move();
    expect(framing.users).toBe(true);
    framing.begin();
    expect(framing.users).toBe(true);
    framing.showGhost(['wheel'], fits);
    expect(framing.users).toBe(false);
    framing.showGhost([], fits);
    framing.undone(true);
    expect(framing.users).toBe(true);
    // So a part that comes without a form does not move it until the next build.
    expect(framing.showModel(['chassis'], false, outgrown, ['chassis'])).toEqual([]);
  });
});
