// When the view frames parts by itself (F-109, docs/architecture.md,
// "Viewport"): the first time each part shows a shape, saved or as a
// preview, and when a change pushes out of the picture what it held. A size
// that is half typed can be a thousand times too large, so the view follows
// what shrinks as well, as long as the app put it where it is. The camera is
// the user's otherwise, so what they do with it ends that. It says which
// parts to frame and moves no camera, so it can be tested without WebGL.

/** Whether the picture holds a box around all of `parts` that shows. */
export type Whole = (parts: string[]) => boolean;

/** What the picture shows of some parts. */
export interface Picture {
  whole: Whole;
  /** How large a box around all of `parts` that shows is in the picture: 1 as it is framed, less the smaller it is. */
  share: (parts: string[]) => number;
}

/** What the app framed is framed again once it is this small, beside how large it was framed. */
const LEAST_SHARE = 0.5;

/**
 * Whether the picture cuts one of `parts`. A box around several has corners
 * further out than any of them, so each is asked about by itself.
 */
const cuts = (parts: string[], whole: Whole) => parts.some((part) => !whole([part]));

export class Framing {
  /** The parts the model has a shape of. */
  private model = new Set<string>();
  /** The parts the ghost of a waiting change shows. */
  private ghost = new Set<string>();
  /** The parts whose shape has shown since the project opened, so all of the model's too. */
  private readonly seen = new Set<string>();
  /** The parts the model has had a shape of since the project opened. */
  private readonly saved = new Set<string>();
  /** The parts framed last. */
  private framed: string[] = [];
  /** The new parts the ghost showed last, until the model shows them in its place or something else starts. */
  private made: string[] = [];
  /** The saved parts the view stepped back for, for a change that is still under way or was made just now. */
  private stepped: string[] = [];
  /** The parts the model showed for the first time just now, which no ghost had shown and no project brought as it opened. */
  fresh: string[] = [];
  /** Parts of the project still wait for their first rebuild. */
  private opening = false;
  /** The user moved the view since the start of what is under way, such as a build. */
  private moved = false;
  /** The user moved the view since the app last framed something. */
  private placed = false;

  /**
   * `beside` names what a new part is looked at with: the part a mirrored
   * one is the image of. The two are a pair, and one alone would look as if
   * the other had gone.
   */
  constructor(private readonly beside: (part: string) => string[] = () => []) {}

  /** Another project opens, or none is open now. */
  open(): void {
    this.model = new Set();
    this.ghost = new Set();
    this.seen.clear();
    this.saved.clear();
    this.made = [];
    this.fitted();
    this.opening = true;
  }

  /**
   * Something starts that may show a new part: a build, a form or a
   * previewed fix. What the user did with the view before says nothing
   * about that part, and neither does a deleted part of the same name.
   */
  begin(): void {
    this.edited();
    this.made = [];
    for (const part of this.saved) {
      if (!this.model.has(part)) {
        this.saved.delete(part);
        this.seen.delete(part);
      }
    }
  }

  /**
   * The model got a new revision, and no build, form or preview was under
   * way: an edit by hand, an undo or a redo. It starts and ends at once, so
   * what the user did with the view before does not count.
   */
  edited(): void {
    this.moved = false;
    this.stepped = [];
  }

  /** The user turned, moved or zoomed the view, or picked one: it stays there. */
  move(): void {
    this.moved = true;
    this.placed = true;
    this.stepped = [];
  }

  /** The view was fitted to all it shows, which gives it back to the app. */
  fitted(): void {
    this.moved = false;
    this.placed = false;
    this.framed = [];
    this.stepped = [];
  }

  /** The user put the view where it is: they moved it since the app last framed something. */
  get users(): boolean {
    return this.placed;
  }

  /**
   * The change the view moved for was rejected, and the view is back where
   * it was before: as if the change had never shown. `users` says that the
   * user had put it there.
   */
  undone(users: boolean): void {
    for (const part of this.seen) {
      if (!this.saved.has(part)) this.seen.delete(part);
    }
    this.made = [];
    this.fitted();
    if (users) this.move();
  }

  /**
   * Whether the view, which stepped back for a change, can go where it was
   * before: the parts it stepped back for fit there again, such as once "5 m"
   * has become "5 mm". `whole` asks about the picture from there.
   */
  returns(whole: Whole): boolean {
    return this.stepped.length > 0 && !cuts(this.stepped, whole);
  }

  /** The view went back there. `users` says that the user had put it there. The change goes on, so the view may step back again. */
  returned(users: boolean): void {
    this.fitted();
    this.placed = users;
  }

