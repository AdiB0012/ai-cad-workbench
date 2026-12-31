import { describe, expect, it } from 'vitest';
import { Aside } from './aside.svelte';

/** What stands aside after a kept change made `link`, which `wheel` hid. */
function kept(): Aside {
  const aside = new Aside();
  aside.show(['link']);
  aside.hide(['wheel']);
  aside.over(true);
  return aside;
}

const bodies = (aside: Aside) => [...aside.bodies];

describe('Aside', () => {
  it('collects what hides the parts of a change, and all is as before when it is left', () => {
    const aside = new Aside();
    aside.show(['link']);
    expect(bodies(aside)).toEqual([]);
    aside.hide(['wheel']);
    aside.show(['link', 'lid']);
    aside.hide(['wheel', 'nose']);
    expect(bodies(aside)).toEqual(['wheel', 'nose']);
    aside.over(false);
    expect([bodies(aside), [...aside.parts]]).toEqual([[], []]);
  });

  it('goes on once the change is kept, until something of another part is picked', () => {
    const aside = kept();
    aside.pick(['link']);
    aside.pick([]);
    aside.settle(() => true);
    expect(bodies(aside)).toEqual(['wheel']);
    aside.pick(['link', 'wheel']);
    aside.settle(() => true);
    expect(bodies(aside)).toEqual([]);
  });

  it('lets no body turn solid around the view: that waits until the picture holds each of them whole', () => {
    const aside = kept();
    aside.hide(['nose']);
    aside.pick(['wheel']);
    // A click beside the model takes nothing back.
    aside.pick([]);
    aside.settle((body) => body === 'nose');
    expect(bodies(aside)).toEqual(['wheel', 'nose']);
    aside.settle(() => true);
    expect(bodies(aside)).toEqual([]);

    const back = kept();
    back.pick(['wheel']);
    back.pick(['link']);
    back.settle(() => true);
    expect(bodies(back)).toEqual(['wheel']);
  });

  it('goes on with the next change of the same part, and comes back when that is left', () => {
    const aside = kept();
    aside.show(['link']);
    expect(bodies(aside)).toEqual(['wheel']);
    aside.hide(['nose']);
    // What the form takes does not end it.
    aside.pick(['wheel']);
    aside.settle(() => true);
    expect(bodies(aside)).toEqual(['wheel', 'nose']);
    aside.over(false);
    expect(bodies(aside)).toEqual(['wheel']);
  });

  it('starts anew for a change of another part, and comes back when that is left', () => {
    const aside = kept();
    aside.show(['mast']);
    expect(bodies(aside)).toEqual([]);
    aside.hide(['chassis']);
    aside.over(false);
    expect([bodies(aside), [...aside.parts]]).toEqual([['wheel'], ['link']]);
    aside.show(['mast']);
    aside.hide(['chassis']);
    aside.over(true);
    expect([bodies(aside), [...aside.parts]]).toEqual([['chassis'], ['mast']]);
  });

  it('is nothing after a change that showed no part, and once the view shows something else', () => {
    const aside = kept();
    aside.over(false);
    expect(bodies(aside)).toEqual(['wheel']);
    aside.clear();
    expect(bodies(aside)).toEqual([]);
    aside.over(false);
    expect(bodies(aside)).toEqual([]);
  });
});
