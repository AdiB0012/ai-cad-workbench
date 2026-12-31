// The mock core's conversations (D-11): what `crates/acw-app/src/chats.rs`
// does with files, kept in memory by project folder.
import type { ChatItem, ChatRun, ChatsView, ChatView, Failure } from './types';

interface Kept {
  item: ChatItem;
  chat: ChatView;
}

/** What becomes of a run that had not ended when its project closed (F-215). */
export type RunAgain = (run: ChatRun) => ChatRun;

const LOST: RunAgain = (run) => ({ ...run, state: 'lost', can_go_on: false });

/** A conversation as it is read back: what was under way when its project closed is over, but for a run that waits `again`. */
function readBack(chat: ChatView, again: RunAgain): ChatView {
  const undecided = (state: string) => state === 'working' || state === 'waiting';
  const runs = chat.runs.map((run) => (undecided(run.state) ? again(run) : run));
  const open = runs.find((run) => run.state === 'waiting');
  const kept = open ? [open.plan, ...open.stages.flatMap((stage) => (stage.state === 'built' ? (stage.plan ?? []) : []))] : [];
  const live = chat.turn !== null || chat.waiting === 'confirmation';
  const last = chat.messages.at(-1);
  const waiting = chat.waiting === 'answers' || chat.waiting === 'approval' || chat.waiting === 'project_plan' ? chat.waiting : null;
  const reply = [...chat.messages].reverse().find((m) => m.role === 'assistant')?.id ?? null;
  return {
    ...chat,
    draft: [],
    turn: null,
    waiting: open ? 'run' : waiting,
    confirming: null,
    nearing: [],
    messages: chat.messages.map((m) => ({
      ...m,
      state: live && m === last ? 'interrupted' : m.state,
      text: m.state === 'streaming' ? '' : m.text,
      images: m.images.map((image) => ({ ...image, kept: false })),
    })),
    plans: chat.plans.map((p) =>
      ['building', 'review', 'running'].includes(p.state) && !kept.includes(p.reply) ? { ...p, state: 'lost', ended: p.ended ?? reply } : p,
    ),
    runs,
  };
}

/** What of a conversation goes into its file. */
const said = ({ messages, plans, proposals, offers }: ChatView) => [messages, plans, proposals.map(({ reply, state }) => [reply, state]), offers];

export class MockChats {
  /** The files of each project folder, by id. */
  private readonly folders = new Map<string, Map<string, Kept>>();
  private folder: string | null = null;
  private current: string | null = null;
  private count = 0;
  /** Why the conversation cannot be written, for a test. */
  saveError: string | null = null;
  /** The conversation came from a file this app did not write, for a test. */
  foreign = false;

  private files(): Map<string, Kept> {
    if (this.folder === null) return new Map();
    const files = this.folders.get(this.folder) ?? new Map<string, Kept>();
    this.folders.set(this.folder, files);
    return files;
  }

  /** The project in `folder` opens, or none with `null`. */
  enter(folder: string | null): void {
    this.folder = folder;
    this.leave();
  }

  /** The panel shows a new conversation; it is listed from its first message on. */
  leave(): void {
    this.current = null;
    this.saveError = null;
    this.foreign = false;
  }

  /** Writes what `chat` has now, as the core does after each step. */
  keep(chat: ChatView): void {
    const first = chat.messages[0];
    if (this.folder === null || !first || this.saveError !== null) return;
    const files = this.files();
    const before = this.current === null ? undefined : files.get(this.current);
    if (before && JSON.stringify(said(before.chat)) === JSON.stringify(said(chat))) return;
    this.current ??= `chat-${++this.count}`;
    const item: ChatItem = {
      id: this.current,
      at: new Date().toISOString(),
      first: first.text.replace(/\s+/g, ' ').trim().slice(0, 200),
      images: first.images.length,
      error: null,
    };
    // The last used goes last here, and first in the list.
    files.delete(item.id);
    files.set(item.id, { item, chat: structuredClone(chat) });
  }

  /** Why leaving `chat` now would lose it: its file cannot be written. */
  unsaved(chat: ChatView): Failure | null {
    if (this.saveError === null || chat.messages.length === 0) return null;
    return { code: 'chat_unsaved', detail: this.saveError };
  }

  /** The id of the conversation used last. */
  last(): string | null {
    return this.items()[0]?.id ?? null;
  }

  /** The conversation `id`, read back, or why it cannot be. A run of it that had not ended is what `again` makes of it. */
  open(id: string, again: RunAgain = LOST): ChatView | { error: string | null } {
    const kept = this.files().get(id);
    if (!kept || kept.item.error !== null) return { error: kept?.item.error ?? null };
    this.leave();
    this.current = id;
    return readBack(structuredClone(kept.chat), again);
  }

  /** The id of the conversation the panel shows. */
  shown(): string | null {
    return this.current;
  }

  isCurrent(id: string): boolean {
    return this.current === id;
  }

  /** Breaks the file of the conversation `id`, for a test. */
  break(id: string, error: string): void {
    const kept = this.files().get(id);
    if (kept) kept.item = { ...kept.item, error };
  }

  private items(): ChatItem[] {
    return [...this.files().values()].map((kept) => kept.item).reverse();
  }

  view(): ChatsView {
    return {
      items: this.items(),
      current: this.current,
      save_error: this.saveError,
      foreign: this.foreign,
    };
  }
}
