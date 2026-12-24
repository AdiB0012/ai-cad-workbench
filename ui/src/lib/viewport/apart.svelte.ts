// The exploded view of Assemble mode (F-109): the parts of the
// assembly move apart in the view, each along the way it comes off, and back
// to where they stand. How far is the window's own state (`View.apart`), so
// nothing of it reaches the model (AD-01). `explode.ts` works out the ways;
// this file draws them, and takes the camera along to see all of it.
import { cubicInOut } from 'svelte/easing';
import { Tween, prefersReducedMotion } from 'svelte/motion';
import { comeApartInSlices, type Vec3 } from './explode';
import type { LoadedBody } from './loader';
import type { ViewportScene, Viewpoint } from './scene';
import type { Piece } from './stands';

/** The way of one piece of the assembly, in mm. */
export interface Spread {
  /** Its bodies in the scene. */
  keys: string[];
  /** From where it stands to where it goes. */
  by: Vec3;
  /** The part of that it goes with what it comes off. The rest is its own way, along one axis. */
  from: Vec3;
  /** The middle of the box around it where it stands. */
  middle: Vec3;
}

/** How long the parts take to move apart, or back, in ms. */
const GLIDE_MS = 600;

/** A way of the camera, made while the drawn share goes from `start` to `end`. */
interface Journey {
  from: Viewpoint;
  to: Viewpoint;
  start: number;
  end: number;
}

export class Apart {
  /** The ways of all pieces, or `null` while the assembly is whole. */
  spreads = $state.raw<Spread[] | null>(null);
  private readonly drawn = new Tween(0, { easing: cubicInOut });
  /** Names the pieces the ways are for, or are being worked out for. */
  private wanted = '';
  /** The share asked for last. */
  private asked = 0;
  /** Where the camera was before, and where it was put to see everything apart. */
  private before: Viewpoint | null = null;
  private there: Viewpoint | null = null;
  private journey: Journey | null = null;
  private closing = false;

  /** `onend` is called once every part is back where it stands. */
  constructor(private readonly onend: () => void) {}

  /** The share of its way at which each piece is drawn now, from 0 to 1. */
  get share(): number {
    return this.drawn.current;
  }

  /** Draws the parts of `pieces` at `share` of their way, which the first time they go there at their own pace. */
  open(scene: ViewportScene, share: number, pieces: Piece[], loaded: LoadedBody[]): void {
    const key = JSON.stringify(pieces.map((piece) => [piece.key, piece.bodies.map((body) => [body.key, body.pose])]));
    this.asked = share;
    if (this.closing) {
      // Asked for again on the way back: the parts turn round where they are. The camera
      // comes along, unless the user has taken it meanwhile.
      this.closing = false;
      this.go(scene, share, (this.journey && this.there) ?? scene.viewpoint);
    }
    if (key !== this.wanted) {
      this.wanted = key;
      void this.workOut(scene, key, pieces, loaded);
    } else if (this.spreads && share !== this.drawn.target) {
      // The user moves the slider: the parts follow at once, and the camera is where it was going.
      if (this.journey) scene.goTo(this.journey.to);
      this.journey = null;
      void this.drawn.set(share, { duration: 0 });
    }
  }

  private async workOut(scene: ViewportScene, key: string, pieces: Piece[], loaded: LoadedBody[]): Promise<void> {
    const units = pieces.map((piece) => ({
      key: piece.key,
      bodies: piece.bodies.flatMap(({ part, handle, pose }) => {
        const body = loaded.find((b) => b.part === part && b.handle === handle);
        return body ? [{ mesh: body.mesh, pose }] : [];
      }),
    }));
    const steps = await comeApartInSlices(units, () => key !== this.wanted);
    if (!steps) return;
    const keysOf = new Map(pieces.map((piece) => [piece.key, piece.bodies.map((body) => body.key)]));
    const spreads = steps.map(({ key: piece, by, from, middle }) => ({ keys: keysOf.get(piece) ?? [], by, from, middle }));
    const first = this.spreads === null;
    // What shows changed, as with a hidden part: a camera that is where it was put follows, one the user moved stays.
    const follows = first || (this.there !== null && same(this.journey?.to ?? scene.viewpoint, this.there));
    if (first) this.before = scene.viewpoint;
    this.spreads = spreads;
    const goal = scene.viewpointApart(spreads);
    if (first) {
      this.go(scene, this.asked, goal);
    } else if (follows && this.journey) {
      this.journey.to = goal;
    } else if (follows) {
      scene.goTo(goal);
    }
    if (follows) this.there = goal;
  }

