// The mock core's recent projects (ACW-96): what
// `crates/acw-app/src/recent.rs` keeps in the library database, in memory.
import type { RecentItem, RecentView } from './types';

/** How many projects the core's list keeps. */
const MOST = 12;

export class MockRecent {
  private items: RecentItem[] = [];
  private most = MOST;
  /** The pictures, in base64, by folder. */
  private readonly pictures = new Map<string, string>();
  /** Folders that are gone, or on a drive that is not there. */
  private readonly gone = new Set<string>();
  /** Why the list is not kept, for a test. */
  error: string | null = null;

  view(): RecentView {
    return { items: structuredClone(this.items), error: this.error };
  }

  opened(folder: string, name: string, at: string): void {
    const known = this.find(folder);
    this.gone.delete(folder);
    this.items = [{ folder, name, opened_at: at, opened_before: known?.opened_at ?? null, picture: known?.picture ?? null, missing: false }, ...this.items.filter((i) => i.folder !== folder)].slice(0, this.most);
  }

  /** A full list has room for one more until `letGo`, while the user shows where a project is now. */
  hold(): void {
    this.most = MOST + 1;
  }

  letGo(): void {
    this.most = MOST;
    this.items = this.items.slice(0, MOST);
  }

  find(folder: string): RecentItem | undefined {
    return this.items.find((i) => i.folder === folder);
  }

  remove(folder: string): void {
    this.items = this.items.filter((i) => i.folder !== folder);
  }

  /** The project of `from` was found in `to`, which is open now. */
  moved(from: string, to: string): void {
    const [old, found] = [this.find(from), this.find(to)];
    if (!old || !found || old === found || old.name !== found.name) return;
    if (found.picture === null && old.picture !== null) this.setPicture(to, this.pictures.get(from) ?? '');
    found.opened_before ??= old.opened_at;
    this.remove(from);
  }

  /** Whether `folder` holds its project now, as the core finds out with a look at the disk. */
  look(folder: string): boolean {
    const item = this.find(folder);
    const missing = this.gone.has(folder);
    if (item) item.missing = missing;
    return !missing;
  }

  lookAtAll(): void {
    for (const { folder } of this.items) this.look(folder);
  }

  setPicture(folder: string, picture: string): void {
    const item = this.find(folder);
    if (!item || this.pictures.get(folder) === picture) return;
    this.pictures.set(folder, picture);
    // The core names a picture by its digest; a count will do here.
    item.picture = `picture-${this.pictures.size}-${picture.length}`;
  }

  picture(folder: string): string | null {
    return this.find(folder)?.picture ? (this.pictures.get(folder) ?? null) : null;
  }

  /** The projects a test starts with, the last opened first. */
  fill(items: RecentItem[], gone: string[]): void {
    this.items = structuredClone(items);
    this.gone.clear();
    for (const folder of gone) this.gone.add(folder);
  }

  /** The folder goes, or comes back; the list finds out with the next look. */
  setGone(folder: string, gone: boolean): void {
    if (gone) this.gone.add(folder);
    else this.gone.delete(folder);
  }
}
