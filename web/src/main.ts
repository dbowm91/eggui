import { mount } from 'svelte';
import '@fontsource-variable/inter/wght.css';
import '@fontsource-variable/jetbrains-mono/wght.css';
import './app.css';
import { applySidebarWidth, browserStorage, readSidebarWidth } from './lib/sidebar-preferences';
import App from './App.svelte';

// Apply the stored width before the first paint so the sidebar never flashes at
// the default width. Uses CSSOM, so no inline style attribute is authored.
applySidebarWidth(readSidebarWidth(browserStorage()));

mount(App, { target: document.getElementById('app')! });
