import { expect, test, type Locator, type Page } from '@playwright/test';
import type { MockReply } from '../src/lib/core/mock';
import { frames, heldReply, open, steps } from './app';

// The assistant panel (F-200, F-309): the conversation the core keeps, the
// reply as it streams, images and the selection on a message. The mocked
// core's model repeats the message unless a test scripts its reply.

const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const box = (page: Page) => assistant(page).getByRole('textbox', { name: 'Message to the assistant' });
const conversation = (page: Page) => assistant(page).getByRole('list', { name: 'Conversation' });
const messages = (page: Page) => conversation(page).locator(':scope > li.message');

async function openGearbox(page: Page) {
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await page
    .getByRole('complementary', { name: 'Project', exact: true })
    .getByRole('button', { name: 'Open project…' })
    .click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
}

test('a message gets a reply that streams in and stays in the conversation', async ({ page }) => {
  const { errors, outside } = await open(page);
  await expect(conversation(page)).toContainText('Open a project to talk about it');
  await expect(box(page)).toBeDisabled();
  await openGearbox(page);
  await expect(assistant(page).getByTestId('model-menu')).toHaveText('Mock model');

  const stream = await heldReply(page, { pieces: ['The base ', 'is 4 mm ', 'thick.'] });
  await box(page).fill('How thick is the base?');
  await expect(assistant(page).getByRole('button', { name: 'Send' })).toBeEnabled();
  await box(page).press('Enter');
  await expect(box(page)).toHaveValue('');
  await expect(messages(page)).toHaveCount(2);
  await expect(messages(page).nth(0)).toContainText('How thick is the base?');
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'streaming');
  await stream();
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'done');
  await expect(messages(page).nth(1)).toHaveText(/Assistant:\s*Mock model\s*The base is 4 mm thick\./);

  // Shift+Enter starts a new line; the second message carries both.
  await box(page).fill('Why');
  await box(page).press('Shift+Enter');
  await box(page).pressSequentially('so thin?');
  await expect(box(page)).toHaveValue('Why\nso thin?');
  await assistant(page).getByRole('button', { name: 'Send' }).click();
  await expect(messages(page)).toHaveCount(4);
  await expect(messages(page).nth(3)).toContainText('You said: Why\nso thin?');
  const sent = await page.evaluate(() =>
    window.__acwMockCore?.calls.filter((c) => c.command === 'chat_send').map((c) => c.args),
  );
  expect(sent).toEqual([{ text: 'How thick is the base?' }, { text: 'Why\nso thin?' }]);
  // Model output shows as text, never as HTML (F-810). The reply before it
  // must finish first: Enter does nothing while a reply streams.
  await expect(messages(page).nth(3)).toHaveAttribute('data-state', 'done');
  await page.evaluate(() => window.__acwMockCore?.scriptReply({ pieces: ['<b>bold</b>'] }));
  await box(page).fill('Markup?');
  await box(page).press('Enter');
  await expect(messages(page).nth(5)).toHaveAttribute('data-state', 'done');
  await expect(messages(page).nth(5)).toContainText('<b>bold</b>');
  await expect(messages(page).nth(5).locator('b')).toHaveCount(0);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a reply shows bold text, lists and code without their signs, also while it streams (F-200, F-810)', async ({ page }) => {
  const { errors, outside } = await open(page);
  await openGearbox(page);
  const reply = [
    '## Result\n\nThe link is **79 mm** long:\n',
    '- **Length:** 79 mm\n- Eyes of *9 mm*, from `eye_d`\n  - 60*40 mm apart\n\n',
    '1. Accept it\n\n```\nplate_t + 2 mm\n```\n\n2. Print it\n\n',
    '<b>Not bold</b> <script>document.title = "taken"</script> <img src="https://example.com/x.png">\n',
    '[the plan](https://example.com/plan) ![a picture](https://example.com/y.png)',
  ].join('');
  const stream = await heldReply(page, { pieces: reply.match(/[^]{1,3}/g)!, pieceMs: 2 });
  // What the user typed stays as it is.
  await box(page).fill('Is it **79 mm**?\n- and `eye_d`?');
  await box(page).press('Enter');
  await expect(messages(page).nth(0).locator('.text')).toHaveText('Is it **79 mm**?\n- and `eye_d`?');
  const answer = messages(page).nth(1);
  await expect(answer).toHaveAttribute('data-state', 'streaming');

  // Each state the page was in, as the pieces came.
  const states = await page.evaluateHandle(() => {
    const text = document.querySelector('li.message[data-state="streaming"] .text')!;
    const seen: string[] = [];
    new MutationObserver(() => seen.push(text.textContent ?? '')).observe(text, { characterData: true, childList: true, subtree: true });
    return seen;
  });
  await stream();
  await expect(answer).toHaveAttribute('data-state', 'done');
  const seen = await states.evaluate((all) => all);
  expect(seen.length).toBeGreaterThan(50);
  // The one star that belongs there is that of 60*40.
  expect(seen.filter((text) => /\*(?!4)|[`#]/.test(text))).toEqual([]);

  const text = answer.locator('.text');
  await expect(text.getByRole('heading')).toHaveText('Result');
  await expect(text.locator('strong')).toHaveText(['79 mm', 'Length:']);
  await expect(text.locator('strong').first()).toHaveCSS('font-weight', '600');
  await expect(text.locator('em')).toHaveText('9 mm');
  await expect(text.locator('.line code')).toHaveText('eye_d');
  await expect(text.locator('pre')).toHaveText('plate_t + 2 mm');
  await expect(text.locator('ul').first().locator(':scope > li')).toHaveText(['Length: 79 mm', /^Eyes of 9 mm, from eye_d\s*60\*40 mm apart$/]);
  await expect(text.locator('ul ul > li')).toHaveText('60*40 mm apart');
  // The second numbered list goes on where the first one ended.
  await expect(text.locator('ol > li')).toHaveText(['Accept it', 'Print it']);
  expect(await text.locator('ol > li').evaluateAll((all) => all.map((li) => (li as HTMLLIElement).value))).toEqual([1, 2]);

  // HTML, a script, a link and a picture are text, and nothing is loaded.
  await expect(text.locator('p').last()).toHaveText(
    '<b>Not bold</b> <script>document.title = "taken"</script> <img src="https://example.com/x.png">\n' +
      '[the plan](https://example.com/plan) ![a picture](https://example.com/y.png)',
  );
  await expect(answer.locator('a, b, script, img')).toHaveCount(0);
  await expect(page).not.toHaveTitle('taken');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the chat follows a reply until the user scrolls up, and a new message goes back to its end (F-200)', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  const list = conversation(page);
  const fromEnd = () => list.evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight);
  const paragraphs = (name: string) => Array.from({ length: 60 }, (_, n) => `${name} ${n}.\n\n`);
  // The reply ends with questions: their card is what the user has to see.
  await page.evaluate((script) => window.__acwMockCore?.scriptReply(script), { ...ASKING, pieces: paragraphs('First'), pieceMs: 4 });
  await box(page).fill('Make a motor mount.');
  await box(page).press('Enter');
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'done');
  await expect(messages(page).nth(1).getByRole('button', { name: 'Send answers' })).toBeInViewport();
  expect(await list.evaluate((el) => el.scrollHeight > 2 * el.clientHeight)).toBe(true);
  await expect.poll(fromEnd).toBeLessThan(2);

  // The user reads the start while the next reply comes: it stays in sight,
  // through each step the conversation's file takes.
  const stream = await heldReply(page, { ...PLANNING, pieces: paragraphs('Second'), pieceMs: 4 });
  await box(page).fill('Take the proposals.');
  await box(page).press('Enter');
  await expect(messages(page)).toHaveCount(4);
  await expect.poll(fromEnd).toBeLessThan(2);
  await list.evaluate((el) => new Promise((done) => {
    el.addEventListener('scroll', () => requestAnimationFrame(done), { once: true });
    el.scrollTo({ top: 0 });
    // Something in the list goes before the browser reports the scroll: it is still the user's.
    el.appendChild(document.createElement('li')).remove();
  }));
  await stream();
  await expect(messages(page).nth(3)).toHaveAttribute('data-state', 'done');
  await expect(messages(page).nth(3).getByRole('region', { name: 'Plan from the assistant' })).toBeAttached();
  await frames(page);
  expect(await list.evaluate((el) => el.scrollTop)).toBe(0);

  // What the user sends goes to the end again.
  await box(page).fill('And now?');
  await box(page).press('Enter');
  await expect(messages(page)).toHaveCount(6);
  await expect.poll(fromEnd).toBeLessThan(2);
});

test('one turn of the wheel leaves the end of a growing reply, also while the browser glides (F-200)', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  const list = conversation(page);
  const fromEnd = () => list.evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight);
  await page.evaluate((pieces) => window.__acwMockCore?.scriptReply({ pieces, pieceMs: 10 }), Array.from({ length: 150 }, (_, n) => `Line ${n}.\n\n`));
  await box(page).fill('Tell me more.');
  await box(page).press('Enter');
  await expect.poll(() => list.evaluate((el) => el.scrollTop)).toBeGreaterThan(200);
  // Neither a swipe to the side nor a wheel that a box inside the list takes for itself goes up in it.
  const goesOn = async () => {
    const before = await list.evaluate((el) => el.scrollTop);
    await expect.poll(() => list.evaluate((el) => el.scrollTop)).toBeGreaterThan(before + 100);
  };
  await list.evaluate((el) => el.dispatchEvent(new WheelEvent('wheel', { deltaX: -80, deltaY: -5, bubbles: true })));
  await goesOn();
  const inner = await list.evaluate((el) => {
    const box = el.lastElementChild!.appendChild(document.createElement('div'));
    const long = box.appendChild(document.createElement('div'));
    Object.assign(box.style, { height: '20px', overflow: 'auto' });
    long.style.height = '200px';
    box.scrollTop = 50;
    long.dispatchEvent(new WheelEvent('wheel', { deltaY: -100, bubbles: true }));
    return box.scrollTop;
  });
  expect(inner).toBe(50);
  await goesOn();
  // The first small step of a glide, still within what counts as the end.
  await list.evaluate((el) => {
    el.dispatchEvent(new WheelEvent('wheel', { deltaY: -100, bubbles: true }));
    el.scrollBy({ top: -6 });
  });
  const top = await list.evaluate((el) => el.scrollTop);
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'done');
  expect(await list.evaluate((el) => el.scrollTop)).toBe(top);
  // Down to the end again, it goes on with what comes.
  await list.evaluate((el) => el.scrollTo({ top: el.scrollHeight }));
  await expect.poll(fromEnd).toBeLessThan(2);
});

test('what starts or goes on with a reply brings the chat to its end, and so does another conversation (F-200)', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  const list = conversation(page);
  const fromEnd = () => list.evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight);
  const long = Array.from({ length: 60 }, (_, n) => `Line ${n}.\n\n`);
  /** The user reads the start of the conversation. */
  const readStart = async () => {
    await expect.poll(fromEnd).toBeLessThan(2);
    await list.evaluate((el) => new Promise((done) => {
      el.addEventListener('scroll', () => requestAnimationFrame(done), { once: true });
      el.scrollTo({ top: 0 });
    }));
    expect(await fromEnd()).toBeGreaterThan(200);
  };
  /** From the palette, since a click on the card would scroll to it first. */
  const fromPalette = async (id: string) => {
    await page.keyboard.press('Control+k');
    await page.getByRole('dialog', { name: 'Command palette' }).locator(`[data-action-id="${id}"]`).click();
  };
  // A short conversation, and then the long one.
  await box(page).fill('Hello.');
  await box(page).press('Enter');
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'done');
  await fromPalette('chat.new');
  await expect(messages(page)).toHaveCount(0);
  await page.evaluate(
    (scripts) => scripts.forEach((script) => window.__acwMockCore?.scriptReply(script)),
    [
      { ...ASKING, pieces: long, pieceMs: 1 },
      PLANNING,
      { pieces: ['Exporting.'], calls: [call('export', { part: 'motor_mount', format: 'step' })], confirm: { call: 'call-1', why: 'risky' as const } },
      { pieces: ['Exported.'] },
    ],
  );
  await box(page).fill('Make a motor mount.');
  await box(page).press('Enter');
  await expect(messages(page).nth(1).getByRole('group', { name: 'Questions from the assistant' })).toBeAttached();

  await readStart();
  await fromPalette('chat.answerDefaults');
  await expect(messages(page).nth(3)).toContainText('Here is the plan.');
  await expect.poll(fromEnd).toBeLessThan(2);

  await readStart();
  await fromPalette('chat.approve');
  await expect(messages(page).nth(5).getByRole('group', { name: 'A tool waits for your OK' })).toBeAttached();
  await expect.poll(fromEnd).toBeLessThan(2);

  await readStart();
  await fromPalette('chat.allow');
  await expect(messages(page).nth(6)).toContainText('Exported.');
  await expect.poll(fromEnd).toBeLessThan(2);

  // The build waits for the user's word: without a reply to come, a decision moves nothing.
  await readStart();
  await fromPalette('chat.reject');
  await expect(box(page)).toBeEnabled();
  await frames(page);
  expect(await list.evaluate((el) => el.scrollTop)).toBe(0);

  // To the short conversation and back: the long one shows its end, not where the user left it.
  await fromPalette('chat.open.chat-1');
  await expect(messages(page)).toHaveCount(2);
  await fromPalette('chat.open.chat-2');
  await expect(messages(page).nth(0)).toContainText('Make a motor mount.');
  await expect.poll(fromEnd).toBeLessThan(2);
});

/**
 * As in the app on Linux: WebKit does not keep a place by an element, and it
 * lays out between two frames. So once `gone` has left the panel, the list is
 * moved up, and the reply grows below it, before the move is reported. What
 * it returns tells how far the list was moved.
 */
async function reportsLate(list: Locator, gone: Locator): Promise<() => Promise<number>> {
  const moved = await list.evaluateHandle((el, left) => {
    el.style.setProperty('overflow-anchor', 'none');
    const before = el.scrollTop;
    const by = new Promise<number>((done) => {
      new MutationObserver((_, watch) => {
        if (left!.isConnected) return;
        watch.disconnect();
        done(before - el.scrollTop);
        (el.lastElementChild as HTMLElement).style.paddingTop = '600px';
      }).observe(el.parentElement!, { childList: true, subtree: true });
    });
    return { by };
  }, await gone.elementHandle());
  return () => moved.evaluate(({ by }) => by);
}

test('the chat shows the next card after "Allow", also when the browser reports late that the list got shorter (F-200)', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  const waits = (reply: number) => messages(page).nth(reply).getByRole('group', { name: 'A tool waits for your OK' });
  const exporting = { calls: [call('export', { part: 'motor_mount', format: 'step' })], confirm: { call: 'call-1', why: 'risky' as const } };
  await page.evaluate(
    (scripts) => scripts.forEach((script) => window.__acwMockCore?.scriptReply(script)),
    [PLANNING, { ...exporting, pieces: Array.from({ length: 60 }, (_, n) => `Line ${n}.\n\n`) }],
  );
  const stream = await heldReply(page, { ...exporting, pieces: ['Once more.'] });
  await box(page).fill('Export it twice.');
  await box(page).press('Enter');
  await page.getByRole('button', { name: 'Approve and build' }).click();
  const allow = waits(3).getByRole('button', { name: 'Allow', exact: true });
  await expect(allow).toBeInViewport({ ratio: 1 });

  const moved = await reportsLate(conversation(page), waits(3));
  await allow.click();
  expect(await moved()).toBeGreaterThan(0);
  await stream();
  await expect(waits(4).getByRole('button', { name: 'Allow', exact: true })).toBeInViewport({ ratio: 1 });
});

test('the chat goes on following a reply when something above the message box goes (F-200)', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  const list = conversation(page);
  const fromEnd = () => list.evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight);
  await page.getByRole('button', { name: 'Motor mount', exact: true }).click();
  await page.evaluate((script) => window.__acwMockCore?.scriptReply(script), { pieces: Array.from({ length: 60 }, (_, n) => `Line ${n}.\n\n`) });
  await box(page).fill('Tell me about it.');
  await box(page).press('Enter');
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'done');
  const stream = await heldReply(page, { pieces: ['It holds the motor.'] });
  await box(page).fill('In short?');
  await box(page).press('Enter');
  await expect(messages(page)).toHaveCount(4);
  await expect.poll(fromEnd).toBeLessThan(2);

  // Without the selection the box is lower, and the list has more room.
  const moved = await reportsLate(list, assistant(page).locator('.attached'));
  await assistant(page).getByRole('button', { name: 'Clear the selection' }).click();
  expect(await moved()).toBeGreaterThan(0);
  await stream();
  await expect(messages(page).nth(3)).toHaveAttribute('data-state', 'done');
  await expect(messages(page).nth(3).getByText('It holds the motor.')).toBeInViewport({ ratio: 1 });
  await expect.poll(fromEnd).toBeLessThan(2);
});

test('while a tool runs for long, the reply names it (F-202)', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  const calls = [{ id: 'call-1', tool: 'get_model_summary', input: {}, state: 'ok' as const, code: null, detail: null }];
  await page.evaluate((script) => {
    window.__acwMockCore?.scriptReply(script);
    window.__acwMockCore?.scriptReply({ pieces: ['The base is 4 mm thick.'] });
  }, { pieces: ['Let me look.'], calls, callMs: 1500 });
  await box(page).fill('How thick is the base?');
  await box(page).press('Enter');
  const tools = messages(page).nth(1).getByRole('list', { name: 'Tools the assistant used' });
  await expect(tools).toHaveAttribute('aria-busy', 'true');
  await expect(tools.getByRole('listitem').first()).toHaveText('get_model_summary');
  await expect(tools.getByRole('status')).toHaveText('Running…');
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'streaming');
  // Then it says what came of it.
  await expect(tools.getByRole('listitem')).toHaveText([/get_model_summary\s*done/]);
  await expect(tools).not.toHaveAttribute('aria-busy');
});

test('a reply shows the tools it called, and the turn goes on with their results', async ({ page }) => {
  const { errors, outside } = await open(page);
  await openGearbox(page);
  await page.evaluate(() => {
    const core = window.__acwMockCore;
    core?.scriptReply({
      pieces: ['Let me look.'],
      calls: [
        { id: 'call-1', tool: 'get_model_summary', input: { detail: 'outline' }, state: 'ok', code: null, detail: null },
        {
          id: 'call-2',
          tool: 'set_parameter',
          input: { name: 'base_t', value: '5 mm' },
          state: 'failed',
          code: 'DENIED',
          detail: 'set_parameter changes the model, and that takes a plan the user approved (F-204)',
        },
      ],
    });
    core?.scriptReply({ pieces: ['The base is 4 mm thick.'] });
  });
  await box(page).fill('How thick is the base?');
  await box(page).press('Enter');
  await expect(messages(page)).toHaveCount(3);
  const first = messages(page).nth(1);
  const calls = first.getByRole('list', { name: 'Tools the assistant used' }).getByRole('listitem');
  await expect(calls).toHaveCount(2);
  await expect(calls.nth(0)).toHaveText(/get_model_summary\s*done/);
  await expect(calls.nth(1)).toHaveAttribute('data-state', 'failed');
  await expect(calls.nth(1)).toContainText('set_parameter');
  await expect(calls.nth(1)).toContainText('failed');
  await expect(calls.nth(1)).toContainText('that takes a plan the user approved');
  await expect(messages(page).nth(2)).toHaveAttribute('data-state', 'done');
  await expect(messages(page).nth(2)).toContainText('The base is 4 mm thick.');
  await expect(assistant(page).getByRole('button', { name: 'Send' })).toBeVisible();
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

/** A reply that asks two questions, the first with answers to pick from. */
const ASKING = {
  pieces: ['Two questions first.'],
  calls: [
    {
      id: 'call-1',
      tool: 'ask_questions',
      input: {
        questions: [
          { question: 'Which motor does the mount hold?', default: '540 can', options: ['540 can', '380 can'] },
          { question: 'How thick is the base plate?', default: '3 mm' },
        ],
      },
      state: 'ok' as const,
      code: null,
      detail: null,
    },
  ],
};

/** A reply that submits a plan. */
const PLANNING = {
  pieces: ['Here is the plan.'],
  calls: [
    {
      id: 'call-1',
      tool: 'submit_plan',
      input: { steps: ['Base plate'], assertions: [{ id: 'fits', kind: 'fits_target', part: 'mount' }] },
      state: 'ok' as const,
      code: null,
      detail: null,
    },
  ],
};

test('the questions wait in a card, and the answers go back for the plan (F-203)', async ({ page }) => {
  const { errors, outside } = await open(page);
  await openGearbox(page);
  await page.evaluate(
    ({ asking, planning }) => {
      window.__acwMockCore?.scriptReply(asking);
      window.__acwMockCore?.scriptReply(planning);
    },
    { asking: ASKING, planning: PLANNING },
  );
  await box(page).fill('Make a motor mount.');
  await box(page).press('Enter');
  const card = messages(page).nth(1).getByRole('group', { name: 'Questions from the assistant' });
  await expect(card).toBeVisible();
  // The turn ended: the card waits for the user.
  await expect(assistant(page).getByRole('button', { name: 'Send', exact: true })).toBeVisible();
  const motor = card.getByRole('textbox', { name: 'Which motor does the mount hold?' });
  const plate = card.getByRole('textbox', { name: 'How thick is the base plate?' });
  await expect(motor).toHaveAttribute('placeholder', '540 can');
  await expect(card).toContainText('Proposal: 3 mm');
  await card.getByRole('radio', { name: '380 can' }).check();
  await expect(motor).toHaveValue('380 can');
  await expect(plate).toHaveValue('');
  await card.getByRole('button', { name: 'Send answers' }).click();

  await expect(messages(page)).toHaveCount(4);
  await expect(card).toHaveCount(0);
  const answers = messages(page).nth(2).getByRole('definition');
  await expect(answers).toHaveText(['380 can', /^3 mm\s*proposal$/]);
  await expect(messages(page).nth(3)).toHaveAttribute('data-state', 'done');
  await expect(messages(page).nth(3)).toContainText('Here is the plan.');
  await expect(messages(page).nth(3)).toContainText(/submit_plan\s*done/);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the proposals are one click away, also from the palette (F-203, NF-20)', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await page.evaluate((asking) => window.__acwMockCore?.scriptReply(asking), ASKING);
  await box(page).fill('Make a motor mount.');
  await box(page).press('Enter');
  const card = messages(page).nth(1).getByRole('group', { name: 'Questions from the assistant' });
  await expect(card).toBeVisible();
  const plate = card.getByRole('textbox', { name: 'How thick is the base plate?' });
  await plate.fill('4 mm');
  await card.getByRole('radio', { name: '380 can' }).check();
  // A change to the conversation, such as an attached image, keeps what was typed.
  await page.evaluate(() =>
    window.__acwMockCore?.pickImage({ name: 'sketch.png', media_type: 'image/png', bytes: 2048 }),
  );
  await assistant(page).getByRole('button', { name: 'Attach' }).click();
  await expect(assistant(page)).toContainText('sketch.png');
  await expect(plate).toHaveValue('4 mm');
  await expect(card.getByRole('radio', { name: '380 can' })).toBeChecked();
  // Taking the proposals takes every one, the typed answers too.
  await box(page).focus();
  await page.keyboard.press('Control+K');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('Take every proposed answer');
  await page.keyboard.press('Enter');
  await expect(messages(page)).toHaveCount(4);
  await expect(messages(page).nth(2).getByRole('definition')).toHaveText([
    /^540 can\s*proposal$/,
    /^3 mm\s*proposal$/,
  ]);
  await expect(card).toHaveCount(0);
});

/** A tool call of a scripted reply, as the core has run it. */
function call(tool: string, input: unknown) {
  return { id: 'call-1', tool, input, state: 'ok' as const, code: null, detail: null };
}

/** A plan for a thicker base, and the build's replies after its approval. */
const BASE_PLAN = {
  summary: 'A thicker base plate',
  steps: ['Make the base 5 mm thick', 'Check the plate height'],
  assertions: [
    { id: 'thick', kind: 'size', part: 'motor_mount', axis: 'Z', min_mm: 4.9, max_mm: 5.1 },
    { id: 'fits', kind: 'fits_target', part: 'motor_mount' },
  ],
};
const PROPOSING = { pieces: ['Here is the plan.'], calls: [call('submit_plan', BASE_PLAN)] };
const BUILDING = { pieces: ['Building.'], calls: [call('set_parameter', { name: 'base_t', value: '6 mm' })] };

function sent(page: Page, command: string) {
  return page.evaluate(
    (c) => window.__acwMockCore?.calls.filter((made) => made.command === c).map((made) => made.args) ?? [],
    command,
  );
}

test('the plan card offers no diameter for a hole the app sizes itself (F-204, AD-04)', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  const hole = { kind: 'hole', part: 'motor_mount' };
  const plan = {
    steps: ['A shaft hole and two screw holes'],
    assertions: [
      { ...hole, id: 'shaft', feature: 'shaft', hole_kind: 'plain', min_mm: 6.9, max_mm: 7.1 },
      { ...hole, id: 'screws', feature: 'screws', hole_kind: 'clearance', size: 'M3' },
    ],
  };
  await page.evaluate((reply) => window.__acwMockCore?.scriptReply(reply), {
    pieces: ['Here is the plan.'],
    calls: [call('submit_plan', plan)],
  });
  await box(page).fill('Add the holes.');
  await box(page).press('Enter');
  const card = messages(page).nth(1).getByRole('region', { name: 'Plan from the assistant' });
  await card.getByRole('button', { name: 'Edit' }).click();
  await expect(card.getByRole('spinbutton', { name: 'Maximum in mm for shaft' })).toHaveValue('7.1');
  await expect(card.getByRole('button', { name: 'Remove check screws' })).toBeVisible();
  await expect(card.getByRole('spinbutton', { name: /for screws/ })).toHaveCount(0);
});

test('a plan beyond the limits per request says so before it is approved (F-209)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  const large = {
    summary: 'A watering can in one smooth shape',
    steps: ['Body and spout: 17 ovals and one loft', 'The handle: 17 sections and one loft', 'The hollow inside'],
    call_count: 83,
    assertions: [{ id: 'fits', kind: 'fits_target', part: 'motor_mount' }],
  };
  await page.evaluate(
    (replies) => replies.forEach((reply) => window.__acwMockCore?.scriptReply(reply)),
    [
      { pieces: ['A small one.'], calls: [call('submit_plan', { ...large, call_count: 8 })] },
      { pieces: ['Here is the plan.'], calls: [call('submit_plan', large)] },
      { pieces: ['Going round.'], limit: { limit: 'stalled' as const, allowed: 50, used: 50 } },
      { pieces: ['The same again.'], limit: { limit: 'repeated' as const, allowed: 5, used: 5 } },
    ],
  );
  const cards = messages(page).getByRole('region', { name: 'Plan from the assistant' });
  // An ordinary plan needs nothing beyond the limits, and says nothing.
  await box(page).fill('A small can.');
  await box(page).press('Enter');
  await expect(cards.first()).toContainText('Waits for your approval');
  await expect(page.getByTestId('plan-raises')).toHaveCount(0);

  await box(page).fill('The whole can.');
  await box(page).press('Enter');
  const card = cards.nth(1);
  const note = card.getByRole('note');
  await expect(note).toContainText('This plan takes about 83 tool calls.');
  await expect(note.getByRole('listitem')).toHaveText([
    'up to 124 tool calls instead of 50',
    'up to 5,500,000 tokens instead of 1,000,000',
  ]);
  await expect(note).toContainText('Your limits on time and cost stay as they are.');
  // It stays in sight while the user edits, and the edit keeps the count.
  await card.getByRole('button', { name: 'Edit' }).click();
  await card.getByRole('textbox', { name: 'Step 3' }).fill('The hollow inside, 2 mm smaller');
  await expect(note).toBeVisible();
  await card.getByRole('button', { name: 'Approve and build' }).click();
  await expect(note).toHaveCount(0);
  const [approved] = await sent(page, 'chat_approve');
  expect(approved).toMatchObject({ edited: { call_count: 83 } });
  // A build that goes in circles stops, and says why.
  await expect(messages(page).last()).toContainText(
    'The assistant stopped: 50 of its tool calls changed nothing, or repeated a change it had already made.',
  );
  await expect(card).toContainText('Stopped before the check');
  // ACW-269: it says what became of the parts that stood in the view.
  const lost = 'Nothing of this build was kept: the model is as it was before.';
  await expect(messages(page).last()).toContainText(lost);
  // So does a turn whose model makes one mistake over and over.
  await box(page).fill('A lid for it.');
  await box(page).press('Enter');
  await expect(messages(page).last()).toContainText(
    'The assistant stopped: a tool refused its calls 5 times for the same reason.',
  );
  await expect(messages(page).last()).toContainText('Word the request in another way, or choose a larger model.');
  // That one built nothing.
  await expect(messages(page).last()).not.toContainText(lost);
  expect(errors).toEqual([]);
});

test('a build at its limit waits with what it built, and goes on, is kept or is rejected (F-209, F-205)', async ({ page }) => {
  const { errors, outside } = await open(page);
  await openGearbox(page);
  const plan = {
    summary: 'A thicker base with ribs',
    steps: ['Set the base to 6 mm', 'Two ribs on it'],
    assertions: [
      { id: 'thick', kind: 'size', part: 'motor_mount', axis: 'Z', min_mm: 1, max_mm: 50 },
      { id: 'ribs', kind: 'size', part: 'motor_mount', axis: 'X', min_mm: 1, max_mm: 90 },
    ],
  };
  const check = (id: string, status: 'passed' | 'failed') => ({ id, status, measured_mm: null, detail: null });
  const stands = { checks: [check('thick', 'passed'), check('ribs', 'failed')] };
  const thicker = (value: string): MockReply => ({ pieces: ['The base.'], calls: [call('set_parameter', { name: 'base_t', value })] });
  const script = (...replies: MockReply[]) =>
    page.evaluate((all) => all.forEach((reply) => window.__acwMockCore?.scriptReply(reply)), replies);
  const ask = async (...replies: MockReply[]) => {
    await script({ pieces: ['Here is the plan.'], calls: [call('submit_plan', plan)] }, ...replies);
    await box(page).fill('A thicker base with ribs.');
    await box(page).press('Enter');
    await cards.last().getByRole('button', { name: 'Approve and build' }).click();
  };
  const cards = messages(page).getByRole('region', { name: 'Plan from the assistant' });

  await page.getByRole('tab', { name: 'History' }).click();
  await expect(steps(page)).not.toHaveCount(0);
  const before = await steps(page).count();
  await ask({ ...thicker('6 mm'), limit: { limit: 'repeated', allowed: 5, used: 5 }, verdict: stands });
  const card = cards.first();
  await expect(card).toHaveAttribute('data-state', 'review');
  await expect(card.getByText('Stopped early, and waits for you')).toBeVisible();
  await expect(page.getByTestId('plan-paused')).toHaveText(/a tool refused its calls 5 times for the same reason/);
  await expect(card).toContainText('1 of 2 hold so far');
  await expect(card).toContainText('The app tells the assistant to take another way first.');
  await expect(messages(page).last()).toContainText('What is built so far is kept, and waits for your decision.');
  // No new request comes before the user's decision, so nothing says to word it in another way.
  await expect(messages(page).last()).not.toContainText('Word the request');
  await expect(page.locator('canvas')).not.toHaveAttribute('data-ghost', '0');
  await expect(box(page)).toBeDisabled();

  // It goes on with what is there, from the row above the message box, and is finished like any build.
  await script(thicker('7 mm'), { pieces: ['Built.'] });
  const waits = assistant(page).getByRole('group', { name: "The assistant's change" });
  await expect(waits.getByRole('button')).toHaveText(['Reject', 'Keep as it is', 'Go on']);
  await waits.getByRole('button', { name: 'Go on' }).click();
  await expect(messages(page).getByText('Let the build go on.')).toBeVisible();
  await expect(messages(page).getByText('What you built before is still there.')).toHaveCount(0);
  await expect(messages(page).getByText('Word the request')).toHaveCount(0);
  await expect(card.getByText('Waits for your decision')).toBeVisible();
  await expect(page.getByTestId('plan-paused')).toHaveCount(0);
  await expect(card).toContainText('2 of 2 hold');
  expect(await sent(page, 'chat_go_on')).toEqual([{}]);
  await expect(waits.getByRole('button')).toHaveText(['Reject', 'Accept']);
  await waits.getByRole('button', { name: 'Accept' }).click();
  await expect(card.getByText('Accepted')).toBeVisible();

  // Kept as it is, the card still says that the build is not finished.
  await ask({ ...thicker('8 mm'), end: 'hang' });
  await expect(messages(page).last()).toHaveAttribute('data-state', 'streaming');
  await assistant(page).getByRole('button', { name: 'Stop', exact: true }).click();
  // It had changed nothing yet, so there is nothing to keep.
  await expect(cards.last().getByText('Stopped before the check')).toBeVisible();
  await ask({ ...thicker('8 mm'), limit: { limit: 'tool_calls', allowed: 50, used: 50 }, verdict: stands });
  await cards.last().getByRole('button', { name: 'Keep as it is' }).click();
  await expect(cards.last().getByText('Kept as it was, not finished')).toBeVisible();
  await expect(cards.last()).toContainText('1 of 2 hold so far');
  await expect(page.locator('canvas')).toHaveAttribute('data-ghost', '0');
  await expect(steps(page)).toHaveCount(before + 2);

  await ask({ ...thicker('9 mm'), limit: { limit: 'time', allowed: 15, used: 15 } });
  // NF-05: at the end of its time it stops at once, so the kernel has measured nothing for the card.
  await expect(page.getByTestId('plan-paused')).toContainText('what the app measures at the end is still open');
  await cards.last().getByRole('button', { name: 'Reject' }).click();
  await expect(cards.last().getByText('Rejected')).toBeVisible();
  await expect(steps(page)).toHaveCount(before + 2);
  await expect(box(page)).toBeEnabled();
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a plan waits as a card, the user edits and approves it, and the app checks the build (F-204, AD-18)', async ({
  page,
}) => {
  const { errors, outside } = await open(page);
  await openGearbox(page);
  await page.evaluate(
    (replies) => {
      for (const reply of replies) window.__acwMockCore?.scriptReply(reply);
    },
    [
      PROPOSING,
      BUILDING,
      // The first check fails: the model fixes the build, and the core measures again.
      {
        pieces: ['Built.'],
        verdict: {
          checks: [
            { id: 'thick', status: 'failed' as const, measured_mm: 6, detail: 'its extent along Z is 6 mm' },
          ],
        },
      },
      { pieces: ['Fixing.'], calls: [call('set_parameter', { name: 'base_t', value: '5 mm' })] },
      { pieces: ['Fixed.'] },
    ],
  );
  await box(page).fill('Make the base thicker.');
  await box(page).press('Enter');
  const card = messages(page).nth(1).getByRole('region', { name: 'Plan from the assistant' });
  await expect(card).toContainText('Waits for your approval');
  await expect(card.getByRole('list', { name: 'Steps' }).getByRole('listitem')).toHaveText([
    'Make the base 5 mm thick',
    'Check the plate height',
  ]);
  const checks = card.getByRole('list', { name: 'Done when' }).getByRole('listitem');
  await expect(checks).toHaveText([
    /Not measured yet\s*Motor mount: size along Z, 4.9 to 5.1 mm/,
    /Not measured yet\s*Motor mount: fits its printer/,
  ]);
  // Plan and act are separate: nothing was built before the approval.
  await expect(box(page)).toBeEnabled();

  // The user edits the plan: a step, a limit, and one check less.
  await card.getByRole('button', { name: 'Edit' }).click();
  await card.getByRole('textbox', { name: 'Step 2' }).fill('Keep the plate height');
  await card.getByRole('spinbutton', { name: 'Maximum in mm for thick' }).fill('5.2');
  await card.getByRole('button', { name: 'Remove check fits' }).click();
  await expect(card.getByRole('button', { name: 'Remove check thick' })).toBeDisabled();
  await card.getByRole('button', { name: 'Approve and build' }).click();

  await expect(messages(page).nth(2)).toContainText('Edited and approved the plan.');
  const [approved] = await sent(page, 'chat_approve');
  expect(approved).toEqual({
    plan: 2,
    edited: {
      summary: 'A thicker base plate',
      steps: ['Make the base 5 mm thick', 'Keep the plate height'],
      assertions: [{ id: 'thick', kind: 'size', part: 'motor_mount', axis: 'Z', min_mm: 4.9, max_mm: 5.2 }],
    },
  });
  // Verify sends the failed check back to the model; the second round holds.
  await expect(messages(page).nth(4)).toContainText('The app checked the build: 0 of 1 hold.');
  await expect(card).toContainText('Waits for your decision');
  await expect(messages(page).nth(6)).toContainText('The app checked the build: 1 of 1 hold.');
  // The app's note sits below the reply's text, never over it.
  const reply = messages(page).nth(6);
  const said = await reply.locator('.text').last().boundingBox();
  const note = await reply.locator('.verdict').boundingBox();
  expect(said).not.toBeNull();
  expect(note).not.toBeNull();
  expect(note!.y).toBeGreaterThanOrEqual(said!.y + said!.height);
  // It is a box of its own, not a line of the reply.
  await expect(reply.locator('.verdict')).toHaveCSS('border-top-style', 'solid');
  await expect(card).toContainText('Verified by the app, not the assistant: 1 of 1 hold');
  await expect(card).toContainText('The app checked the build 2 times.');
  await expect(card).toContainText('You edited this plan before approving it.');
  await expect(checks).toHaveText([/Holds\s*Motor mount: size along Z, 4.9 to 5.2 mm/]);
  // The change waits: the composer is locked until the user decides.
  await expect(box(page)).toBeDisabled();
  await expect(assistant(page)).toContainText('Locked while the assistant\'s change waits.');
  // F-205: the change shows as a ghost over the saved model, and the card
  // lists what it alters, each value before and after.
  const preview = card.getByRole('region', { name: 'Preview' });
  await expect(preview).toContainText('Not applied');
  const rows = preview.locator('dl > div');
  await expect(rows).toHaveText([
    /^base_t\s*4.00 mm\s*→\s*to\s*5.00 mm\s*$/,
    /^plate_h\s*48.00 mm\s*→\s*to\s*60.00 mm\s*$/,
    /^Motor mount: size along Z\s*4.00 mm\s*→\s*to\s*5.00 mm\s*$/,
    /^Motor mount: volume\s*9.47 cm³\s*→\s*to\s*11.84 cm³\s*$/,
    // F-600: the estimate for the part's PLA, two walls and 15 % infill.
    /^Motor mount: estimated mass, PLA\s*6.7 g\s*→\s*to\s*7.3 g\s*$/,
    // F-510: what the slicer says, with the difference.
    /^Motor mount: print time in Bambu Studio\s*26 min 47 s\s*→\s*to\s*28 min 44 s\s*\+1 min 57 s\s*$/,
    /^Motor mount: filament\s*6.7 g\s*→\s*to\s*7.3 g\s*\+0.6 g\s*$/,
  ]);
  await expect(page.locator('canvas')).toHaveAttribute('data-ghost', '1');
  await expect(page.getByText("Assistant's change, not applied")).toBeVisible();
  // The saved model is unchanged until Accept.
  await expect(page.getByRole('complementary', { name: 'Project', exact: true })).toContainText(/base_t\s*4.00 mm/);

  await card.getByRole('button', { name: 'Accept' }).click();
  await expect(card).toContainText('Accepted');
  await expect(box(page)).toBeEnabled();
  await expect(preview).toHaveCount(0);
  await expect(page.locator('canvas')).toHaveAttribute('data-ghost', '0');
  await expect(page.getByText("Assistant's change, not applied")).toHaveCount(0);
  expect(await sent(page, 'chat_accept')).toEqual([{ label: 'Assistant: A thicker base plate' }]);
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(steps(page).first()).toHaveText(
    'Assistant: A thicker base plate',
  );
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the card names the material a plan sets, and a size that waits for a later stage says so (F-204, F-209, F-215)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  const summary = 'The gearbox for a warm place, in a filament that stands the heat of the motor. '.repeat(9).trim();
  const plan = {
    summary,
    parameters: [{ name: 'base_t', value: '5 mm' }, { name: 'lid_t', value: '3 mm' }],
    steps: ['Set the sizes', 'Make the mount in ASA'],
    assertions: [{ id: 'fits', kind: 'fits_target', part: 'motor_mount', material: 'asa' }],
  };
  const check = (id: string, status: 'passed' | 'pending', detail: string | null = null) => ({ id, status, measured_mm: null, detail });
  const checks = [
    check('fits', 'passed'),
    check('parameters.base_t', 'passed'),
    check('parameters.lid_t', 'pending', 'nothing uses lid_t yet: the later stages have to'),
    check('parameters.plate_h', 'passed'),
  ];
  await page.evaluate((replies) => replies.forEach((reply) => window.__acwMockCore?.scriptReply(reply)), [
    { pieces: ['Here is the plan.'], calls: [call('submit_plan', plan)] },
    BUILDING,
    { pieces: ['Built.'], verdict: { checks } },
  ]);
  await box(page).fill('It gets warm there.');
  await box(page).press('Enter');
  const card = messages(page).nth(1).getByRole('region', { name: 'Plan from the assistant' });
  await expect(card).toContainText('Motor mount: printed in ASA, and fits its printer');
  await expect(card).toContainText(summary);
  // A long summary is there whole to edit, too.
  await card.getByRole('button', { name: 'Edit' }).click();
  await expect(card.getByRole('textbox', { name: 'Summary' })).toHaveValue(summary);
  await card.getByRole('textbox', { name: 'Summary' }).fill(`${summary} And a lid.`);
  await card.getByRole('button', { name: 'Approve and build' }).click();
  await expect(card).toContainText('Waits for your decision');
  await expect(card).toContainText(`${summary} And a lid.`);
  await expect(card.getByRole('list', { name: 'Sizes you can change later' }).getByRole('listitem')).toHaveText([
    /Holds\s*base_t = 5 mm/,
    /lid_t = 3 mm\s*nothing uses lid_t yet: the later stages have to/,
    /Holds\s*plate_h\s*set by an earlier stage/,
  ]);
  // No warning: nothing is wrong with what waits.
  const waits = '3 of 4 hold. The rest waits for later stages';
  await expect(card).toContainText(`Verified by the app, not the assistant: ${waits}`);
  const told = messages(page).getByText(`The app checked the build: ${waits}.`);
  await expect(told).toBeVisible();
  await expect(page.locator('[data-all-hold="false"]')).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('a plan that only sets sizes is edited and approved without another check (F-204, F-215)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  const plan = {
    parameters: [{ name: 'base_t', value: '5 mm' }],
    steps: ['Set the size'],
    tools: ['set_parameter', 'get_model_summary'],
    assertions: [],
  };
  const replies = [{ pieces: ['Here is the plan.'], calls: [call('submit_plan', plan)] }, BUILDING, { pieces: ['Set.'] }];
  await page.evaluate((all) => all.forEach((reply) => window.__acwMockCore?.scriptReply(reply)), replies);
  await box(page).fill('Make the base 5 mm.');
  await box(page).press('Enter');
  const card = messages(page).nth(1).getByRole('region', { name: 'Plan from the assistant' });
  await expect(card).toContainText('base_t = 5 mm');
  await expect(card.getByRole('list', { name: 'Done when' })).toHaveCount(0);
  await card.getByRole('button', { name: 'Edit' }).click();
  await card.getByRole('textbox', { name: 'Step 1' }).fill('Set the thickness of the base');
  await card.getByRole('button', { name: 'Approve and build' }).click();
  await expect(card).toContainText('Waits for your decision');
  await expect(card).toContainText('Set the thickness of the base');
  expect(errors).toEqual([]);
});

test('a plan is approved from the palette, and a rejected build keeps nothing (F-204, F-205, NF-20)', async ({
  page,
}) => {
  await open(page);
  await openGearbox(page);
  await page.evaluate(
    (replies) => {
      for (const reply of replies) window.__acwMockCore?.scriptReply(reply);
    },
    // A slow build, so the user can put the assistant away meanwhile. The
    // part's box meets the printer's cutter corner, which its box alone
    // cannot settle (F-802).
    [
      PROPOSING,
      { ...BUILDING, pieces: Array(30).fill('.') },
      {
        pieces: ['Built.'],
        verdict: {
          checks: [
            { id: 'thick', status: 'passed' as const, measured_mm: 5, detail: null },
            {
              id: 'fits',
              status: 'unchecked' as const,
              measured_mm: null,
              detail: 'its box fits only if its outline clears the exclusion zone "Filament cutter stopper"',
            },
          ],
        },
      },
    ],
  );
  await box(page).fill('Make the base thicker.');
  await box(page).press('Enter');
  const card = messages(page).nth(1).getByRole('region', { name: 'Plan from the assistant' });
  await expect(card).toContainText('Waits for your approval');
  await box(page).focus();
  await page.keyboard.press('Control+K');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('Approve and build');
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Minimize the assistant' }).click();
  await expect(page.getByRole('complementary', { name: 'Assistant, minimized' })).toBeVisible();
  // The preview brings the assistant to the front (spec section 7).
  await expect(card).toContainText('Waits for your decision');
  await expect(page.locator('canvas')).toHaveAttribute('data-ghost', '1');
  // Checks this version cannot make are not counted as held: the work is not done.
  await expect(card).toContainText('Verified by the app, not the assistant: 1 of 2 hold');
  const fits = card.getByRole('list', { name: 'Done when' }).getByRole('listitem').nth(1);
  await expect(fits).toContainText('Not checked');
  await expect(fits).toContainText('Filament cutter stopper');
  await expect(card).not.toContainText('You edited this plan');

  // The composer offers the decision too, so it is in view after a long build.
  const decision = assistant(page).getByRole('group', { name: "The assistant's change" });
  await expect(decision).toContainText("Locked while the assistant's change waits.");
  await decision.getByRole('button', { name: 'Reject' }).click();
  await expect(card).toContainText('Rejected');
  await expect(decision).toHaveCount(0);
  await expect(page.locator('canvas')).toHaveAttribute('data-ghost', '0');
  await expect(card.getByRole('button', { name: 'Accept' })).toHaveCount(0);
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(steps(page)).toHaveText([
    'Set plate_h',
    'Set base_t',
  ]);
  // A new message sets nothing aside: the rejected card keeps its state.
  await box(page).fill('Why?');
  await box(page).press('Enter');
  await expect(messages(page)).toHaveCount(7);
  await expect(card).toContainText('Rejected');
});

test('a message instead of the approval sets the plan aside', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await page.evaluate((reply) => window.__acwMockCore?.scriptReply(reply), PROPOSING);
  await box(page).fill('Make the base thicker.');
  await box(page).press('Enter');
  const card = messages(page).nth(1).getByRole('region', { name: 'Plan from the assistant' });
  await expect(card.getByRole('button', { name: 'Approve and build' })).toBeVisible();
  await box(page).fill('Make it 6 mm instead.');
  await box(page).press('Enter');
  await expect(card).toContainText('Set aside');
  await expect(card.getByRole('button', { name: 'Approve and build' })).toHaveCount(0);
  await expect(card.getByRole('button', { name: 'Edit' })).toHaveCount(0);
});

test('the selection and the attached images go with the message', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await page.getByRole('button', { name: 'Motor mount', exact: true }).click();
  const composer = assistant(page);
  await expect(composer).toContainText('With the selection: Motor mount (the whole part)');

  await page.evaluate(() =>
    window.__acwMockCore?.pickImage({ name: 'sketch.png', media_type: 'image/png', bytes: 245760 }),
  );
  await composer.getByRole('button', { name: 'Attach' }).click();
  await expect(composer).toContainText('sketch.png, 240 KB');
  // A file that is no image is refused, with the reason.
  await page.evaluate(() => window.__acwMockCore?.pickImage({ name: 'notes.txt', media_type: null, bytes: 12 }));
  await composer.getByRole('button', { name: 'Attach' }).click();
  await expect(page.getByRole('alert')).toContainText('The file is not a PNG, JPEG, GIF or WebP image.');
  // A second image, then one taken off again.
  await page.evaluate(() =>
    window.__acwMockCore?.pickImage({ name: 'photo.jpg', media_type: 'image/jpeg', bytes: 2 * 1024 * 1024 }),
  );
  await composer.getByRole('button', { name: 'Attach' }).click();
  await expect(composer).toContainText('photo.jpg, 2.0 MB');
  await composer.getByRole('button', { name: 'Remove photo.jpg' }).click();
  await expect(composer).not.toContainText('photo.jpg');

  // An image alone is a message too; the box may stay empty.
  await composer.getByRole('button', { name: 'Send' }).click();
  await expect(messages(page)).toHaveCount(2);
  const sent = messages(page).nth(0);
  await expect(sent.getByRole('list', { name: 'With the selection' })).toHaveText('Motor mount (the whole part)');
  await expect(sent.getByRole('list', { name: 'Images' })).toHaveText('sketch.png');
  // The images went with the message; the selection stays for the next.
  await expect(composer).not.toContainText('sketch.png, 240 KB');
  await expect(composer).toContainText('With the selection: Motor mount');
  // Clearing the selection sends the next message without it.
  await composer.getByRole('button', { name: 'Clear the selection' }).click();
  await expect(composer).not.toContainText('With the selection');
});

test('a reply can be stopped, keeps what it said, and a failed one says why (F-309)', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await page.evaluate(() => window.__acwMockCore?.scriptReply({ pieces: ['Let me think'], end: 'hang' }));
  await box(page).fill('Design a gearbox.');
  await box(page).press('Enter');
  await expect(messages(page).nth(1)).toContainText('Let me think');
  // While it answers, Send gives way to Stop, and a second message waits.
  await expect(assistant(page).getByRole('button', { name: 'Send' })).toHaveCount(0);
  await box(page).fill('Hello?');
  await box(page).press('Enter');
  await expect(box(page)).toHaveValue('Hello?');
  await assistant(page).getByRole('button', { name: 'Stop' }).click();
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'stopped');
  await expect(messages(page).nth(1)).toContainText('Let me think');
  await expect(messages(page).nth(1)).toContainText('Stopped.');
  await expect(assistant(page).getByRole('button', { name: 'Send' })).toBeEnabled();

  await page.evaluate(() =>
    window.__acwMockCore?.scriptReply({
      pieces: [],
      end: { fail: { code: 'model_refused', detail: 'the model refused the request (429): rate limited' } },
    }),
  );
  await box(page).press('Enter');
  await expect(messages(page).nth(3)).toHaveAttribute('data-state', 'failed');
  await expect(messages(page).nth(3)).toContainText('The model refused the request.');
  await expect(messages(page).nth(3)).toContainText('(429): rate limited');
});

test('a reply that failed is asked for again, and the chat says so (F-309)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  const broken = { code: 'model_bad_call', detail: "the model wrote a tool call that cannot be read: invalid character ':'" };
  const busy = { code: 'model_refused', detail: 'the model refused the request (503): server busy' };
  const long = { code: 'model_too_long', detail: "the request is longer than the model's context window" };
  await page.evaluate(
    (replies) => replies.forEach((reply) => window.__acwMockCore?.scriptReply(reply)),
    [
      { pieces: ['Let me look.'], end: { fail: broken }, retry: { number: 1, of: 3, wait_s: 0 } },
      { pieces: [], end: { fail: busy }, retry: { number: 2, of: 3, wait_s: 30 } },
      { pieces: [], end: { fail: long }, retry: { number: 3, of: 3, wait_s: 0 } },
      { pieces: ['It holds one plate.'] },
      { pieces: [], end: { fail: broken } },
      { pieces: [], limit: { limit: 'window' as const, allowed: 4096, used: 7424 } },
    ],
  );
  await box(page).fill('What is in it?');
  await box(page).press('Enter');
  await expect(messages(page).nth(4)).toHaveAttribute('data-state', 'done');
  await expect(messages(page).nth(4)).toContainText('It holds one plate.');
  // What the lost reply said stays, with a quiet note: nothing for the user to do.
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'retried');
  await expect(messages(page).nth(1)).toContainText('Let me look.');
  await expect(messages(page).nth(1)).toContainText(
    'The model wrote a tool call that could not be read. Nothing of this reply ran, and the app asked again (1 of 3).',
  );
  await expect(messages(page).nth(2)).toContainText('so the app set out to ask again after 30 seconds (2 of 3).');
  await expect(messages(page).nth(3)).toContainText('The app shortened it and asked again (3 of 3).');
  await expect(messages(page).getByRole('alert')).toHaveCount(0);

  // After the last try, and where no try helps, it says what to do.
  await box(page).fill('And now?');
  await box(page).press('Enter');
  await expect(messages(page).nth(6)).toHaveAttribute('data-state', 'failed');
  await expect(messages(page).nth(6).getByRole('alert')).toContainText(
    "The model's tool calls could not be read, also after the app asked again.",
  );
  await box(page).fill('Once more.');
  await box(page).press('Enter');
  await expect(messages(page).nth(8)).toHaveAttribute('data-state', 'limit');
  await expect(messages(page).nth(8)).toContainText(
    "The model's context window is too small: this request needs 7,424 tokens, and the model runs with 4,096.",
  );
  await expect(messages(page).nth(8)).toContainText('OLLAMA_CONTEXT_LENGTH=32768');

  // The app says that it waits only while it does, so not after Stop.
  await page.evaluate(
    (replies) => replies.forEach((reply) => window.__acwMockCore?.scriptReply(reply)),
    [
      { pieces: [], end: { fail: busy }, retry: { number: 1, of: 3, wait_s: 10 } },
      { pieces: [], end: 'hang' as const },
    ],
  );
  await box(page).fill('Are you there?');
  await box(page).press('Enter');
  await expect(messages(page).nth(10)).toContainText('The app waits 10 seconds and asks again (1 of 3).');
  await page.getByRole('button', { name: 'Stop', exact: true }).click();
  await expect(messages(page).nth(11)).toHaveAttribute('data-state', 'stopped');
  await expect(messages(page).nth(10)).toContainText('so the app set out to ask again after 10 seconds (1 of 3).');
  await expect(messages(page).nth(10)).not.toContainText('The app waits');
  expect(errors).toEqual([]);
});

/**
 * Clicks the button of the action `id` in the page and answers how many
 * milliseconds pass until a frame shows `shown`, a CSS selector.
 */
function clickAndTime(page: Page, id: string, shown: string): Promise<number> {
  return page.evaluate(
    ([id, shown]) =>
      new Promise<number>((resolve) => {
        const start = performance.now();
        document.querySelector<HTMLButtonElement>(`button[data-action="${id}"]`)?.click();
        const check = () => {
          if (document.querySelector(shown)) resolve(performance.now() - start);
          else requestAnimationFrame(check);
        };
        requestAnimationFrame(check);
      }),
    [id, shown] as const,
  );
}

test('Stop reaches the turn while a command waits in the core, and says at once that it stops (F-309, NF-05)', async ({
  page,
}) => {
  const { errors } = await open(page);
  await openGearbox(page);
  await page.evaluate(() => window.__acwMockCore?.scriptReply({ pieces: ['Adding the boss.'], end: 'hang' }));
  await box(page).fill('Add a boss.');
  await box(page).press('Enter');
  await expect(messages(page).nth(1)).toContainText('Adding the boss.');

  // A selection that waits in the core, as behind the turn's tool call,
  // and a stop whose answer waits until that call has ended.
  await page.evaluate(() => {
    window.__acwMockCore?.slow('selection_set', 4000);
    window.__acwMockCore?.slow('chat_stop', 600);
  });
  const selection = page.getByRole('region', { name: 'Selection' });
  await page
    .getByRole('complementary', { name: 'Project', exact: true })
    .getByRole('button', { name: 'Spur gear', exact: true })
    .click();
  const elapsed = await clickAndTime(page, 'chat.stop', 'button[data-action="chat.stop"][disabled][aria-label="Stopping…"]');
  console.log(`NF-05: Stop shown as stopping after ${elapsed.toFixed(1)} ms`);
  expect(elapsed).toBeLessThan(100);
  const stop = assistant(page).getByRole('button', { name: 'Stopping…' });
  await expect(stop).toHaveAttribute('title', 'The assistant stops: a tool it is running ends first.');

  // The stop did not wait behind the selection: the turn ends first.
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'stopped', { timeout: 2000 });
  await expect(messages(page).nth(1)).toContainText('Adding the boss.');
  await expect(assistant(page).getByRole('button', { name: 'Send' })).toBeVisible();
  await expect(selection).toHaveCount(0);
  const stops = await page.evaluate(() => window.__acwMockCore?.calls.filter((c) => c.command === 'chat_stop').length);
  expect(stops).toBe(1);
  await expect(selection).toContainText('Spur gear', { timeout: 6000 });
  expect(errors).toEqual([]);
});

test('a message that cannot start at once says what it waits for (ACW-191, NF-05)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  const waits = assistant(page).getByTestId('turn-wait').getByRole('status');
  type Held = { step: () => boolean; release: () => void };

  // The core rebuilds one part after another, and takes no message meanwhile.
  await page.evaluate(() => {
    const core = window.__acwMockCore!;
    const held = { step: core.buildOneByOne(), release: core.hold('chat_send') };
    Object.assign(window, { held });
    held.step();
  });
  await box(page).fill('How thick is the base?');
  await box(page).press('Enter');
  await expect(waits).toHaveText('Waiting until Spur gear is rebuilt…');
  await expect(waits).toBeVisible();
  // The message stays in the box until the assistant has it.
  await expect(box(page)).toHaveValue('How thick is the base?');
  await expect(messages(page)).toHaveCount(0);
  await page.evaluate(() => {
    const { step, release } = (window as unknown as { held: Held }).held;
    while (step());
    release();
  });
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'done');
  await expect(waits).toHaveCount(0);

  // Behind a step of the user's own that is still under way.
  const release = await page.evaluateHandle(() => window.__acwMockCore!.hold('selection_set'));
  await page
    .getByRole('complementary', { name: 'Project', exact: true })
    .getByRole('button', { name: 'Spur gear', exact: true })
    .click();
  await box(page).fill('And this one?');
  await box(page).press('Enter');
  await expect(waits).toHaveText('Waiting until your last step is done…');
  await release.evaluate((go) => go());
  await expect(messages(page).nth(3)).toHaveAttribute('data-state', 'done');
  await expect(waits).toHaveCount(0);
  await expect(messages(page).nth(2)).toContainText('Spur gear');
  expect(errors).toEqual([]);
});

/**
 * Scripts a long reply that streams fast: 7,500 pieces of 80 characters, one
 * every 4 ms. That is 20,000 characters a second, faster than a cloud model
 * writes, in paragraphs of 640. It goes on for 30 s, so that it still streams
 * when a test on a slow computer comes to stop it.
 */
function longReply(): void {
  window.__acwMockCore?.scriptReply({
    pieces: Array.from({ length: 7500 }, (_, n) =>
      `Piece ${String(n).padStart(4, '0')} of the long reply. `.padEnd(79, '.') + (n % 8 === 7 ? '\n' : '.'),
    ),
    pieceMs: 4,
    end: 'hang',
  });
}

/** A slow computer may still be drawing the first 3D view, and shows a reply's first pieces only after that. */
const FIRST_PIECES = { timeout: 15_000 };

test('a reply that grows changes only its last block, and Stop keeps the blocks (NF-05)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  await page.evaluate(longReply);
  await box(page).fill('Explain the whole gearbox.');
  await box(page).press('Enter');
  await expect(messages(page).nth(1)).toContainText('Piece 0050', FIRST_PIECES);

  // What the browser must lay out again is what changed, so this holds on a
  // computer of any speed, where the times below also measure the computer.
  const seen = await page.evaluate(async () => {
    const reply = document.querySelector('li.message[data-state="streaming"]')!;
    const text = reply.querySelector('.text')!;
    const blocks = () => [...text.querySelectorAll(':scope > .block')];
    const until = async (done: () => boolean) => {
      while (!done()) await new Promise((resolve) => setTimeout(resolve, 10));
    };
    const before = blocks();
    const finished = before.slice(0, -1);
    const said = finished.map((block) => block.textContent);
    const touched = new Set<Node>();
    const observer = new MutationObserver((changes) => {
      for (const change of changes) {
        for (const block of finished) if (block.contains(change.target)) touched.add(block);
      }
    });
    observer.observe(text, { characterData: true, childList: true, subtree: true });
    await until(() => blocks().length >= before.length + 3);
    document.querySelector<HTMLButtonElement>('button[data-action="chat.stop"]')?.click();
    await until(() => reply.getAttribute('data-state') === 'stopped');
    observer.disconnect();
    const after = blocks();
    return {
      finished: finished.length,
      touched: touched.size,
      kept: finished.every((block, i) => after[i] === block && block.textContent === said[i]),
      lost: before.filter((block) => !block.isConnected).length,
    };
  });
  expect(seen.finished).toBeGreaterThan(2);
  expect(seen).toEqual({ finished: seen.finished, touched: 0, kept: true, lost: 0 });
  expect(errors).toEqual([]);
});

test('the window answers within 100 ms while a long reply streams fast, and Stop keeps what came (F-309, NF-05)', async ({
  page,
}) => {
  const { errors } = await open(page);
  await openGearbox(page);
  const LAST = 'Piece 7499';
  await page.evaluate(longReply);
  await box(page).fill('Explain the whole gearbox.');
  await box(page).press('Enter');
  await expect(messages(page).nth(1)).toContainText('Piece 0150', FIRST_PIECES);

  // Measured in the page, from the key event to the frame that shows the
  // palette.
  const palette = await page.evaluate(
    () =>
      new Promise<{ ms: number; said: number }>((resolve) => {
        const start = performance.now();
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true, bubbles: true }));
        const check = () => {
          if (document.querySelector('dialog[open]')) {
            const text = document.querySelector('li.message[data-state="streaming"] .text');
            resolve({ ms: performance.now() - start, said: text?.textContent?.length ?? 0 });
          } else requestAnimationFrame(check);
        };
        requestAnimationFrame(check);
      }),
  );
  console.log(`NF-05 while a reply streams: palette shown after ${palette.ms.toFixed(1)} ms`);
  expect(palette.ms).toBeLessThan(100);
  // The reply streamed all along: it grows on behind the palette. A window
  // that answers in one frame shows the palette before the next piece.
  expect(palette.said).toBeGreaterThan(0);
  await expect
    .poll(async () => (await messages(page).nth(1).locator('.text').textContent())?.length ?? 0)
    .toBeGreaterThan(palette.said);
  await page.keyboard.press('Escape');
  await expect(page.locator('dialog[open]')).toHaveCount(0);
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'streaming');
  await expect(messages(page).nth(1)).not.toContainText(LAST);

  const stopped = await clickAndTime(page, 'chat.stop', 'li.message[data-state="stopped"]');
  console.log(`NF-05 while a reply streams: stopped after ${stopped.toFixed(1)} ms`);
  expect(stopped).toBeLessThan(100);
  // What streamed until the stop stays, cut off in the middle; nothing
  // comes after it.
  const kept = await messages(page).nth(1).locator('.text').textContent();
  expect(kept).toContain('Piece 0000');
  expect(kept).toContain('Piece 0150');
  expect(kept).not.toContain(LAST);
  await page.waitForTimeout(200);
  expect(await messages(page).nth(1).locator('.text').textContent()).toBe(kept);
  await expect(assistant(page).getByRole('button', { name: 'Send' })).toBeVisible();
  expect(errors).toEqual([]);
});

test('the picture of the project waits until a reply has ended (F-309, NF-05)', async ({ page }) => {
  const { errors } = await open(page);
  // Notes at each picture whether a reply streams.
  await page.evaluate(() => {
    const scene = window.__acwScene!;
    const draw = scene.picture.bind(scene);
    scene.picture = (bodies) => {
      const streams = document.querySelector('li.message[data-state="streaming"]') !== null;
      document.body.dataset.pictures = `${document.body.dataset.pictures ?? ''}${streams ? 'while it streams ' : 'after it '}`;
      return draw(bodies);
    };
  });
  // The model comes only once the reply streams, however slow the computer is.
  const built = await page.evaluateHandle(() => window.__acwMockCore!.buildOneByOne());
  await openGearbox(page);
  await page.evaluate(longReply);
  await box(page).fill('Explain the whole gearbox.');
  await box(page).press('Enter');
  await expect(messages(page).nth(1)).toContainText('Piece 0050', FIRST_PIECES);
  await built.evaluate((next) => {
    while (next());
  });
  const canvas = page.locator('canvas[data-bodies]');
  await expect(canvas).not.toHaveAttribute('data-bodies', '0');

  // Without the reply it would be drawn after a second.
  await page.waitForTimeout(1500);
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'streaming');
  await expect(page.locator('body')).not.toHaveAttribute('data-pictures');

  await assistant(page).getByRole('button', { name: 'Stop' }).click();
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'stopped');
  await expect(page.locator('body')).toHaveAttribute('data-pictures', 'after it ');
  expect(errors).toEqual([]);
});

test('a tool that needs the user waits in a card for Allow, and Stop still ends the turn (F-209, NF-12)', async ({
  page,
}) => {
  const { errors } = await open(page);
  await openGearbox(page);
  const ok = (id: string, tool: string, input: unknown) => ({ id, tool, input, state: 'ok' as const, code: null, detail: null });
  const exporting = [ok('c1', 'export', { part: 'motor_mount', format: '<b>step</b>' })];
  await page.evaluate(
    (calls) =>
      window.__acwMockCore?.scriptReply({
        pieces: ['Exporting.'],
        calls,
        confirm: { call: 'c1', why: 'after_outside_text' },
      }),
    exporting,
  );
  await page.evaluate(() => window.__acwMockCore?.scriptReply({ pieces: ['Exported.'] }));
  await box(page).fill('Export it like the sketch.');
  await box(page).press('Enter');
  const card = assistant(page).getByRole('group', { name: 'A tool waits for your OK' });
  await expect(card).toContainText('The assistant wants to run export.');
  // The model wrote the input: it shows as text (F-810).
  await expect(card.getByLabel('What the tool gets')).toContainText('"format": "<b>step</b>"');
  // Nothing else goes on until the user decides; Stop stays.
  await expect(box(page)).toBeDisabled();
  await expect(assistant(page)).toContainText('Allow or decline the tool above to go on');
  await expect(assistant(page).getByRole('button', { name: 'Stop' })).toBeEnabled();
  await card.getByRole('button', { name: 'Allow', exact: true }).click();
  await expect(card).toHaveCount(0);
  await expect(messages(page).nth(1).locator('.call')).toContainText('done');
  await expect(messages(page).nth(2)).toContainText('Exported.');
  await expect(box(page)).toBeEnabled();
  // The box takes text while a reply streams, but Enter sends only once
  // the turn has ended.
  await expect(messages(page).nth(2)).toHaveAttribute('data-state', 'done');

  // Stopped while it waits: the call does not run.
  await page.evaluate(
    (calls) =>
      window.__acwMockCore?.scriptReply({ pieces: ['Again.'], calls, confirm: { call: 'c1', why: 'risky' } }),
    exporting,
  );
  await box(page).fill('Once more.');
  await box(page).press('Enter');
  await expect(card).toContainText('deletes, overwrites or leaves the project');
  await assistant(page).getByRole('button', { name: 'Stop' }).click();
  await expect(card).toHaveCount(0);
  await expect(messages(page).nth(4)).toHaveAttribute('data-state', 'stopped');
  await expect(messages(page).nth(4).locator('.call')).toContainText('not run');
  const clicks = await page.evaluate(() =>
    window.__acwMockCore?.calls.filter((c) => c.command === 'chat_confirm').map((c) => c.args),
  );
  expect(clicks).toEqual([{ allow: true }]);
  expect(errors).toEqual([]);
});

test('a turn at its limit stops with a message, and the limits are set in Settings (F-209)', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await page.evaluate(() =>
    window.__acwMockCore?.scriptReply({
      pieces: ['Looking.'],
      limit: { limit: 'cost', allowed: 2, used: 2.04 },
    }),
  );
  await box(page).fill('Look.');
  await box(page).press('Enter');
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'limit');
  await expect(messages(page).nth(1)).toContainText(
    'The assistant stopped: this request reached its limit of 2.00 US dollars.',
  );

  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const settings = page.getByRole('dialog', { name: 'Settings' });
  await settings.getByRole('button', { name: 'AI providers' }).click();
  const limits = settings.getByRole('group', { name: 'Limits per request' });
  await expect(limits.getByLabel('Tool calls')).toHaveValue('50');
  await expect(limits.getByRole('button', { name: 'Save limits' })).toBeDisabled();
  await page.evaluate(() => window.__acwMockCore?.slow('limits_set', 300));
  await limits.getByLabel('Tool calls').fill('20');
  await limits.getByLabel('Cost in US dollars').fill('0.5');
  await limits.getByRole('button', { name: 'Save limits' }).click();
  await expect(limits.getByRole('button', { name: 'Save limits' })).toBeDisabled();
  // A field changed while the limits are sent keeps what the user typed.
  await limits.getByLabel('Tokens').fill('2000000');
  await expect(limits.getByRole('button', { name: 'Save limits' })).toBeEnabled();
  await expect(limits.getByLabel('Tokens')).toHaveValue('2000000');
  await expect(limits.getByLabel('Cost in US dollars')).toHaveValue('0.5');
  // Counts are whole numbers: the card says so before anything is sent.
  await limits.getByLabel('Tokens').fill('2500.5');
  await expect(limits.getByRole('alert')).toContainText('Tool calls, minutes and tokens take whole numbers.');
  await expect(limits.getByRole('button', { name: 'Save limits' })).toBeDisabled();
  await limits.getByLabel('Tokens').fill('1000000');
  await expect(limits.getByRole('alert')).toHaveCount(0);
  // A limit outside its range is refused, and says so.
  await limits.getByLabel('Minutes').fill('0');
  await limits.getByLabel('Minutes').press('Enter');
  await expect(limits.getByRole('alert')).toContainText('A limit is outside its range.');
  const set = await page.evaluate(() =>
    window.__acwMockCore?.calls.filter((c) => c.command === 'limits_set').map((c) => c.args),
  );
  expect(set).toEqual([
    { limits: { tool_calls: 20, minutes: 15, tokens: 1_000_000, cost_usd: 0.5 } },
    { limits: { tool_calls: 20, minutes: 0, tokens: 1_000_000, cost_usd: 0.5 } },
  ]);
});

test('a thinking model says so while it thinks, and a reply its thinking cut off says why (F-302)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  await page.evaluate(() => window.__acwMockCore?.scriptReply({ pieces: [], thinking: true, end: 'hang' }));
  await box(page).fill('How thick?');
  await box(page).press('Enter');
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'streaming');
  await expect(messages(page).nth(1)).toContainText('Thinking…');
  await assistant(page).getByRole('button', { name: 'Stop' }).click();
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'stopped');
  await expect(messages(page).nth(1)).not.toContainText('Thinking…');

  // The reasoning used the whole limit: no text, and the note says why.
  // The model in use is not known to think, so it says what to set.
  await page.evaluate(() => window.__acwMockCore?.scriptReply({ pieces: [], thinking: true, end: 'cut_off' }));
  await box(page).fill('Why?');
  await box(page).press('Enter');
  await expect(messages(page).nth(3)).toHaveAttribute('data-state', 'cut_off');
  await expect(messages(page).nth(3)).toContainText(
    "The model spent the reply's length limit on thinking and wrote no text.",
  );
  await expect(messages(page).nth(3)).toContainText('Set Thinking to Yes for this model');
  await expect(messages(page).nth(3)).not.toContainText('The reply reached its length limit.');
  expect(errors).toEqual([]);
});

test('without a model the box waits for one, and a new project starts a new conversation', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await box(page).fill('Hi');
  await box(page).press('Enter');
  await expect(messages(page)).toHaveCount(2);
  await page.evaluate(() => window.__acwMockCore?.connectModel(null));
  await expect(assistant(page).getByTestId('model-menu')).toHaveText('Choose a model');
  await expect(box(page)).toBeDisabled();
  await expect(assistant(page).getByRole('button', { name: 'Attach' })).toBeDisabled();
  await page.evaluate(() => window.__acwMockCore?.connectModel('Mock model'));
  await page.keyboard.press('Control+K');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('Write to the assistant');
  await page.keyboard.press('Enter');
  await expect(box(page)).toBeFocused();

  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/crashed'));
  await box(page).blur();
  await page.keyboard.press('Control+O');
  await expect(page.getByRole('dialog', { name: 'Restore unsaved edits?' })).toBeVisible();
  await expect(messages(page)).toHaveCount(0);
});
