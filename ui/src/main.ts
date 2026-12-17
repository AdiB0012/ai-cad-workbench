import { mount } from 'svelte';
import App from './App.svelte';
import './app.css';
import { core } from './lib/core';

const target = document.getElementById('app');
if (!target) {
  throw new Error('index.html has no #app element');
}
mount(App, { target });

// NF-06: tell the core once the first frame is painted and takes input. Two
// animation frames: the first is scheduled before paint, the second after.
requestAnimationFrame(() => {
  requestAnimationFrame(() => {
    void core.invoke('ui_ready');
  });
});
