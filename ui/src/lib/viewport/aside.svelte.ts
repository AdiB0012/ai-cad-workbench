// What stands aside, so that the user sees what is new (F-205, F-109;
// docs/architecture.md, "What is new shows"). In Design mode all parts lie
// where they were drawn, most of them at the project's origin, so a new part
// often lies inside older ones. The bodies that hide it are drawn
// see-through while its change waits, and once it is kept until the user
// turns to something else. They turn solid only where the picture holds them
// whole, so none ever closes around the view. `hiding.ts` finds them; this
// only remembers for what they stand aside, and until when.

const NONE: ReadonlySet<string> = new Set();

interface Standing {
  /** The bodies that are see-through, by their keys. */
  bodies: ReadonlySet<string>;
  /** The parts they stand aside for. */
  parts: ReadonlySet<string>;
}

const NOTHING: Standing = { bodies: NONE, parts: NONE };

export class Aside {
  private now = $state.raw<Standing>(NOTHING);
  /** What it was before the change under way first showed something, or `null` as long as it has not. */
  private before: Standing | null = null;
  /** The user picked something of another part since. */
  private left = false;

  get bodies(): ReadonlySet<string> {
    return this.now.bodies;
  }

  get parts(): ReadonlySet<string> {
    return this.now.parts;
  }

  /**
   * The change under way shows `parts`. Those that stand aside for one of
   * them already go on, so nothing flickers from one change of a part to the
   * next. {@link hide} adds what else is in the way.
   */
  show(parts: string[]): void {
    const { now } = this;
    const goesOn = this.before !== null || parts.some((part) => now.parts.has(part));
    this.before ??= now;
    this.left = false;
    this.now = { bodies: goesOn ? now.bodies : NONE, parts: new Set([...(goesOn ? now.parts : NONE), ...parts]) };
  }

  /** `bodies` are in the way too. */
  hide(bodies: string[]): void {
    if (bodies.length > 0) this.now = { ...this.now, bodies: new Set([...this.now.bodies, ...bodies]) };
  }

  /** The change under way is over: `kept`, or left, and then all is as it was before. */
  over(kept: boolean): void {
    if (!kept && this.before) this.now = this.before;
    this.before = null;
  }

  /** The user picked something of `parts`. When one of them is another part, that is what they look at now. */
  pick(parts: string[]): void {
    if (this.before === null && parts.length > 0) this.left = parts.some((part) => !this.now.parts.has(part));
  }

  /** Ends it once the user has left, and `whole` says that the picture holds each of the bodies. */
  settle(whole: (body: string) => boolean): void {
    if (this.left && [...this.now.bodies].every(whole)) this.clear();
  }

  /** The view shows something else, such as another mode or project. */
  clear(): void {
    this.before = null;
    this.left = false;
    if (this.now !== NOTHING) this.now = NOTHING;
  }
}
