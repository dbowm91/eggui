import { afterEach, describe, expect, it, vi } from 'vitest';
import { tick } from 'svelte';
import { cleanup, fireEvent, render } from '@testing-library/svelte';
import { settingsTabFor, settingsTabs } from '../../settings-tabs';
import SettingsTabs from './SettingsTabs.svelte';

afterEach(() => cleanup());

describe('settings tab mapping', () => {
  it('defaults missing and unknown sections to General', () => {
    expect(settingsTabFor(null)).toBe('general');
    expect(settingsTabFor('unknown')).toBe('general');
  });

  it('round-trips all seven tab ids and preserves display order', () => {
    expect(settingsTabs.map(tab => tab.id)).toEqual([
      'general', 'search', 'tools', 'memory', 'bots', 'coding', 'data'
    ]);
    expect(settingsTabs.map(tab => tab.label)).toEqual([
      'General', 'Search & research', 'Tools & extensions', 'Memory', 'Bots', 'Coding', 'Data & schedule'
    ]);
    for (const tab of settingsTabs) expect(settingsTabFor(tab.id)).toBe(tab.id);
  });
});

describe('SettingsTabs', () => {
  it('renders seven tabs with a single selection and roving tabindex', () => {
    const { getAllByRole, getByRole } = render(SettingsTabs, {
      props: { tabs: settingsTabs, active: 'general', onselect: vi.fn() }
    });
    const tabs = getAllByRole('tab');
    expect(tabs).toHaveLength(7);
    expect(tabs.filter(tab => tab.getAttribute('aria-selected') === 'true')).toHaveLength(1);
    expect(tabs.filter(tab => tab.getAttribute('tabindex') === '0')).toHaveLength(1);
    expect(getByRole('tab', { name: 'General' }).getAttribute('aria-controls')).toBe('settings-panel');
  });

  it('activates arrow, Home, End, and click targets once with focus following', async () => {
    const onselect = vi.fn();
    const { getByRole } = render(SettingsTabs, {
      props: { tabs: settingsTabs, active: 'general', onselect }
    });
    const tab = (name: string) => getByRole('tab', { name });

    await fireEvent.keyDown(tab('General'), { key: 'ArrowRight' });
    expect(onselect).toHaveBeenLastCalledWith('search');
    expect(document.activeElement).toBe(tab('Search & research'));

    await fireEvent.keyDown(tab('General'), { key: 'ArrowLeft' });
    expect(onselect).toHaveBeenLastCalledWith('data');
    expect(document.activeElement).toBe(tab('Data & schedule'));

    await fireEvent.keyDown(tab('Coding'), { key: 'Home' });
    expect(onselect).toHaveBeenLastCalledWith('general');
    expect(document.activeElement).toBe(tab('General'));

    await fireEvent.keyDown(tab('Search & research'), { key: 'End' });
    expect(onselect).toHaveBeenLastCalledWith('data');
    expect(document.activeElement).toBe(tab('Data & schedule'));

    await fireEvent.click(tab('Memory'));
    expect(onselect).toHaveBeenCalledTimes(5);
    expect(onselect).toHaveBeenLastCalledWith('memory');
  });
});


describe('SettingsTabs narrow-viewport scroll (Chat M019)', () => {
  // The strip is 766 pixels wide in a 358-pixel window, so the selected tab
  // can sit outside the viewport on a deep link. The component brings the
  // selected tab into the strip's visible range, and never moves the page.
  it('scrolls the selected tab into view without moving the page', async () => {
    const scrolled: Array<{ id: string; block: string; inline: string }> = [];
    const original = Element.prototype.scrollIntoView;
    Element.prototype.scrollIntoView = function (this: Element, options?: ScrollIntoViewOptions) {
      scrolled.push({
        id: this.id,
        block: String(options?.block),
        inline: String(options?.inline)
      });
    };

    try {
      const { getByRole, rerender } = render(SettingsTabs, {
        props: { tabs: settingsTabs, active: 'general', onselect: vi.fn() }
      });

      await tick();
      const first = scrolled.filter(entry => entry.id === 'settings-tab-general');
      expect(first.length).toBeGreaterThan(0);
      expect(first[first.length - 1].block).toBe('nearest');
      expect(first[first.length - 1].inline).toBe('nearest');

      scrolled.length = 0;
      await rerender({ tabs: settingsTabs, active: 'coding', onselect: vi.fn() });
      await tick();

      const coding = scrolled.filter(entry => entry.id === 'settings-tab-coding');
      expect(coding.length).toBeGreaterThan(0);
      expect(coding[coding.length - 1].block).toBe('nearest');
      expect(coding[coding.length - 1].inline).toBe('nearest');
      // The tab that is not selected is never the one scrolled.
      expect(scrolled.some(entry => entry.id === 'settings-tab-general')).toBe(false);
      expect(getByRole('tab', { name: 'Coding' }).getAttribute('aria-selected')).toBe('true');
    } finally {
      Element.prototype.scrollIntoView = original;
    }
  });
});
