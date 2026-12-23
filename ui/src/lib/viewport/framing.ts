// When the view frames parts by itself (F-109, docs/architecture.md,
// "Viewport"): the first time each part shows a shape, saved or as a
// preview. The camera is the user's otherwise, so what they do with it
// ends that. It says which parts to frame and moves no camera, so it can be
// tested without WebGL.

/** Whether all of `parts` that shows is inside the picture. */
export type Whole = (parts: string[]) => boolean;

export class Framing {
  /** The parts the model has a shape of. */
  private model = new Set<string>();
  /** The parts the ghost of a waiting change shows. */
  private ghost = new Set<string>();
  /** The parts whose shape has shown since the project opened. */
  private readonly seen = new Set<string>();
  /** The parts framed last. */
  private framed: string[] = [];
  /** Parts of the project still wait for their first rebuild. */
  private opening = false;
  /** The user moved the view since the start of what is under way, such as a build. */
  private moved = false;
  /** The user moved the view since the app last framed something. */
  private placed = false;

  /** Another project opens, or none is open now. */
  open(): void {
    this.model = new Set();
    this.ghost = new Set();
    this.seen.clear();
    this.fitted();
    this.opening = true;
  }

  /**
   * Something starts that may show a new part: a build, a form or a
   * previewed fix. What the user did with the view before says nothing
   * about that part.
   */
  begin(): void {
    this.moved = false;
  }

  /** The user turned, moved or zoomed the view, or picked one: it stays there. */
  move(): void {
    this.moved = true;
    this.placed = true;
  }

  /** The view was fitted to all it shows, which gives it back to the app. */
  fitted(): void {
    this.moved = false;
    this.placed = false;
    this.framed = [];
  }

  /** The parts to frame now that the model shows `parts`; `building` says whether some still wait for a rebuild. */
  showModel(parts: Iterable<string>, building: boolean, whole: Whole): string[] {
    const before = this.model;
    this.model = new Set(parts);
    // A project opens part by part: the view frames all it has so far.
    const first = [...this.model].filter((part) => this.opening || !before.has(part));
    // A shape made by hand shows at once: there was no wait to move the view in.
    const atOnce = !this.opening && first.some((part) => !this.seen.has(part));
    this.opening &&= building;
    return this.next([...first, ...this.drafted()], atOnce, whole);
  }

  /** The parts to frame now that the ghost shows `parts`. */
  showGhost(parts: Iterable<string>, whole: Whole): string[] {
    this.ghost = new Set(parts);
    return this.next(this.drafted(), false, whole);
  }

  /** The parts to frame again now that the picture has another shape: those framed last, when some of them no longer shows. */
  resized(whole: Whole): string[] {
    return this.placed || this.framed.length === 0 || whole(this.framed) ? [] : this.framed;
  }

  /** The ghost's parts that the model has no shape of yet. */
  private drafted(): string[] {
    return [...this.ghost].filter((part) => !this.model.has(part));
  }

  /**
   * Of `parts`, which have a shape for the first time, those to frame: all
   * of them when one was never seen. After that only while the view is as
   * the app left it, and only when they outgrow it, as while the user types
   * a size. So the view does not jump with every value.
   */
  private next(parts: string[], atOnce: boolean, whole: Whole): string[] {
    if (parts.length === 0) return [];
    const unseen = parts.some((part) => !this.seen.has(part));
    for (const part of parts) this.seen.add(part);
    if (!(unseen && (atOnce || !this.moved)) && (this.placed || whole(parts))) return [];
    this.fitted();
    this.framed = parts;
    return parts;
  }
}
