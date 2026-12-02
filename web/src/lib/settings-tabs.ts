export const settingsTabs = [
  { id: 'general', label: 'General' },
  { id: 'search', label: 'Search & research' },
  { id: 'tools', label: 'Tools & extensions' },
  { id: 'memory', label: 'Memory' },
  { id: 'bots', label: 'Bots' },
  { id: 'coding', label: 'Coding' },
  { id: 'data', label: 'Data & schedule' }
] as const;

export type SettingsTab = (typeof settingsTabs)[number];
export type SettingsTabId = SettingsTab['id'];

export function settingsTabFor(section: string | null): SettingsTabId {
  return settingsTabs.find(tab => tab.id === section)?.id ?? 'general';
}
