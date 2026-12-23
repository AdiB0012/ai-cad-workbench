// Reads the meshes the core's meshes slice names, for the viewport
// (docs/architecture.md, "Viewport"). A handle names its content, so a mesh
// is read once and kept while the view shows it.
import type { PartMesh } from '../core';
import { parseMesh, type ParsedMesh } from './mesh';

/** One body of a part, with its mesh. */
export interface LoadedBody {
  part: string;
  /** The mesh's handle: the same handle is the same mesh. */
  handle: string;
  mesh: ParsedMesh;
  /** Its part waits for a rebuild, so the mesh may be out of date. */
  waiting: boolean;
  /** Standard parts: bought parts shown for reference (F-401). */
  standard: boolean;
}

/** What to draw for one view of the model. */
export interface LoadedView {
  /** The bodies, in the model's order. */
  bodies: LoadedBody[];
  /** Meshes that did not load, as `[part, why]`. */
  failed: [string, string][];
}

export class MeshLoader {
  /** Parsed meshes by handle: the view's, and the view's before it. */
  private readonly parsed = new Map<string, ParsedMesh>();
  /** Reads under way, so two views that want a mesh read it once. */
  private readonly loading = new Map<string, Promise<ParsedMesh>>();
  private before = new Set<string>();
  /** Counts the views asked for, so an older one that ends late is dropped. */
  private asked = 0;

  /**
   * `read` gives the bytes of the mesh a handle names. A mesh that `other`
   * holds parsed is taken from it without a read: the model's loader takes
   * the meshes of an accepted change from the ghost's (F-205).
   */
  constructor(
    private readonly read: (handle: string) => Promise<ArrayBuffer>,
    private readonly other?: MeshLoader,
  ) {}

  /**
   * Reads every mesh `meshes` names. Resolves to what to draw, or to
   * `null` when a newer view was asked for before this one was ready.
   * A mesh that did not load is read again by the next view that wants it.
   */
  async view(meshes: PartMesh[]): Promise<LoadedView | null> {
    const ticket = (this.asked += 1);
    const wanted = meshes.flatMap((part) =>
      part.bodies.map((body) => ({
        part: part.part,
        handle: body.handle,
        waiting: part.state === 'building',
        standard: body.standard_part,
      })),
    );
    const loaded = await Promise.all(
      wanted.map(async ({ part, handle, waiting, standard }) => {
        try {
          return { body: { part, handle, waiting, standard, mesh: await this.load(handle) } };
        } catch (err) {
          return { failed: [part, err instanceof Error ? err.message : String(err)] as [string, string] };
        }
      }),
    );
    if (ticket !== this.asked) {
      return null;
    }
    // Keep this view's meshes and the view's before, so an undo draws at once.
    const now = new Set(wanted.map((w) => w.handle));
    for (const handle of this.parsed.keys()) {
      if (!now.has(handle) && !this.before.has(handle)) {
        this.parsed.delete(handle);
      }
    }
    this.before = now;
    return {
      bodies: loaded.flatMap((l) => (l.body ? [l.body] : [])),
      failed: loaded.flatMap((l) => (l.failed ? [l.failed] : [])),
    };
  }

  /** How many parsed meshes are kept, for tests. */
  get kept(): number {
    return this.parsed.size;
  }

  /** Lets go of every mesh, and of every view under way. */
  clear(): void {
    this.asked += 1;
    this.parsed.clear();
    this.before = new Set();
  }

  private load(handle: string): Promise<ParsedMesh> {
    const done = this.parsed.get(handle) ?? this.other?.parsed.get(handle);
    if (done) {
      this.parsed.set(handle, done);
      return Promise.resolve(done);
    }
    let pending = this.loading.get(handle);
    if (!pending) {
      pending = this.read(handle)
        .then((bytes) => {
          const mesh = parseMesh(bytes);
          this.parsed.set(handle, mesh);
          return mesh;
        })
        .finally(() => this.loading.delete(handle));
      this.loading.set(handle, pending);
    }
    return pending;
  }
}