  /** Puts every part back, at its own pace or `atOnce`, and the camera with them. */
  close(scene: ViewportScene, atOnce: boolean): void {
    // Ways that are still being worked out are not waited for.
    if (this.spreads === null) this.wanted = '';
    if (this.spreads === null || (this.closing && !atOnce)) return;
    if (!this.closing) {
      // The camera goes back to where it was. One the user moved meanwhile
      // keeps its direction and sees the whole assembly.
      const left = this.journey?.to ?? scene.viewpoint;
      if (!this.there || !same(left, this.there)) this.before = scene.viewpointApart([]);
      this.there = left;
    }
    const goal = this.closing ? this.journey?.to : this.before;
    if (atOnce) {
      this.end(scene);
      if (goal) scene.goTo(goal);
      return;
    }
    this.closing = true;
    this.go(scene, 0, goal ?? scene.viewpoint);
  }

  /** Forgets the parts and where the camera was, as with another project: the camera stays. */
  drop(scene: ViewportScene): void {
    this.wanted = '';
    if (this.spreads !== null) this.reset(scene);
  }

  /** The user turned, moved or zoomed the view: it is theirs from here on. */
  moved(): void {
    this.journey = null;
  }

  private go(scene: ViewportScene, share: number, to: Viewpoint): void {
    this.journey = { from: scene.viewpoint, to, start: this.drawn.current, end: share };
    const duration = prefersReducedMotion.current ? 0 : GLIDE_MS;
    void this.drawn.set(share, { duration });
    // Nothing to wait for: the share may be what it was.
    if (duration === 0 || this.drawn.current === share) this.step(scene);
  }

  /** Draws the parts and the camera at the share they are at now. */
  step(scene: ViewportScene): void {
    const share = this.drawn.current;
    if (this.spreads === null) return;
    scene.setApart(this.spreads, share);
    if (this.journey) {
      const { from, to, start, end } = this.journey;
      const along = start === end ? 1 : (share - start) / (end - start);
      if (along >= 1) this.journey = null;
      scene.goTo(along >= 1 ? to : between(from, to, along));
    }
    if (this.closing && share === 0) this.end(scene);
  }

  private end(scene: ViewportScene): void {
    this.reset(scene);
    this.onend();
  }

  private reset(scene: ViewportScene): void {
    void this.drawn.set(0, { duration: 0 });
    this.wanted = '';
    this.spreads = null;
    this.before = this.there = this.journey = null;
    this.closing = false;
    scene.setApart([], 0);
  }
}

/** Whether two viewpoints are the same but for the last digits. */
function same(a: Viewpoint, b: Viewpoint): boolean {
  const slack = 1e-4 * b.distance;
  return a.target.distanceTo(b.target) < slack && Math.abs(a.distance - b.distance) < slack && a.direction.distanceTo(b.direction) < 1e-4;
}

function between(a: Viewpoint, b: Viewpoint, share: number): Viewpoint {
  const direction = a.direction.clone().lerp(b.direction, share);
  return {
    target: a.target.clone().lerp(b.target, share),
    // Two opposite directions have no middle: then the camera waits until it is past it.
    direction: direction.lengthSq() < 1e-6 ? a.direction.clone() : direction.normalize(),
    distance: a.distance + (b.distance - a.distance) * share,
  };
}