  /**
   * The parts to frame now that the model shows `parts`; `building` says
   * whether some still wait for a rebuild, and `held` which ones the picture
   * held whole until now. `placed` as in {@link inPlace}.
   */
  showModel(parts: Iterable<string>, building: boolean, picture: Picture, held: string[] = [], placed: string[] = []): string[] {
    this.model = new Set(parts);
    for (const part of this.model) this.saved.add(part);
    this.fresh = [];
    if (this.opening) {
      // A project opens part by part: the view frames all it has so far.
      this.opening = building;
      return this.next([...this.model, ...this.drafted()], !this.placed, picture);
    }
    this.inPlace(placed.filter((part) => this.model.has(part)), picture.whole);
    // A part that comes back, as with an undo, has shown before. A shape made
    // by hand shows at once: there was no wait to move the view in.
    const first = [...this.model].filter((part) => !this.seen.has(part));
    this.fresh = first;
    const next = this.next([...first, ...this.drafted(), ...this.settled()], first.length > 0 || !this.moved, picture);
    return next.length > 0 ? next : this.outgrown(held, picture);
  }

  /**
   * The parts to frame now that the ghost shows `parts`; `held` are those the
   * picture held whole until now. `placed` as in {@link inPlace}.
   */
  showGhost(parts: Iterable<string>, picture: Picture, held: string[] = [], placed: string[] = []): string[] {
    this.ghost = new Set(parts);
    this.inPlace(placed.filter((part) => this.ghost.has(part)), picture.whole);
    const drafted = this.drafted();
    if (drafted.length > 0) this.made = drafted;
    const next = this.next([...drafted, ...this.settled()], !this.moved, picture);
    return next.length > 0 ? next : this.outgrown(held, picture);
  }

  /**
   * The parts to frame again now that the picture has another shape: those
   * framed last, when some of them no longer shows, and what the picture
   * `held` until now, when it cuts a part that a waiting change alters. A
   * saved part is framed again only while its project opens.
   */
  resized(picture: Picture, held: string[] = []): string[] {
    const { whole } = picture;
    const drafted = this.drafted();
    const paired = (part: string) => this.framed.some((made) => drafted.includes(made) && this.beside(made).includes(part));
    const parts = this.framed.filter((part) => this.opening || drafted.includes(part) || paired(part));
    if (!this.placed && parts.length > 0 && !whole(parts)) return parts;
    const altered = held.filter((part) => this.ghost.has(part) && this.model.has(part));
    return cuts(altered, whole) ? this.outgrown(held, picture) : [];
  }

  /**
   * All that the picture `held`, when a change made some of it too large for
   * it or moved it away, as a motor does that is put on a plate. So the view
   * steps back and loses nothing. A view the user moved since the start of
   * what is under way stays, and so does one that did not hold the part
   * before, such as one close to a hole. When the change makes the parts it
   * stepped back for much smaller again, it comes closer again.
   */
  private outgrown(held: string[], picture: Picture): string[] {
    if (this.moved) return [];
    const parts = cuts(held, picture.whole) ? held : this.shrunk(this.stepped, picture) ? this.stepped : [];
    if (parts.length === 0) return [];
    this.fitted();
    this.framed = this.stepped = parts;
    return parts;
  }

  /** Whether the app framed `parts` last, and they have become small in the picture since. */
  private shrunk(parts: string[], { share }: Picture): boolean {
    return !this.placed && parts.length > 0 && parts.every((part) => this.framed.includes(part)) && share(parts) < LEAST_SHARE;
  }

  /**
   * The new parts of a change, once: when the model shows them and their
   * ghost is gone. What the user added is what they typed last, and the ghost
   * may still have shown what they typed on the way.
   */
  private settled(): string[] {
    const { made } = this;
    if (made.some((part) => this.ghost.has(part) || !this.model.has(part))) return [];
    this.made = [];
    return made;
  }

  /** Parts that came to a place which the user looks at: where the picture holds one, the view stays. */
  private inPlace(placed: string[], whole: Whole): void {
    for (const part of placed) if (whole([part])) this.seen.add(part);
  }

  /** The ghost's parts that the model has no shape of yet. */
  private drafted(): string[] {
    return [...this.ghost].filter((part) => !this.model.has(part));
  }

  /**
   * Of `parts`, those to frame while `free` says that the view is not the
   * user's: all of them when one was never seen. After that only when they
   * do not fit the picture or have become small in it, as while the user
   * types a size or when a rejected part comes again. So the view does not
   * jump with every value.
   */
  private next(parts: string[], free: boolean, picture: Picture): string[] {
    if (parts.length === 0) return [];
    const unseen = parts.some((part) => !this.seen.has(part));
    for (const part of parts) this.seen.add(part);
    const all = [...new Set([...parts, ...parts.flatMap(this.beside)])];
    if (!free || (!unseen && picture.whole(all) && !this.shrunk(all, picture))) return [];
    this.fitted();
    this.framed = all;
    return all;
  }
}
