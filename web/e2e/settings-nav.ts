import { expect, type Page } from '@playwright/test';
import { settingsTabs, type SettingsTabId } from '../src/lib/settings-tabs';

export async function gotoSettings(page: Page, tab: SettingsTabId): Promise<void> {
  await page.goto(tab === 'general' ? '/#/settings' : '/#/settings/' + tab);
  await expect(page.getByRole('tabpanel')).toHaveCount(1);
  await expect(page.locator('[role="tab"][data-tab="' + tab + '"]')).toHaveAttribute('aria-selected', 'true');
  const definition = settingsTabs.find(candidate => candidate.id === tab);
  if (!definition) throw new Error('Unknown settings tab: ' + tab);
}

export async function countSettingsRows(page: Page): Promise<number> {
  return page.getByRole('tabpanel').locator('.settings-row').count();
}
