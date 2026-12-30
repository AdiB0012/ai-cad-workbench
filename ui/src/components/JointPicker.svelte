<script lang="ts">
  // The joint picker (F-507; docs/architecture.md, "Joint picker"): every
  // kind of joint for the cut between two pieces, with a picture, how strong
  // it is, whether it comes apart and what it takes. The core says which
  // kinds fit and which one it recommends (`suggest_joints`); "Add" sends
  // one `add_joint`, which builds both sides in one undo step. For a cut of a
  // part that prints in pieces, `at`, the pick goes back to the form of the
  // cuts instead, which builds it (F-803).
  import { getContext, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { AddedJoint, EditResult, JointKind, SuggestedJoints } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { afterwards, asks, freeJointId, holds, inputFor, jointName, listed, mm, MOST_PLACES, needs, pickedOf, strengthName, supports, supportWhy, whyNot, wishFor, type Apart } from '../lib/joints/choice';
  import { jointPicture } from '../lib/joints/pictures';
  import type { Piece } from '../lib/joints/pieces';
  import { fieldName, optionName } from '../lib/menu/actions';
  import type { JointWish } from '../lib/menu/cuts';
  import type { CutJoint, EditMenu } from '../lib/menu/edit-menu.svelte';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Modal from './Modal.svelte';
  import Notice from './Notice.svelte';
  import SolidPicture from './SolidPicture.svelte';
  import Working from './Working.svelte';

  let { pieces = null, at = null }: { /** The two pieces, by their faces. A cut names its own. */ pieces?: { a: Piece; b: Piece } | null; at?: CutJoint | null } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  const menu = getContext<EditMenu>('menu');

  const APART: { value: Apart; key: 'any' | 'yes' | 'no' }[] = [
    { value: null, key: 'any' },
    { value: true, key: 'yes' },
    { value: false, key: 'no' },
  ];
  /** The pieces of a cut until the core names them. */
  const NONE: Piece = { part: '', face: '' };
  /** The fits a joint takes, the usual one first; the core names no other (Appendix A, 2.23). */
  const FITS = ['press', 'sliding', 'loose'];

  let apart = $state<Apart>(null);
  /** The kind the user picked; without one, the recommended one shows. */
  let chosen = $state<JointKind | null>(untrack(() => at?.wish?.kind ?? at?.stands ?? null));
  /** The core's last answer about this cut, what it was asked, and whether a newer one is on its way. */
  let answer = $state.raw<EditResult | null>(null);
  let answered = $state<Apart>(null);
  let asking = $state(true);
  /** Counts the questions, so only the newest answer shows. */
  let asked = 0;
  let grid = $state<HTMLElement>();
  let after = $state<HTMLElement>();
  let typed = $state(
    untrack(() => ({
      id: pieces ? freeJointId([pieces.a, pieces.b], core.parts) : '',
      intent: pieces ? t('joint.why', { a: partName(pieces.a.part), b: partName(pieces.b.part) }) : '',
      count: String(at?.wish?.count ?? ''),
      fit: '',
      screw: at?.wish?.screw ?? '',
      flip: at?.wish?.flip ?? false,
    })),
  );
  let sending = $state(false);
  /** Why the tool refused the last try, until the user changes something. */
  let refused = $state.raw<EditResult | null>(null);
  /** The last try did not reach the tool; `core.failure` says why. */
  let failed = $state(false);
  /** The joint, once it is built: the dialog then says what it takes. */
  let built = $state.raw<EditResult | null>(null);

  const cut = $derived(answer?.ok ? (answer.measure as unknown as SuggestedJoints) : null);
  const [a, b] = $derived(pieces ? [pieces.a, pieces.b] : (cut?.between ?? [NONE, NONE]));
  const joints = $derived(listed(cut?.joints ?? [], answered));
  const picked = $derived(pickedOf(joints, chosen));
  const wish = $derived(picked ? wishFor(picked.kind, typed) : null);
  const input = $derived(picked && !at ? inputFor(picked.kind, a, b, typed) : null);
  /** Which piece needs support for the picked joint, or nothing. */
  const why = $derived(picked ? supportWhy(picked, typed.flip, a, b) : '');
  const added = $derived(built ? (built.measure as unknown as AddedJoint) : null);

  /** Asks the core about the cut between the two pieces. */
  function ask(): void {
    const ticket = (asked += 1);
    asking = true;
    const wanted = apart;
    const about = { ...pieces, ...(wanted === null ? {} : { comes_apart: wanted }) };
    void (at ? at.ask(wanted) : core.read('suggest_joints', about)).then((result) => {
      if (ticket !== asked) return;
      const first = answer === null;
      answer = result;
      answered = wanted;
      asking = false;
      // The keys start at the kinds, and Enter at none of the buttons above them.
      if (first) void tick().then(() => grid?.querySelector<HTMLElement>('input:checked')?.focus({ focusVisible: false } as FocusOptions));
    });
  }

  $effect(() => {
    void [pieces?.a, pieces?.b, apart];
    untrack(ask);
  });

  function change(values: Partial<typeof typed>): void {
    typed = { ...typed, ...values };
    refused = null;
    failed = false;
  }

  function pick(kind: JointKind): void {
    chosen = kind;
    change({});
  }

  /** Leaves the dialog, unless another one has taken its place, and with it the joint. */
  function close(): void {
    if (view.dialog === (at ? 'cutJoint' : 'joint')) view.closeDialog();
    if (at) menu.cutJoint = null;
    else menu.joint = null;
  }

  /** The user's way out. A call under way can no longer be taken back, so the dialog waits for its answer. */
  function cancel(): void {
    if (!sending) close();
  }

  /** Gives the joint, or `null` for the app's own choice, to the form of the cuts. */
  function take(joint: JointWish | null): void {
    at?.take(joint);
    close();
  }

  async function add(): Promise<void> {
    if (!input || !picked || sending) return;
    const label = t('edit.joint', { joint: jointName(picked.kind), a: partName(a.part), b: partName(b.part) });
    sending = true;
    const result = await core.edit('add_joint', input, label);
    sending = false;
    if (result?.ok) {
      built = result;
      // The first new feature is picked, so its properties show behind the dialog.
      const first = (result.measure as unknown as AddedJoint).added[0];
      if (first?.features[0]) core.select(first.part, first.features[0]);
      // The button that had the focus is gone, so Enter goes to "Done".
      await tick();
      after?.querySelector('button')?.focus();
    } else {
      refused = result;
      failed = result === null;
    }
  }

  $effect.pre(() => {
    const removes = [
      actions.register({
        id: 'joint.add',
        label: () => (at ? 'joint.take' : 'joint.add'),
        palette: false,
        enabled: () => (at ? wish : input) !== null && !sending && !asking,
        run: () => (at ? take(wish) : void add()),
      }),
      actions.register({ id: 'joint.app', label: () => 'joint.app', title: () => 'joint.appTitle', palette: false, enabled: () => at?.wish != null, run: () => take(null) }),
      actions.register({ id: 'joint.close', label: () => 'form.cancel', palette: false, enabled: () => !sending, run: cancel }),
      actions.register({ id: 'joint.done', label: () => 'joint.done', palette: false, run: close }),
      actions.register({ id: 'joint.again', label: () => 'joint.again', palette: false, enabled: () => !asking, run: ask }),
      actions.register({
        id: 'joint.swap',
        label: () => 'joint.swap',
        palette: false,
        enabled: () => !sending,
        run: () => {
          menu.joint = { a: b, b: a };
          change({});
        },
      }),
      actions.register({
        id: 'joint.other',
        label: () => 'joint.other',
        title: () => 'joint.otherTitle',
        palette: false,
        enabled: () => !sending,
        run: () => {
          const first = a;
          close();
          menu.joint = { a: first, b: null };
        },
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing && event.target instanceof HTMLInputElement) {
      event.preventDefault();
      actions.run('joint.add');
    }
  }
</script>

{#snippet strength(level: number)}
  <span class="dots" aria-hidden="true">{#each [1, 2, 3] as n (n)}<i class:on={n <= level}></i>{/each}</span>
{/snippet}

{#snippet textField(field: 'id' | 'intent' | 'count' | 'screw', name: string, placeholder = '')}
  <label class="field">
    <span>{name}</span>
    <input
      type="text"
      inputmode={field === 'count' ? 'numeric' : 'text'}
      spellcheck={field === 'intent'}
      autocomplete="off"
      {placeholder}
      value={typed[field]}
      oninput={(event) => change({ [field]: event.currentTarget.value })}
    />
  </label>
{/snippet}

<Modal labelledby="joint-title" onclose={built ? close : cancel} class={built ? 'joint-added' : 'joint'}>
  {#if built && added}
    <div class="after" bind:this={after}>
      <h2 id="joint-title">{t('joint.added', { joint: jointName(added.kind) })}</h2>
      <ul>
        {#each afterwards(added, a, b) as line, i (i)}<li>{line}</li>{/each}
        {#if built.warnings.some((warning) => warning.code === 'FIT_UNCALIBRATED')}<li>{t('joint.defaultFits')}</li>{/if}
      </ul>
      <EditResultLine result={{ ...built, warnings: built.warnings.filter((warning) => warning.code !== 'FIT_UNCALIBRATED') }} />
      <div class="choices"><ActionButton id="joint.done" variant="text" tone="primary" /></div>
    </div>
  {:else}
    <!-- Enter in a field adds the joint, as its button does. -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="frame" {onkeydown}>
      <header>
        <h2 id="joint-title">{at ? t('joint.titleCut', { number: String(at.number) }) : t('joint.title')}</h2>
        {#if at}
          <div class="pieces">
            {#if cut?.between}
              <p class="piece"><i class="swatch a"></i><span>{partName(a.part)}</span></p>
              <p class="piece"><i class="swatch b"></i><span>{partName(b.part)}</span></p>
            {/if}
          </div>
        {:else}
          <div class="pieces">
            <p class="piece" title={t('joint.first')}><i class="swatch a"></i><span>{t('selection.face', { part: partName(a.part), name: a.face })}</span></p>
            <ActionButton id="joint.swap" variant="text" tone="secondary" />
            <p class="piece" title={t('joint.second')}><i class="swatch b"></i><span>{t('selection.face', { part: partName(b.part), name: b.face })}</span></p>
            <ActionButton id="joint.other" variant="text" />
          </div>
        {/if}
        <div class="apart" role="radiogroup" aria-labelledby="joint-apart">
          <span id="joint-apart">{t('joint.apart')}</span>
          {#each APART as { value, key } (key)}
            <label class:on={apart === value}>
              <input
                type="radio"
                name="joint-apart"
                checked={apart === value}
                onchange={() => {
                  apart = value;
                  chosen = null;
                }}
              />
              {t(`joint.apart.${key}`)}
            </label>
          {/each}
        </div>
      </header>

      <div class="body">
        <div class="list">
          {#if cut}
            <p class="cut">
              {t('joint.cut', { length: mm(cut.length_mm), thickness: mm(cut.thickness_mm) })}
              {#if !cut.in_place}{t('joint.notInPlace')}{/if}
              {#if !picked}<strong>{t('joint.none')}</strong>{/if}
            </p>
            <div class="grid" bind:this={grid} role="radiogroup" aria-label={t('joint.kinds')} aria-busy={asking}>
              {#each joints as joint (joint.kind)}
                <label class="card" class:picked={picked?.kind === joint.kind} class:off={!joint.fits} data-joint={joint.kind}>
                  <input
                    type="radio"
                    name="joint-kind"
                    value={joint.kind}
                    checked={picked?.kind === joint.kind}
                    disabled={!joint.fits || sending}
                    onchange={() => pick(joint.kind)}
                  />
                  <span class="picture"><SolidPicture picture={jointPicture(joint.kind)} /></span>
                  <span class="name">{jointName(joint.kind)}</span>
                  {#if joint.fits}
                    <span class="facts" title={t('joint.strengthTitle')}>
                      {@render strength(joint.strength)}
                      <span>{t('joint.strength')}: {strengthName(joint)}</span>
                    </span>
                    <span class="facts">{holds(joint)}</span>
                    {#if supports(joint, typed.flip).length > 0}<span class="facts support">{t('joint.card.support')}</span>{/if}
                    {#if joint.recommended}<span class="tag good">{t('joint.recommended')}</span>{/if}
                    {#if joint.avoid}<span class="tag bad">{t('joint.avoid')}</span>{/if}
                  {:else}
                    <span class="facts">{whyNot(joint, cut.thickness_mm)}</span>
                  {/if}
                </label>
              {/each}
            </div>
          {:else if asking}
            <p class="cut" role="status">{t('joint.asking')}</p>
          {:else}
            {#if answer}<EditResultLine result={answer} />{:else}<p class="cut" role="alert">{t('joint.noAnswer')}</p>{/if}
            <div><ActionButton id="joint.again" variant="text" tone="secondary" /></div>
          {/if}
        </div>

        {#if picked}
          <section class="picked-joint" aria-label={jointName(picked.kind)}>
            <h3>{jointName(picked.kind)}</h3>
            <p>{t(`joint.${picked.kind}.about`)}</p>
            <dl>
              <dt>{t('joint.strength')}</dt>
              <dd title={t('joint.strengthTitle')}>{@render strength(picked.strength)} {strengthName(picked)}</dd>
              <dt>{t('joint.comesApart')}</dt>
              <dd>{t(picked.comes_apart ? (picked.glue === 'none' ? 'joint.yes' : 'joint.yesUnglued') : 'joint.no')}</dd>
              <dt>{t('joint.needs')}</dt>
              <dd>{needs(picked)}</dd>
            </dl>
            {#if picked.avoid}<p class="warn">{t('joint.avoidWhy')}</p>{/if}
            {#if why}<p class="warn">{why}</p>{/if}
            {#if picked.adds_mm}<p>{t('joint.grows', { part: partName(a.part), mm: mm(picked.adds_mm) })}</p>{/if}
            {#if picked.adds_b_mm}<p>{t('joint.grows', { part: partName(b.part), mm: mm(picked.adds_b_mm) })}</p>{/if}
            <div class="fields">
              {#if asks(picked.kind, 'count')}{@render textField('count', t('joint.howMany'), picked.count ? t('joint.places', { count: picked.count }) : `1–${MOST_PLACES}`)}{/if}
              {#if asks(picked.kind, 'screw')}{@render textField('screw', t('joint.screw'), 'M3')}{/if}
              {#if picked.widest_screw && !why}<p class="hint">{t('joint.screwHint', { screw: picked.widest_screw })}</p>{/if}
              {#if !at}<label class="field">
                <span>{fieldName('fit')}</span>
                <select value={typed.fit} onchange={(event) => change({ fit: event.currentTarget.value })}>
                  <option value="">{t('joint.fitDefault')}</option>
                  {#each FITS.filter((fit) => fit !== 'sliding') as fit (fit)}<option value={fit}>{optionName(fit)}</option>{/each}
                </select>
              </label>{/if}
              {#if asks(picked.kind, 'flip')}
                <label class="field" title={t('joint.flipHint')}>
                  <span>{t('joint.flip')}</span>
                  <input type="checkbox" checked={typed.flip} onchange={(event) => change({ flip: event.currentTarget.checked })} />
                </label>
              {/if}
              {#if !at}
                {@render textField('id', fieldName('id'))}
                {@render textField('intent', fieldName('intent'))}
              {/if}
            </div>
          </section>
        {/if}
      </div>

      <footer>
        {#if refused}<EditResultLine result={refused} />{/if}
        {#if failed && core.failure}<Notice failure={core.failure} dismiss={false} />{/if}
        <div class="choices">
          <Working busy={sending || (asking && cut !== null)} />
          {#if at?.wish}<ActionButton id="joint.app" variant="text" />{/if}
          <ActionButton id="joint.close" variant="text" tone="secondary" />
          <ActionButton id="joint.add" variant="text" tone="primary" />
        </div>
      </footer>
    </div>
  {/if}
</Modal>

<style>
  :global(.modal.joint) {
    width: min(960px, calc(100vw - 32px));
    height: min(700px, calc(100vh - 40px));
  }
  :global(.modal.joint-added) {
    width: min(440px, calc(100vw - 32px));
  }
  .frame {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  header {
    padding: 14px 18px 12px;
    display: grid;
    gap: 10px;
    border-bottom: 1px solid var(--divider);
  }
  h2,
  h3 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }
  p {
    margin: 0;
  }
  .pieces {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 10px;
  }
  .piece {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  /* The pieces' colours in the pictures. */
  .swatch {
    flex: none;
    width: 12px;
    height: 12px;
    border-radius: 3px;
    border: 1px solid var(--edge);
  }
  .swatch.a {
    background: color-mix(in srgb, var(--accent-fill) 62%, white);
  }
  .swatch.b {
    background: color-mix(in srgb, var(--model) 78%, white);
  }
  .apart {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
  }
  .apart > span {
    margin-right: 8px;
    color: var(--muted);
  }
  .apart label {
    position: relative;
    padding: 4px 12px;
    border: 1px solid var(--card-line);
    border-radius: 999px;
    background: var(--card);
    cursor: pointer;
  }
  .apart label.on {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  /* The radio covers its pill or card, unseen: a click and the keys reach it, and the frame shows it. */
  .apart input,
  .card input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    opacity: 0;
    cursor: inherit;
  }
  .apart label:focus-within:has(:focus-visible),
  .card:focus-within:has(:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .body {
    flex: 1;
    min-height: 0;
    display: flex;
    background: var(--well);
  }
  .list {
    flex: 1;
    min-width: 0;
    padding: 12px 18px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .cut {
    color: var(--muted);
  }
  .cut strong {
    color: var(--text);
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(176px, 1fr));
    gap: 10px;
  }
  .card {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 8px 10px 10px;
    border: 1px solid var(--card-line);
    border-radius: 10px;
    background: var(--card);
    box-shadow: var(--elev-1);
    cursor: pointer;
  }
  .card:hover:not(.off) {
    border-color: var(--accent);
  }
  .card.picked {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
    background: var(--accent-soft);
  }
  .card.off {
    cursor: default;
    box-shadow: none;
    background: none;
  }
  .card.off .picture {
    filter: grayscale(1);
    opacity: 0.45;
  }
  .card.off .name {
    color: var(--muted);
  }
  .picture {
    height: 100px;
  }
  .name {
    font-weight: 600;
  }
  .facts {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--muted);
  }
  .facts.support {
    color: var(--warn);
  }
  .dots {
    display: inline-flex;
    gap: 3px;
  }
  .dots i {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--border);
  }
  .dots i.on {
    background: var(--accent);
  }
  .tag {
    position: absolute;
    top: 8px;
    right: 8px;
    padding: 1px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
  }
  .tag.good {
    background: var(--accent-fill);
    color: var(--on-accent);
  }
  .tag.bad {
    background: var(--warn-soft);
    color: var(--warn);
  }
  .picked-joint {
    flex: none;
    width: 290px;
    box-sizing: border-box;
    padding: 14px 18px;
    overflow-y: auto;
    border-left: 1px solid var(--divider);
    background: var(--panel);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  dl {
    margin: 0;
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 4px 12px;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
  }
  .warn {
    padding: 6px 8px;
    border-radius: 6px;
    background: var(--warn-soft);
  }
  .hint {
    font-size: 12px;
    color: var(--muted);
  }
  .fields {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-top: 10px;
    border-top: 1px solid var(--divider);
  }
  .field {
    display: grid;
    grid-template-columns: 84px 1fr;
    align-items: center;
    gap: 8px;
  }
  .field > span {
    color: var(--muted);
  }
  .field input[type='text'],
  .field select {
    min-width: 0;
    width: 100%;
    box-sizing: border-box;
    font: inherit;
    padding: 4px 8px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
  .field input[type='checkbox'] {
    justify-self: start;
  }
  footer {
    padding: 10px 18px 14px;
    border-top: 1px solid var(--divider);
  }
  .choices {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
  .choices :global(.btn) {
    min-height: 32px;
    padding: 5px 14px;
  }
  .after {
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .after ul {
    margin: 0;
    padding-left: 18px;
  }
</style>
