import { chromium } from '@playwright/test';
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

mkdirSync('shots', { recursive: true });
const FILE = join(process.env.APPDATA, 'org.aicadworkbench.desktop', 'settings.json');
const wait = (ms) => new Promise((done) => setTimeout(done, ms));
const win = (pid, ...args) => JSON.parse(execFileSync('python', ['win.py', String(pid), ...args.map(String)], { encoding: 'utf8' }));
const settings = () => (existsSync(FILE) ? JSON.parse(readFileSync(FILE, 'utf8')) : null);
const kept = () => { const s = settings(); return JSON.stringify({ window: s?.window, panel: s?.panel }); };
const shot = (name) => {
  execFileSync('powershell', ['-Command', `Add-Type -AssemblyName System.Windows.Forms,System.Drawing; $b=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $i=New-Object System.Drawing.Bitmap $b.Width,$b.Height; [System.Drawing.Graphics]::FromImage($i).CopyFromScreen(0,0,0,0,$i.Size); $i.Save("$PWD\\shots\\${name}.png")`]);
};
// The picture in the log, since the artifact's host is not reachable for everyone.
const inline = (name) => {
  const jpg = execFileSync('powershell', ['-Command', `Add-Type -AssemblyName System.Drawing; $a=[System.Drawing.Image]::FromFile("$PWD\\shots\\${name}.png"); $b=New-Object System.Drawing.Bitmap $a,1280,([int](1280*$a.Height/$a.Width)); $m=New-Object System.IO.MemoryStream; $b.Save($m,[System.Drawing.Imaging.ImageFormat]::Jpeg); [Convert]::ToBase64String($m.ToArray())`], { encoding: 'utf8', maxBuffer: 1e8 }).trim();
  console.log(`JPEG ${name} ${jpg}`);
};
async function start(exe) {
  const app = spawn(exe, [], { env: process.env, stdio: 'inherit' });
  app.ended = new Promise((done) => app.on('exit', done));
  for (let i = 0; i < 60 && !win(app.pid, 'state'); i++) await wait(500);
  let browser;
  for (let i = 0; i < 40 && !browser; i++) {
    try { browser = await chromium.connectOverCDP('http://127.0.0.1:9222'); } catch (e) { if (i === 39) console.log(String(e).slice(0, 600)); await wait(500); }
  }
  if (!browser) {
    console.log(execFileSync('powershell', ['-Command', "Get-CimInstance Win32_Process -Filter \"name='msedgewebview2.exe'\" | Select-Object -ExpandProperty CommandLine"], { encoding: 'utf8' }).slice(0, 4000));
    shot('no-browser'); inline('no-browser');
    app.kill();
    throw new Error('the page cannot be reached');
  }
  // The port may answer before the page is there.
  let page;
  for (let i = 0; i < 60 && !page; i++) {
    page = browser.contexts().flatMap((c) => c.pages())[0];
    if (!page) await wait(250);
  }
  await page.getByRole('contentinfo').waitFor();
  await wait(2500);
  return { app, browser, page };
}
async function close({ app, browser }) {
  win(app.pid, 'close');
  const code = await Promise.race([app.ended, wait(20000).then(() => 'still runs')]);
  await browser.close().catch(() => {});
  console.log('  closed, exit', code, kept());
}
const width = (page) => page.getByRole('separator', { name: /assistant/i }).getAttribute('aria-valuenow');
const say = (what, value) => console.log(what, typeof value === 'string' ? value : JSON.stringify(value));

const KEYS = [['F5', '0x74'], ['Ctrl+R', 'ctrl', '0x52'], ['Ctrl+Shift+R', 'ctrl', 'shift', '0x52'], ['Shift+F5', 'shift', '0x74'], ['F12', '0x7B'], ['Ctrl+Shift+I', 'ctrl', 'shift', '0x49'], ['Ctrl+P', 'ctrl', '0x50'], ['Ctrl+F', 'ctrl', '0x46'], ['F3', '0x72'], ['F7', '0x76'], ['Ctrl+J', 'ctrl', '0x4A'], ['F11', '0x7A'], ['Ctrl+W', 'ctrl', '0x57'], ['Alt+Left', 'alt', '0x25'], ['Ctrl+Plus', 'ctrl', '0xBB']];

