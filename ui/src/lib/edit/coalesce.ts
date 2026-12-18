// Live edits send only the newest value (architecture, "Live edits"): while
// one value is on its way to the core, a newer one waits, and a still newer
// one takes its place. So a fast drag rebuilds the values it can keep up
// with and always ends on the last.

export class Coalescer<T> {
  private busy = false;
  private next: { value: T } | null = null;
  private idle: (() => void)[] = [];
  private readonly send: (value: T) => Promise<void>;

  constructor(send: (value: T) => Promise<void>) {
    this.send = send;
  }

  /** Sends `value` now, or after the one on its way, in place of any that waits. */
  push(value: T): void {
    if (this.busy) {
      this.next = { value };
      return;
    }
    void this.run(value);
  }

  /** Drops the value that waits. The one on its way still answers. */
  drop(): void {
    this.next = null;
  }

  /** Resolves once no value is on its way or waiting. */
  settled(): Promise<void> {
    if (!this.busy) {
      return Promise.resolve();
    }
    return new Promise((resolve) => this.idle.push(resolve));
  }

  private async run(value: T): Promise<void> {
    this.busy = true;
    try {
      await this.send(value);
    } catch {
      // The sender shows its own failures; the next value still goes.
    } finally {
      const next = this.next;
      this.next = null;
      if (next) {
        void this.run(next.value);
      } else {
        this.busy = false;
        for (const resolve of this.idle.splice(0)) {
          resolve();
        }
      }
    }
  }
}
