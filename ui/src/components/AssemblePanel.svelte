<script lang="ts">
  // Assemble mode's part of the project panel, above the project tree
  // (F-111, F-117; spec section 7): the skeleton with the scale of the
  // project (F-103) and the parameters it hangs on, the interfaces, the moving
  // joints with a slider each and the car's steering (F-412), the bought parts, and where each part stands, in the mockup's order, each
  // with its count. A click on a row opens its form
  // below it; something new has its form at the top of its section. What an
  // undo or a build changes under an open form starts that form again, so
  // Apply never writes the old values back.
  import { getContext } from 'svelte';
  import { ASSEMBLY, elementKind, layoutParameters, mirroredName, standsText, unplaced } from '../lib/assembly';
  import type { CoreState } from '../lib/core-state.svelte';
  import { interfaceWord } from '../lib/interfaces';
  import { t } from '../lib/i18n/index.svelte';
  import { asText } from '../lib/menu/imports';
  import { showPartMenu, type EditMenu } from '../lib/menu/edit-menu.svelte';
  import { calledAt, jointWords, positionText, rangeWords, shocksOf } from '../lib/moving';
  import { partName, placeName } from '../lib/names.svelte';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import BoughtList from './BoughtList.svelte';
  import ElementForm from './ElementForm.svelte';
  import InterfaceForm from './InterfaceForm.svelte';
  import JointSliders from './JointSliders.svelte';
  import LayoutParameterForm from './LayoutParameterForm.svelte';
  import LoopLift from './LoopLift.svelte';
  import MovingJointForm from './MovingJointForm.svelte';
  import ExportAnswer from './ExportAnswer.svelte';
  import PanelSection from './PanelSection.svelte';
  import PlaceForm from './PlaceForm.svelte';
  import ScaleForm from './ScaleForm.svelte';
  import SteeringFacts from './SteeringFacts.svelte';
  import SteeringForm from './SteeringForm.svelte';

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  const menu = getContext<EditMenu>('menu');

  const form = $derived(view.layoutForm);
  const shocks = $derived(shocksOf(core.places, core.joints));
  const parameters = $derived(layoutParameters(core));
  const nowhere = $derived(unplaced(core.parts, core.places));
  /** The section each form opens in. */
  const SECTION = { scale: 'skeleton', element: 'skeleton', parameter: 'skeleton', interface: 'interfaces', joint: 'joints', steering: 'joints', place: 'places' } as const;
  /** The sections the user folded away. A form that opens in one shows it again. */
  let folded = $state({ skeleton: false, interfaces: false, joints: false, places: false });
  const open = $derived({
    skeleton: !folded.skeleton || form?.kind === 'element' || form?.kind === 'parameter' || form?.kind === 'scale',
    interfaces: !folded.interfaces || form?.kind === 'interface',
    joints: !folded.joints || form?.kind === 'joint' || form?.kind === 'steering',
    places: !folded.places || form?.kind === 'place',
  });

  /** Folds a section away, with the form that is open in it, or opens it. */
  function toggle(section: keyof typeof open): void {
    folded[section] = open[section];
    if (folded[section] && form && SECTION[form.kind] === section) view.layoutForm = null;
  }

  /** The menu of a row's part (F-120); the inspector then shows the part at that place. */
  function onmenu(event: MouseEvent, part: string, place: string | null): void {
    view.pickedPlace = place;
    view.formLast = false;
    void showPartMenu(core, menu, event, part);
  }
</script>

