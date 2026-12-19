import { mount } from 'svelte';
import './app.css';
import App from './App.svelte';
import { initMermaidObserver } from './lib/mermaid';

const app = mount(App, {
  target: document.getElementById('app')!
});

initMermaidObserver();

export default app;
