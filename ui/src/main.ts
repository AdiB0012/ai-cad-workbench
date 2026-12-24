import { mount } from 'svelte';
import App from './App.svelte';
import './app.css';
import { core, noteProblem } from './lib/core';
import { noteErrorsOf } from './lib/problem-notes';

// Before anything else can go wrong (NF-16).
noteErrorsOf(window, console, noteProblem);

const target = document.getElementById('app');
if (!target) {
  throw new Error('index.html has no #app element');
}
mount(App, { target });

// NF-06: tell the core once the first frame is painted and takes input. Two
// animation frames: the first is scheduled before paint, the second after.
// If the call fails, the core never hears it: a smoke run then ends with
// exit 4 after its timeout, and this line in the webview console says why.
requestAnimationFrame(() => {
  requestAnimationFrame(() => {
    core.invoke('ui_ready').catch((err: unknown) => console.error('ui_ready failed:', err));
  });
});
