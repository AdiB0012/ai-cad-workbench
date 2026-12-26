import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { Core } from './types';

/** The real core, through Tauri IPC. */
export const tauriCore: Core = {
  invoke: (command, args) => invoke(command, args),
  listen: (event, handler) => listen(event, (message) => handler(message.payload as never)),
  // `mesh://localhost/<handle>`, or `http://mesh.localhost/<handle>` on Windows.
  mesh: async (handle) => {
    const reply = await fetch(convertFileSrc(handle, 'mesh'));
    if (!reply.ok) {
      throw new Error(`mesh ${handle.slice(0, 12)}…: ${reply.status} ${await reply.text()}`);
    }
    return reply.arrayBuffer();
  },
  // `mesh://localhost/image/<file>`. The slash stays one: the core reads the path.
  image: async (file) => {
    const reply = await fetch(`${convertFileSrc('image', 'mesh')}/${file}`);
    if (!reply.ok) {
      throw new Error(`image ${file.slice(0, 12)}…: ${reply.status} ${await reply.text()}`);
    }
    return reply.blob();
  },
};
