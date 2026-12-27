// The mock core's programs from outside (F-310, NF-15): what
// `crates/acw-app/src/clients.rs` tells the window about its MCP server.
import type { ClientsView, ClientsWay } from './types';

export class MockClients {
  on = false;
  connected: ClientsView['connected'] = [];
  /** Why the server cannot start, for a test. */
  error: string | null = null;
  /** Why the keychain did not take the way in, for a test. */
  unkept: string | null = null;
  private port = 41234;
  private count = 0;

  /** The slice; `works` is the program that works in the conversation. */
  view(localOnly: boolean, works: string | null): ClientsView {
    const state = !this.on ? 'off' : localOnly ? 'local_only' : this.error !== null ? 'failed' : 'on';
    return {
      on: this.on,
      state,
      error: state === 'failed' ? this.error : null,
      address: state === 'on' ? this.address() : null,
      unkept: state === 'on' ? this.unkept : null,
      connected: this.connected.map((client) => ({ ...client, works: client.name === works })),
    };
  }

  connect(name: string): void {
    this.connected = [...this.connected, { id: ++this.count, name, works: false }];
  }

  leave(name: string): void {
    this.connected = this.connected.filter((client) => client.name !== name);
  }

  /** Cuts every program off: the next server has another port and token. */
  end(): void {
    this.connected = [];
    this.port++;
  }

  /** What a program over HTTP needs. The token is a word of the mock's own. */
  way(): ClientsWay {
    return { address: this.address(), token: `mock-token-of-port-${this.port}` };
  }

  private address(): string {
    return `http://127.0.0.1:${this.port}/mcp`;
  }
}