{#if core.project}
  <div class="layout">
    <PanelSection
      id="layout-skeleton"
      title={t('layout.skeleton')}
      hint={t('layout.skeletonTitle')}
      count={parameters.length + core.skeleton.length}
      open={open.skeleton}
      ontoggle={() => toggle('skeleton')}
    >
      <div class="rows">
        <div class="line" data-scale>
          <ActionButton id="layout.scale" variant="text">
            <span class="name">{t('scale.action')}</span>
            <span class="value num">{t('scale.to', { one_to: asText(core.imports.one_to) })}</span>
          </ActionButton>
        </div>
        {#if form?.kind === 'scale'}
          {#key core.imports.one_to}<ScaleForm />{/key}
        {/if}
        {#if form?.kind === 'element' && form.name === null}<ElementForm element={null} />{/if}
        {#if core.skeleton.length === 0}<p class="empty">{t('layout.noSkeleton')}</p>{/if}
        <ul>
          {#each parameters as parameter (parameter.name)}
            <li data-layout-parameter={parameter.name}>
              <ActionButton id={`layout.parameter.${parameter.name}`} variant="text">
                <span class="name">{parameter.name}</span>
                <span class="value num" class:bad={parameter.error !== null}>{parameter.value ?? t('project.noValue')}</span>
              </ActionButton>
              {#if form?.kind === 'parameter' && form.name === parameter.name}
                {#key parameter.expression}<LayoutParameterForm {parameter} />{/key}
              {/if}
            </li>
          {/each}
          {#each core.skeleton as element (element.name)}
            <li data-element={element.name}>
              <ActionButton id={`layout.element.${element.name}`} variant="text">
                <span class="name">{element.name}</span>
                <span class="value">{elementKind(element, t)}</span>
              </ActionButton>
              {#if element.error}<p class="why">{element.error}</p>{/if}
              {#if form?.kind === 'element' && form.name === element.name}
                {#key JSON.stringify(element.input)}<ElementForm {element} />{/key}
              {/if}
            </li>
          {/each}
        </ul>
        <span class="add"><ActionButton id="layout.addElement" variant="text">{t('layout.addElementText')}</ActionButton></span>
      </div>
    </PanelSection>
    <PanelSection
      id="layout-interfaces"
      title={t('layout.interfaces')}
      hint={t('layout.interfacesTitle')}
      count={core.interfaces.length}
      open={open.interfaces}
      ontoggle={() => toggle('interfaces')}
    >
      <div class="rows">
        {#if form?.kind === 'interface' && form.name === null}<InterfaceForm shared={null} />{/if}
        {#if core.interfaces.length === 0}<p class="empty">{t('layout.noInterfaces')}</p>{/if}
        <ul>
          {#each core.interfaces as shared (shared.name)}
            <li data-interface={shared.name}>
              <ActionButton id={`layout.interface.${shared.name}`} variant="text">
                <span class="name">{shared.name}</span>
                <span class="value num">{interfaceWord(shared)}</span>
              </ActionButton>
              {#if shared.error}<p class="why">{shared.error}</p>{/if}
              {#if form?.kind === 'interface' && form.name === shared.name}
                {#key JSON.stringify(shared.input)}<InterfaceForm {shared} />{/key}
              {/if}
            </li>
          {/each}
        </ul>
        <span class="add"><ActionButton id="layout.interface" variant="text">{t('layout.addInterfaceText')}</ActionButton></span>
      </div>
    </PanelSection>
    <PanelSection
      id="layout-joints"
      title={t('moving.joints')}
      hint={t('moving.jointsTitle')}
      count={core.joints.length + core.steering.length}
      open={open.joints}
      ontoggle={() => toggle('joints')}
    >
      <div class="rows">
        {#if form?.kind === 'joint' && form.name === null}<MovingJointForm joint={null} />{/if}
        {#if core.joints.length + core.steering.length === 0}<p class="empty">{t('moving.none')}</p>{/if}
        <LoopLift />
        <ul>
          {#each core.joints as joint (joint.joint)}
            <li data-joint={joint.joint}>
              <ActionButton id={`layout.joint.${joint.joint}`} variant="text">
                <span class="name">{joint.joint}</span>
                <span class="value">{joint.waits ? t('layout.waits') : jointWords(joint, core.places)}</span>
              </ActionButton>
              {#if joint.error}<p class="why">{joint.error.detail}</p>{/if}
              <JointSliders {joint} />
              {#if form?.kind === 'joint' && form.name === joint.joint}
                {#key JSON.stringify(joint.input)}<MovingJointForm {joint} />{/key}
              {/if}
            </li>
          {/each}
          {#each shocks as { place, slides } (place)}
            <li data-shock={place}>
              <div class="line" title={t('moving.shockHint')}>
                <span class="name">{calledAt(place, core.places)}</span>
                <span class="value">{rangeWords(slides)}</span>
              </div>
              <JointSliders joint={slides} called={calledAt(place, core.places)} />
            </li>
          {/each}
        </ul>
        <span class="add"><ActionButton id="layout.joint" variant="text">{t('moving.add')}</ActionButton></span>
        <ul>
          {#each core.steering as steering (steering.name)}
            {@const edited = form?.kind === 'steering' && form.name === steering.name}
            <li data-steering={steering.name}>
              <ActionButton id={`layout.steering.${steering.name}`} variant="text">
                <span class="name">{steering.name}</span>
                {#if steering.measure}<span class="value">{t('steering.lockIs', { lock: positionText(steering.measure.lock_deg, '°') })}</span>{/if}
              </ActionButton>
              {#if edited}
                {#key JSON.stringify(steering.input)}<SteeringForm {steering} />{/key}
              {:else if steering.measure}
                <SteeringFacts measure={steering.measure} />
              {:else}
                <p class="why">{t('steering.broken')}</p>
              {/if}
            </li>
          {/each}
        </ul>
        {#if form?.kind === 'steering' && form.name === null}<SteeringForm steering={null} />{/if}
        <span class="add"><ActionButton id="layout.steering" variant="text">{t('steering.add')}</ActionButton></span>
      </div>
    </PanelSection>
    <BoughtList />
    <PanelSection
      id="layout-places"
      title={t('project.parts')}
      hint={t('layout.placesTitle')}
      count={core.places.length + nowhere.length}
      open={open.places}
      ontoggle={() => toggle('places')}
    >
      <div class="rows">
        {#if form?.kind === 'place' && form.place === null}
          {#key form}<PlaceForm place={null} part={form.part} face={form.face} component={form.component ?? null} />{/key}
        {/if}
        {#if core.parts.length === 0 && form?.kind !== 'place'}<p class="empty">{t('layout.noParts')}</p>{/if}
        <ul>
          {#each core.places as place (place.place)}
            {@const element = standsText(place, core.places, t)}
            <li data-place={place.place} class:away={view.hidden.has(place.part)}>
              <div class="line" role="presentation" oncontextmenu={(event) => onmenu(event, place.part, place.place)}>
                <ActionButton id={`layout.place.${place.place}`} variant="text">
                  <span class="name">{placeName(place.place, place.part)}</span>
                  <span class="value">
                    {place.waits
                      ? t('layout.waits')
                      : place.mirrors
                        ? t('layout.mirrors', { place: mirroredName(place.mirrors.mirrored, core.places) })
                        : place.part === place.place
                        ? t('layout.placeOn', { element })
                        : t('layout.placeOf', { part: partName(place.part), element })}
                  </span>
                </ActionButton>
              </div>
              {#if place.error}<p class="why">{place.error.detail}</p>{/if}
              {#if form?.kind === 'place' && form.place === place.place}
                {#key JSON.stringify(place.input)}<PlaceForm {place} part={place.part} face={null} />{/key}
              {/if}
            </li>
          {/each}
          {#each nowhere as part (part.id)}
            <li data-unplaced={part.id} class:away={view.hidden.has(part.id)}>
              <div class="line" role="presentation" oncontextmenu={(event) => onmenu(event, part.id, null)}>
                <ActionButton id={`layout.part.${part.id}`} variant="text">
                  <span class="name">{partName(part.id)}</span>
                  <span class="value none">{t('layout.notPlaced')}</span>
                </ActionButton>
              </div>
            </li>
          {/each}
        </ul>
        {#if core.parts.length > 0}
          <span class="add"><ActionButton id="layout.addPlace" variant="text">{t('layout.addPlaceText')}</ActionButton></span>
        {/if}
      </div>
    </PanelSection>
    {#if core.places.length > 0}
      <!-- One file with every part where it stands (F-703). -->
      <div class="share">
        <ActionButton id="layout.export" variant="text">{t('layout.exportText')}</ActionButton>
        <ExportAnswer part={ASSEMBLY} />
      </div>
    {/if}
  </div>
{/if}

<style>
  .layout {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin: 0 -6px 12px;
    padding-bottom: 12px;
    border-bottom: 1px solid var(--divider);
  }
  .rows {
    padding: 0 8px 0 22px;
  }
  .share {
    padding: 0 8px;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 6px;
  }
  .share > :global(.tb) {
    min-height: 28px;
    margin: 0 -8px;
    padding: 3px 8px;
    color: var(--accent);
    text-align: left;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  /* As the mockups draw a row: its name, and what it is at the right. */
  :is(li, .line) > :global(.tb) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    width: calc(100% + 30px);
    min-height: 28px;
    margin: 0 -8px 0 -22px;
    padding: 3px 8px 3px 22px;
    text-align: left;
  }
  :is(li, .line) > :global(.tb[aria-pressed='true']) {
    background: var(--accent-soft);
  }
  [data-shock] .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-height: 28px;
  }
  .name {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .value {
    flex: none;
    max-width: 65%;
    font-size: 12px;
    color: var(--muted);
    text-align: right;
    overflow-wrap: anywhere;
  }
  /* A place's name says more than where it stands, which the inspector says in full. */
  :is([data-place], [data-unplaced]) .name {
    flex: none;
    max-width: 70%;
  }
  :is([data-place], [data-unplaced]) .value {
    flex: 0 1 auto;
    max-width: none;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .value.none {
    font-style: italic;
  }
  .value.bad,
  .why {
    color: var(--bad);
  }
  .why {
    margin: 0 0 4px;
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .away .name {
    color: var(--muted);
  }
  .empty {
    margin: 0 0 4px;
    color: var(--muted);
  }
  .add :global(.tb) {
    margin-left: -6px;
    padding: 4px 6px;
    text-align: left;
    color: var(--accent);
  }
</style>
