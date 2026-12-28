<script lang="ts">
  // The component library (F-400, F-402; docs/architecture.md, "Component
  // library"): the motors, servos, batteries and other bought parts to
  // design around. It takes almost the whole window: the list with its
  // search on the left, the picked component beside it, to read. The form
  // opens only on Edit, New component and Copy. The window sends the
  // values; the core decides which still cite a source and keeps the user's
  // components in the library database. Nothing is saved before Save, and
  // what is typed is not dropped before the user says so. An empty form also
  // takes the maker's files, which fill it in (F-403).
  import { getContext, onMount, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { ComponentView, Failure, FileOffer } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { decidedBy, filled, goodUrl, pickedFor, UNDECIDED, waitingFor, type Decided } from '../lib/component-files';
  import { copyOf, draftOf, formOf, type ComponentForm as Form } from '../lib/component-form';
  import { byCategory, categoryOf, nameOf } from '../lib/component-list';
  import { bodyText, componentTitle } from '../lib/component-text';
  import { failureMessage, t, type MessageKey } from '../lib/i18n/index.svelte';
  import { openTool } from '../lib/menu/design-bar';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import ComponentFiles from './ComponentFiles.svelte';
  import ComponentForm from './ComponentForm.svelte';
  import ComponentPage from './ComponentPage.svelte';
  import Icon from './Icon.svelte';
  import Modal from './Modal.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');
  const menu = getContext<EditMenu>('menu');

  const ORIGINS: Record<ComponentView['origin'], MessageKey> = {
    built_in: 'components.origin.builtIn',
    edited: 'components.origin.edited',
    added: 'components.origin.added',
  };

  const list = $derived(core.components.components);
  let query = $state('');
  const found = $derived(byCategory(list, query));
  /** The component the user picked; the first one until then. `null` for one the library does not have. */
  const shown = $derived((view.component === null ? list[0] : list.find((c) => c.id === view.component)) ?? null);
  /** Whether it was opened at a component that only the project has, such as one the user deleted here. */
  const missing = $derived(view.component !== null && shown === null);

  /**
   * The open form: what it holds, what it held at first, and the component
   * it changes, or `null` for a new one. `null` while the user reads. `files`
   * is there while the maker's files can fill it in: what the user decided
   * over them, and where they are from. `n` numbers the forms.
   */
  interface Open {
    n: number;
    id: string | null;
    start: Form;
    form: Form;
    files: { decided: Decided; url: string } | null;
  }
  let open = $state.raw<Open | null>(null);
  let forms = 0;
  const fields = $derived(open?.files ? core.componentFiles.fields : []);
  /** What the form shows: what the files say, under what the user typed and picked. */
  const form = $derived(open?.files ? filled(open.form, open.start, open.files.decided, fields, core.componentFiles.step_file !== null) : (open?.form ?? null));
  /** The fields the files leave to the user. */
  const waiting = $derived(open?.files && form ? waitingFor(form, open.files.decided, fields) : []);
  /** The form that takes files. The core forgets them with it, also when another new one takes its place. */
  const takesFiles = $derived(open?.files ? open.n : null);
  $effect(() => {
    if (takesFiles === null) return;
    core.openComponentFiles(true);
    return () => core.openComponentFiles(false);
  });
  const changes = $derived(open === null || open.id === null ? null : (list.find((c) => c.id === open!.id) ?? null));
  /** Whether the user changed something in the open form. */
  const touched = $derived(open !== null && (JSON.stringify(form) !== JSON.stringify(open.start) || (open.files?.url ?? '') !== ''));

  const busy = $derived(core.changingComponent);
  /** Why the core refused the last command, until the next one works, and the component it was about if another one shows. */
  let refused = $state.raw<{ failure: Failure; about?: string } | null>(null);
  /** The step that waits for the user's OK. `then` is where the user was going when typed values would be lost. */
  let asking = $state.raw<{ kind: 'restore' | 'delete' } | { kind: 'discard'; then: () => void } | null>(null);

  let root = $state<HTMLElement>();
  let search = $state<HTMLInputElement>();
  let content = $state<HTMLElement>();
  onMount(() => {
    search?.focus();
    return () => {
      // The next time it opens at the first one again.
      if (missing) view.component = null;
    };
  });

  /** Puts the focus on the first of `selector` once it shows: the button the user pressed may be gone. */
  function focusOn(selector: string): void {
    void tick().then(() => root?.querySelector<HTMLElement>(selector)?.focus());
  }

  /** What has the focus now, to give it back later. */
  const focused = () => (document.activeElement instanceof HTMLElement && root?.contains(document.activeElement) ? document.activeElement : null);

  /** Gives the focus back to `from`, or to the button that took its place, or else to `selector`. */
  function focusBack(from: HTMLElement | null, selector: string): void {
    void tick().then(() => {
      const action = from?.dataset.action;
      const same = from?.isConnected ? from : action ? root?.querySelector<HTMLElement>(`[data-action="${action}"]`) : null;
      (same ?? root?.querySelector<HTMLElement>(selector))?.focus();
    });
  }

  /** Shows the component `id` to read. */
  function show(id: string | null): void {
    open = null;
    refused = null;
    asking = null;
    view.component = id;
    content?.scrollTo({ top: 0 });
  }

  /** Opens the form with `form`, to change the component `id` or to add one, from its maker's files if `files` says so. */
  function write(id: string | null, form: Form, files = false): void {
    open = { n: ++forms, id, start: form, form, files: files ? { decided: UNDECIDED, url: '' } : null };
    refused = null;
    asking = null;
    content?.scrollTo({ top: 0 });
    focusOn(id === null ? '#component-model' : '#component-maker');
  }

  /** Changes the form: from here on it holds the user's values. */
  function edit(change: (form: Form) => void): void {
    if (!open || !form) return;
    const next = structuredClone(form);
    change(next);
    open = { ...open, form: next, files: open.files && { ...open.files, decided: decidedBy(open.files.decided, form, next) } };
  }

  /** The user takes `offer` for the field `name`, or leaves the field empty with none. */
  function decide(name: string, offer: FileOffer | null): void {
    if (!open?.files || !form) return;
    open = { ...open, form, files: { ...open.files, decided: pickedFor(open.files.decided, name, offer) } };
    // The button is gone: the next field to decide on has the focus, or Save.
    void tick().then(() => showNext() || root?.querySelector<HTMLElement>('[data-action="components.save"]')?.focus());
  }

  /** Brings the first field that waits into sight, with the focus on what to pick there. */
  function showNext(): boolean {
    const next = root?.querySelector<HTMLElement>('.wait button, select.waits');
    next?.closest('.wait')?.scrollIntoView({ block: 'center' });
    next?.focus();
    return next != null;
  }

  const unchecked = $derived(waiting.filter((field) => field.state === 'check'));
  function takeAll(): void {
    if (!open?.files || !form) return;
    const decided = unchecked.reduce((all, field) => pickedFor(all, field.name, field.offers[0]!), open.files.decided);
    open = { ...open, form, files: { ...open.files, decided } };
  }

  /** What had the focus when the question came. */
  let asked: HTMLElement | null = null;

  function ask(what: NonNullable<typeof asking>): void {
    asked = focused();
    asking = what;
    focusOn('[data-action="components.cancel"]');
  }

  /** Goes on with `then`, after a question if the user would lose what they typed. A form that is being saved stays until then. */
  function leave(then: () => void): void {
    if (busy && open) return;
    if (touched) ask({ kind: 'discard', then });
    else then();
  }

  /** Back from the form to the component. */
  function read(): void {
    show(shown?.id ?? null);
    focusOn('[data-action="components.edit"]');
  }

  const close = () => leave(() => view.closeDialog());

  /** Escape takes one step back: from the question, from the form, then out of the library. */
  function onkeydown(event: KeyboardEvent): void {
    if (event.key !== 'Escape' || event.isComposing || view.problem) return;
    event.preventDefault();
    if (asking) stay();
    else if (open) leave(read);
    else close();
  }

  /** Takes the question back. */
  function stay(): void {
    asking = null;
    focusBack(asked, open ? '#component-model' : '[data-action="components.edit"]');
  }

  const hasFiles = $derived(open?.files !== null && (core.componentFiles.step_file !== null || core.componentFiles.datasheet !== null));
  const badUrl = $derived(hasFiles && open?.files ? !goodUrl(open.files.url) : false);
  const checked = $derived(form ? draftOf(form) : null);
  /** The fields that hold no number yet. A form nobody typed in does not start out red. */
  const bad = $derived(new Set([...(touched ? (checked?.bad ?? []) : []), ...(badUrl ? ['files.url'] : [])]));
  const reason = $derived<MessageKey>(
    bad.has('model')
      ? 'components.needsModel'
      : badUrl
        ? 'components.files.badUrl'
        : [...bad].every((name) => name.endsWith('.count'))
          ? 'components.notWhole'
          : 'components.notANumber',
  );
  const editable = $derived(core.components.editable && !busy);
  /** Whether the form holds a component the library does not: saving it would change something. */
  const savable = $derived(
    !!checked?.draft &&
      waiting.length === 0 &&
      !badUrl &&
      (!changes?.spec || JSON.stringify(checked.draft) !== JSON.stringify(draftOf(formOf(changes.spec)).draft)),
  );
  const title = $derived(form ? componentTitle(form) || (changes ? nameOf(changes) : t('components.new')) : shown ? nameOf(shown) : '');

  async function save(): Promise<void> {
    if (!open || !checked?.draft) return;
    const from = focused();
    const id = await core.saveComponent(open.id, checked.draft, open.files?.url.trim());
    if (id !== null) {
      show(id);
      focusOn('[data-action="components.edit"]');
    } else {
      refused = core.failure && { failure: core.failure };
      focusBack(from, '#component-model');
    }
  }

  async function remove(): Promise<void> {
    if (!shown) return;
    const { id, origin } = shown;
    const about = nameOf(shown);
    const picked = view.component;
    asking = null;
    const removed = await core.removeComponent(id);
    // The user may have gone on to another component meanwhile.
    const stayed = view.component === picked;
    if (!removed) refused = core.failure && { failure: core.failure, ...(stayed ? {} : { about }) };
    else if (stayed) show(origin === 'added' ? null : id);
    if (!focused()) focusOn('[data-action="components.edit"]');
  }

  /** Closes the library and opens the form that puts the shown component in its place, by itself (F-404). */
  function buildAround(): void {
    if (!shown) return;
    const { id } = shown;
    view.closeDialog();
    view.openLayout({ kind: 'place', place: null, part: null, face: null, component: id });
  }

  /** Closes the library and opens the tool bar's form with the shown component in it (F-404). */
  function use(): void {
    if (!shown) return;
    const { id } = shown;
    view.closeDialog();
    if (menu.bar !== 'component') openTool({ actions, view, menu }, 'component');
    menu.component = id;
  }

  const named = () => ({ name: shown ? nameOf(shown) : '' });

  // Every button is a registered action (NF-20); they need what the library shows.
  $effect.pre(() => {
    const add = (id: string, label: () => MessageKey, more: Omit<Parameters<Actions['register']>[0], 'id' | 'label'>) =>
      actions.register({ id, label, palette: false, ...more });
    const removes = [
      add('library.close', () => 'library.close', { run: close }),
      add('components.new', () => 'components.new', {
        title: () => 'components.newTitle',
        enabled: () => editable,
        run: () => leave(() => write(null, formOf(null), true)),
      }),
      add('components.use', () => 'components.use', {
        title: () => 'components.useTitle',
        params: named,
        enabled: () => shown?.spec != null && actions.isEnabled('design.component'),
        why: () => actions.get('design.component').why?.() ?? null,
        run: use,
      }),
      add('components.buildAround', () => 'components.buildAround', {
        title: () => 'components.buildAroundTitle',
        params: named,
        enabled: () => shown?.spec != null && actions.isEnabled('layout.addPlace'),
        why: () => actions.get('layout.addPlace').why?.() ?? null,
        run: buildAround,
      }),
      add('components.edit', () => 'components.edit', {
        title: () => 'components.editTitle',
        params: named,
        enabled: () => editable && shown !== null,
        run: () => shown && write(shown.id, formOf(shown.spec)),
      }),
      add('components.copy', () => 'components.copy', {
        title: () => 'components.copyTitle',
        params: named,
        enabled: () => editable && shown?.spec != null,
        run: () => {
          const spec = shown?.spec;
          if (spec) write(null, copyOf(spec, t('components.copyName', { name: spec.model })));
        },
      }),
      add('components.restore', () => 'components.restore', {
        title: () => 'components.restoreTitle',
        params: named,
        enabled: () => editable && shown?.origin === 'edited' && asking === null,
        run: () => ask({ kind: 'restore' }),
      }),
      add('components.delete', () => 'components.delete', {
        title: () => 'components.deleteTitle',
        params: named,
        enabled: () => editable && shown?.origin === 'added' && asking === null,
        run: () => ask({ kind: 'delete' }),
      }),
      add('components.save', () => 'components.save', {
        title: () => 'components.saveTitle',
        params: () => ({ name: title }),
        enabled: () => editable && savable,
        run: () => void save(),
      }),
      add('components.discard', () => 'components.cancel', {
        title: () => 'components.discardTitle',
        enabled: () => open !== null && !busy,
        run: () => leave(read),
      }),
      add('components.files.next', () => 'components.files.next', {
        title: () => 'components.files.nextTitle',
        enabled: () => waiting.length > 0,
        run: () => void showNext(),
      }),
      // The two answers to the question that waits.
      add('components.confirm', () => (asking ? (`components.${asking.kind}` as const) : 'components.discard'), {
        params: named,
        enabled: () => asking !== null && (asking.kind === 'discard' || editable),
        run: () => {
          if (asking?.kind !== 'discard') return void remove();
          const { then } = asking;
          asking = null;
          then();
          // A form that opened or closed has the focus; a component picked in the list gets it back.
          void tick().then(() => focused() ?? root?.querySelector<HTMLElement>('nav [aria-pressed="true"]')?.focus());
        },
      }),
      add('components.cancel', () => (asking?.kind === 'discard' ? 'components.keep' : 'components.cancel'), {
        enabled: () => asking !== null,
        run: stay,
      }),
    ];
    return () => removes.forEach((r) => r());
  });

  // One action per component, to show it.
  $effect.pre(() => {
    const removes = list.map((c) =>
      actions.register({
        id: `components.pick.${c.id}`,
        label: () => 'components.pick',
        title: () => 'components.pickTitle',
        // A button keeps the action it first got, so the name is looked up: an edit may change it.
        params: () => ({ name: nameOf(list.find((now) => now.id === c.id) ?? c) }),
        palette: false,
        pressed: () => shown?.id === c.id && open?.id !== null,
        run: () => {
          if (open || shown?.id !== c.id) leave(() => show(c.id));
        },
      }),
    );
    return () => removes.forEach((r) => r());
  });

  /** Enter in the search shows the first component it found. */
  function onSearchKey(event: KeyboardEvent): void {
    const first = found[0]?.members[0];
    if (event.key !== 'Enter' || event.isComposing || !first) return;
    event.preventDefault();
    actions.run(`components.pick.${first.id}`);
  }
