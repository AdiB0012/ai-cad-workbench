import { describe, expect, it } from 'vitest';
import { boxMesh } from '../core/mock-mesh';
import type { PartMesh } from '../core/types';
import { MeshLoader } from './loader';

/** A part with one body per handle, as the meshes slice lists it. */
function part(name: string, handles: string[], state: PartMesh['state'] = 'ready'): PartMesh {
  return {
    part: name,
    state,
    bodies: handles.map((handle) => ({ body: 'main', standard_part: handle.startsWith('bolt'), handle, triangles: 12, faces: [], edges: [] })),
    error: null,
  };
}

/** A core whose reads the test lets finish, one handle at a time. */
function core() {
  const reads: string[] = [];
  const waiting = new Map<string, { done: () => void; fail: (why: string) => void }>();
  const read = (handle: string) =>
    new Promise<ArrayBuffer>((resolve, reject) => {
      reads.push(handle);
      waiting.set(handle, {
        done: () => resolve(boxMesh([0, 0, 0], [1, 1, handle.length])),
        fail: (why) => reject(new Error(why)),
      });
    });
  const settle = async () => {
    for (let i = 0; i < 5; i += 1) await Promise.resolve();
  };
  return {
    reads,
    read,
    async finish(handle: string) {
      waiting.get(handle)?.done();
      waiting.delete(handle);
      await settle();
    },
    async fail(handle: string, why: string) {
      waiting.get(handle)?.fail(why);
      waiting.delete(handle);
      await settle();
    },
  };
}

describe('MeshLoader', () => {
  it('draws the bodies in the model order, whatever order their reads end in', async () => {
    const c = core();
    const loader = new MeshLoader(c.read);
    const view = loader.view([part('a', ['h1']), part('b', ['h2'], 'building')]);
    await c.finish('h2');
    await c.finish('h1');
    const loaded = await view;
    expect(loaded?.bodies.map((b) => [b.handle, b.waiting])).toEqual([
      ['h1', false],
      ['h2', true],
    ]);
    expect(loaded?.failed).toEqual([]);
  });

  it('says which bodies are standard parts, so the scene can colour them (F-401)', async () => {
    const c = core();
    const view = new MeshLoader(c.read).view([part('a', ['h1', 'bolt'])]);
    await c.finish('h1');
    await c.finish('bolt');
    expect((await view)?.bodies.map((b) => [b.handle, b.standard])).toEqual([
      ['h1', false],
      ['bolt', true],
    ]);
  });

  it('drops a view that a newer one overtook, and reads each mesh once', async () => {
    const c = core();
    const loader = new MeshLoader(c.read);
    const older = loader.view([part('a', ['h1'])]);
    const newer = loader.view([part('a', ['h1']), part('b', ['h2'])]);
    await c.finish('h2');
    await c.finish('h1');
    await expect(older).resolves.toBeNull();
    expect((await newer)?.bodies.map((b) => b.handle)).toEqual(['h1', 'h2']);
    // Both views wanted h1 while its read was under way: one read.
    expect(c.reads).toEqual(['h1', 'h2']);
  });

  it('keeps the view before, so an undo draws without reading again', async () => {
    const c = core();
    const loader = new MeshLoader(c.read);
    const first = loader.view([part('a', ['before'])]);
    await c.finish('before');
    await first;
    const edit = loader.view([part('a', ['after'])]);
    await c.finish('after');
    await edit;
    // The undo's view is ready at once.
    expect((await loader.view([part('a', ['before'])]))?.bodies.map((b) => b.handle)).toEqual(['before']);
    expect(c.reads).toEqual(['before', 'after']);
    expect(loader.kept).toBe(2);
  });

  it('lets go of meshes two views back', async () => {
    const c = core();
    const loader = new MeshLoader(c.read);
    for (const handle of ['one', 'two', 'three']) {
      const view = loader.view([part('a', [handle])]);
      await c.finish(handle);
      await view;
    }
    expect(loader.kept).toBe(2);
    const back = loader.view([part('a', ['one'])]);
    await c.finish('one');
    await back;
    expect(c.reads).toEqual(['one', 'two', 'three', 'one']);
  });

  it('names a mesh that did not load, and reads it again for the next view', async () => {
    const c = core();
    const loader = new MeshLoader(c.read);
    const view = loader.view([part('a', ['h1']), part('b', ['h2'])]);
    await c.fail('h1', '404 no such mesh');
    await c.finish('h2');
    const loaded = await view;
    expect(loaded?.bodies.map((b) => b.handle)).toEqual(['h2']);
    expect(loaded?.failed).toEqual([['a', '404 no such mesh']]);

    const again = loader.view([part('a', ['h1']), part('b', ['h2'])]);
    await c.finish('h1');
    expect((await again)?.failed).toEqual([]);
    expect(c.reads).toEqual(['h1', 'h2', 'h1']);
  });

  it('drops a view that an empty one overtook, as a ghost whose change was rejected', async () => {
    const c = core();
    const ghost = new MeshLoader(c.read);
    const waiting = ghost.view([part('a', ['staged'])]);
    await expect(ghost.view([])).resolves.toEqual({ bodies: [], failed: [] });
    // The read ends after Reject: nothing is drawn from it.
    await c.finish('staged');
    await expect(waiting).resolves.toBeNull();
  });

  it('takes a mesh the other loader holds without reading it again', async () => {
    const c = core();
    const ghost = new MeshLoader(c.read);
    const model = new MeshLoader(c.read, ghost);
    const shown = ghost.view([part('a', ['staged'])]);
    await c.finish('staged');
    await shown;
    // Accept: the model shows what the ghost showed, and the ghost goes.
    const accepted = model.view([part('a', ['staged'])]);
    await ghost.view([]);
    expect((await accepted)?.bodies.map((b) => b.handle)).toEqual(['staged']);
    expect(c.reads).toEqual(['staged']);
    expect(model.kept).toBe(1);
  });

  it('drops the views under way when it is cleared', async () => {
    const c = core();
    const loader = new MeshLoader(c.read);
    const view = loader.view([part('a', ['h1'])]);
    loader.clear();
    await c.finish('h1');
    await expect(view).resolves.toBeNull();
  });
});