async function keys(exe, name, list) {
  say(`\n== ${name}: keys`, '');
  let run = await start(exe);
  // The guide covers the header's middle; its close button takes the focus into the page.
  const guide = run.page.getByRole('button', { name: /close/i }).first();
  if (await guide.count()) await guide.click().catch(() => {});
  const at = win(run.app.pid, 'state');
  say('state', at);
  win(run.app.pid, 'click', at.rect[0] + 500, at.rect[3] - 15, 'left');
  await wait(300);
  say('front', win(run.app.pid, 'state').front);
  await run.page.evaluate(() => {
    window.pressed = [];
    window.addEventListener('keydown', (e) => window.pressed.push(e.key), true);
  });
  const before = win(run.app.pid, 'windows').length;
  for (const [key, ...codes] of list) {
    await run.page.evaluate(() => (window.mark = 'here'));
    const inner = await run.page.evaluate(() => [innerWidth, innerHeight, devicePixelRatio]);
    win(run.app.pid, 'keys', ...codes);
    await wait(1500);
    const state = win(run.app.pid, 'state');
    const mark = await run.page.evaluate(() => window.mark).catch((e) => String(e));
    const now = await run.page.evaluate(() => [innerWidth, innerHeight, devicePixelRatio]);
    say(key.padEnd(14), { reloaded: mark !== 'here', pressed: await run.page.evaluate(() => window.pressed?.at(-1) ?? null), sameSize: String(inner) === String(now), windows: win(run.app.pid, 'windows').length - before, open: !!state });
    shot(`${name}-${key.replaceAll('+', '-')}`);
    if (mark !== 'here') await wait(1500);
  }
  if (name === 'off') {
    await run.page.evaluate(() => (window.mark = 'here'));
    win(run.app.pid, 'click', at.rect[0] + 250, at.rect[1] + 60, 'right');
    await wait(1000);
    shot('off-right-click'); inline('off-right-click');
    say('right-click windows', win(run.app.pid, 'windows').filter((x) => x[0]));
  } else {
    shot('on-end');
  }
  await close(run);
}

say('screen before', kept());
await keys('../app-keys-off.exe', 'off', KEYS);
await keys('../app-keys-on.exe', 'on', KEYS.slice(0, 2));

const exe = '../app-keys-off.exe';
say('\n== moved, a wide assistant, maximized, started again', '');
let run = await start(exe);
win(run.app.pid, 'move', 60, 40, 1500, 900);
await wait(300);
const grip = await run.page.getByRole('separator', { name: /assistant/i }).boundingBox();
await run.page.mouse.move(grip.x + 4, grip.y + 200);
await run.page.mouse.down();
await run.page.mouse.move(grip.x - 96, grip.y + 200, { steps: 10 });
await run.page.mouse.up();
await wait(2500);
const moved = win(run.app.pid, 'state');
say('moved', moved); say('assistant', await width(run.page)); say('kept', kept());
win(run.app.pid, 'show', 'max');
await wait(2500);
say('maximized', win(run.app.pid, 'state')); say('kept', kept());
shot('before-close'); inline('before-close');
await close(run);
run = await start(exe);
const again = win(run.app.pid, 'state');
say('again', again); say('assistant', await width(run.page)); say('kept', kept());
shot('after-start'); inline('after-start');
win(run.app.pid, 'show', 'restore');
await wait(2500);
const small = win(run.app.pid, 'state');
say('smaller', small); say('SAME PLACE', String(small.rect) === String(moved.rect)); say('kept', kept());
say('\n== closed while minimized', '');
win(run.app.pid, 'show', 'min');
await wait(2000);
await close(run);
run = await start(exe);
const back = win(run.app.pid, 'state');
say('again', back); say('SAME PLACE', String(back.rect) === String(moved.rect));
shot('after-minimized');
say('\n== killed 2 s after a move', '');
win(run.app.pid, 'move', 200, 90, 1400, 850);
await wait(2500);
const last = win(run.app.pid, 'state');
await run.browser.close().catch(() => {});
run.app.kill(); await run.app.ended; await wait(2000);
run = await start(exe);
say('SAME PLACE', String(win(run.app.pid, 'state').rect) === String(last.rect));
await close(run);
for (const [what, place] of [
  ['a screen that is gone', { x: -3000, y: 100, width: 1500, height: 860, maximized: false }],
  ['a screen that is gone, maximized', { x: -3000, y: 100, width: 1300, height: 800, maximized: true }],
  ['a larger screen', { x: 50, y: 50, width: 2500, height: 1300, maximized: false }],
]) {
  say(`\n== ${what}`, '');
  const s = settings(); s.window = place; writeFileSync(FILE, JSON.stringify(s));
  run = await start(exe);
  say('opens', win(run.app.pid, 'state'));
  shot(what.replaceAll(/[ ,]+/g, '-')); inline(what.replaceAll(/[ ,]+/g, '-'));
  await close(run);
}
process.exit(0);