</script>

<svelte:document {onkeydown} />

{#snippet question()}
  {#if asking}
    <div class="ask" role="group" aria-labelledby="component-ask">
      <p id="component-ask">
        {asking.kind === 'discard' ? t('components.askDiscard') : t(asking.kind === 'delete' ? 'components.askDelete' : 'components.askRestore', named())}
      </p>
      <ActionButton id="components.cancel" variant="text" tone="secondary" />
      <ActionButton id="components.confirm" variant="text" tone="primary" />
    </div>
  {/if}
{/snippet}

{#snippet refusal()}
  {#if refused}
    <p class="bad" role="alert">{refused.about ? `${refused.about}: ` : ''}{failureMessage(refused.failure.code)} {refused.failure.detail}</p>
  {/if}
{/snippet}

{#snippet files()}
  {#if open?.files}
    <ComponentFiles {editable} unchecked={unchecked.length} onall={takeAll} />
  {/if}
{/snippet}

<Modal labelledby="library-title" onclose={close} class="library">
  <div class="frame" bind:this={root}>
    <header>
      <div class="words">
        <h2 id="library-title">{t('library.open')}</h2>
        <p>{t('library.about')}</p>
      </div>
      <ActionButton id="components.new" variant="text" tone="secondary" />
      <ActionButton id="library.close"><Icon name="close" /></ActionButton>
    </header>
    <div class="body">
      <nav class="side" aria-label={t('library.list')}>
        <div class="search">
          <Icon name="search" size={15} />
          <input
            bind:this={search}
            bind:value={query}
            onkeydown={onSearchKey}
            type="text"
            aria-label={t('library.search')}
            placeholder={t('library.search')}
            autocomplete="off"
            spellcheck="false"
          />
        </div>
        <div class="found">
          {#each found as { category, members } (category)}
            <h3 id={`components-${category}`}>{t(`components.category.${category}`)}</h3>
            <ul aria-labelledby={`components-${category}`}>
              {#each members as c (c.id)}
                <li>
                  <!-- Names can come from the user or a copied sheet: they show as text (F-810). -->
                  <ActionButton id={`components.pick.${c.id}`} variant="text">
                    <span class="name">{nameOf(c)}</span>
                    <span class="about">
                      {#if c.spec}<span>{bodyText(c.spec)}</span>{/if}
                      {#if c.spec && c.unmeasured.length === 0}<span class="measured"><Icon name="check" size={12} />{t('components.measuredShort')}</span>{/if}
                      {#if c.origin !== 'built_in'}<span class="badge">{t(ORIGINS[c.origin])}</span>{/if}
                    </span>
                  </ActionButton>
                </li>
              {/each}
            </ul>
          {/each}
          {#if found.length === 0}<p class="none" role="status">{t('library.none')}</p>{/if}
        </div>
      </nav>

      <section class="shown" aria-labelledby="component-title">
        <div class="content" bind:this={content}>
          {#if core.components.error}
            <p class="bad" role="alert">
              {failureMessage(core.components.error.code)}
              {t('components.libraryError', { detail: core.components.error.detail })}
            </p>
          {:else if !core.components.editable}
            <p class="note">{t('components.opening')}</p>
          {/if}
          {#if open || shown}
            <div class="top">
              <div class="words">
                <h3 id="component-title">{title}</h3>
                {#if !open && shown}
                  <p>{t(`components.category.${categoryOf(shown)}`)} <span class="badge">{t(ORIGINS[shown.origin])}</span></p>
                {:else}
                  <p>{t(open?.id === null ? 'components.newHint' : 'components.editHint')}</p>
                {/if}
              </div>
              {#if !open && shown}
                <div class="acts">
                  {#if shown.origin === 'edited'}<ActionButton id="components.restore" variant="text" />{/if}
                  {#if shown.origin === 'added'}<ActionButton id="components.delete" variant="text" />{/if}
                  <ActionButton id="components.copy" variant="text" />
                  <ActionButton id="components.edit" variant="text" tone="secondary" />
                  <ActionButton id="components.use" variant="text" tone="secondary" />
                  <ActionButton id="components.buildAround" variant="text" tone="primary" />
                </div>
              {/if}
            </div>
          {/if}
          {#if open && form}
            <ComponentForm
              {form}
              spec={changes?.spec ?? null}
              {bad}
              {editable}
              files={fields}
              {waiting}
              aside={open.files ? files : undefined}
              url={hasFiles ? (open.files?.url ?? null) : null}
              onedit={edit}
              onenter={() => actions.run('components.save')}
              onpick={decide}
              onleave={(name) => decide(name, null)}
              onurl={(url) => (open = open?.files ? { ...open, files: { ...open.files, url } } : open)}
            />
          {:else if shown}
            {@render question()}
            {@render refusal()}
            {#if shown.spec}
              <ComponentPage spec={shown.spec} unmeasured={shown.unmeasured} />
            {:else}
              <p class="bad" role="alert">{t('components.unreadable', { detail: shown.error ?? '' })}</p>
            {/if}
          {:else if missing}
            <h3 id="component-title">{t('library.missing')}</h3>
            <p class="note">{t('library.missingHint')}</p>
          {/if}
        </div>
        {#if open}
          <!-- Always in sight, however long the form is. -->
          <footer>
            {#if asking}
              {@render question()}
            {:else}
              <div class="why">
                {#if waiting.length > 0}
                  <p class="undecided" role="status">{t(waiting.length === 1 ? 'components.files.waits' : 'components.files.waitMany', { count: String(waiting.length) })}</p>
                  <ActionButton id="components.files.next" variant="text" />
                {:else if bad.size > 0}
                  <p class="bad" role="alert">{t(reason)}</p>
                {/if}
                {@render refusal()}
              </div>
              <ActionButton id="components.discard" variant="text" tone="secondary" />
              <ActionButton id="components.save" variant="text" tone="primary" />
            {/if}
          </footer>
        {/if}
      </section>
    </div>
  </div>
</Modal>

<style>
  .frame {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  header {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 10px 10px 20px;
    border-bottom: 1px solid var(--border);
  }
  .words {
    flex: 1;
    min-width: 0;
  }
  .words p {
    margin: 0;
    color: var(--muted);
  }
  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }
  .body {
    flex: 1;
    display: flex;
    min-height: 0;
  }
  .side {
    width: 286px;
    flex: none;
    display: flex;
    flex-direction: column;
    border-right: 1px solid var(--border);
    background: var(--panel);
  }
  .search {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 12px 12px 4px;
    padding: 0 10px;
    height: 32px;
    flex: none;
    border: 1px solid var(--input-border);
    border-radius: 7px;
    color: var(--muted);
  }
  .search:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .search input {
    flex: 1;
    min-width: 0;
    padding: 0;
    border: 0;
    outline: 0;
    background: none;
    color: var(--text);
    font: inherit;
  }
  .found {
    flex: 1;
    overflow-y: auto;
    padding: 0 12px 12px;
  }
  .found h3 {
    margin: 12px 0 2px;
    padding: 0 10px;
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  li :global(.tb) {
    width: 100%;
    padding: 7px 10px;
    display: flex;
    flex-direction: column;
    gap: 1px;
    text-align: left;
  }
  li :global(.tb[aria-pressed='true']) {
    background: var(--accent-soft);
  }
  .name {
    overflow-wrap: anywhere;
    font-weight: 500;
  }
  .about {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 8px;
    font-size: 12px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .measured {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
  .measured :global(svg) {
    color: var(--ok);
  }
  .none {
    margin: 14px 10px;
    color: var(--muted);
  }
  .badge {
    padding: 1px 7px;
    border-radius: 999px;
    font-size: 11px;
    color: var(--accent);
    background: var(--accent-soft);
    white-space: nowrap;
  }
  li .badge {
    color: var(--muted);
    background: var(--sunken);
  }
  .shown {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    background: var(--well);
  }
  .content {
    flex: 1;
    overflow-y: auto;
    padding: 18px 22px 22px;
    container: library / inline-size;
  }
  .top {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-bottom: 14px;
  }
  .top .words {
    flex: 1 1 250px;
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .top h3 {
    margin: 0 0 2px;
    font-size: 19px;
    font-weight: 600;
    letter-spacing: -0.005em;
    overflow-wrap: anywhere;
  }
  .note {
    margin: 0 0 12px;
    color: var(--muted);
  }
  .bad {
    margin: 0 0 12px;
    color: var(--bad);
    overflow-wrap: anywhere;
  }
  .ask {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 14px;
    padding: 9px 9px 9px 14px;
    border: 1px solid var(--card-line);
    border-radius: 10px;
    background: var(--card);
  }
  .ask p {
    flex: 1;
    margin: 0;
  }
  .ask :global(.tb),
  .top :global(.tb),
  header :global(.tb) {
    flex: none;
    white-space: nowrap;
  }
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 32px;
    padding: 10px 22px;
    border-top: 1px solid var(--border);
    background: var(--panel);
  }
  footer .ask {
    margin: 0;
    padding: 0;
    border: 0;
    background: none;
  }
  .why {
    flex: 1;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 8px;
  }
  .why p {
    margin: 0;
  }
  .why .undecided {
    color: var(--warn);
  }
</style>
