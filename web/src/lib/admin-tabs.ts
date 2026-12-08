export const adminTabs = [
  { id: 'users', label: 'Users' },
  { id: 'roles', label: 'Roles' },
  { id: 'sessions', label: 'Sessions' },
  { id: 'audit', label: 'Audit' },
  { id: 'server', label: 'Server' },
  { id: 'providers', label: 'Providers' }
] as const;

export type AdminTab = (typeof adminTabs)[number];
export type AdminTabId = AdminTab['id'];

export function adminTabFor(section: string | null): AdminTabId {
  return adminTabs.find(tab => tab.id === section)?.id ?? 'users';
}

/** Friendly labels for the server-owned permission catalogue. The permission keys are sent only as role values. */
export const adminPermissionOptions = [
  { value: 'server.read', label: 'Read server settings' },
  { value: 'server.manage', label: 'Manage server settings' },
  { value: 'accounts.read', label: 'Read users' },
  { value: 'accounts.write', label: 'Manage users' },
  { value: 'roles.read', label: 'Read roles' },
  { value: 'roles.write', label: 'Manage roles' },
  { value: 'sessions.read', label: 'Read sessions' },
  { value: 'sessions.revoke', label: 'Revoke sessions' },
  { value: 'audit.read', label: 'Read audit records' },
  { value: 'providers.global.read', label: 'Read global providers' },
  { value: 'providers.global.write', label: 'Manage global providers' },
  { value: 'providers.global.use', label: 'Use global providers' },
  { value: 'chat.use', label: 'Use chat' },
  { value: 'memory.use', label: 'Use memory' },
  { value: 'bots.use', label: 'Use bots' },
  { value: 'agents.use', label: 'Use agents' },
  { value: 'coding.use', label: 'Use coding' },
  { value: 'space.use', label: 'Use Space' },
  { value: 'library.use', label: 'Use library' },
  { value: 'schedules.use', label: 'Use schedules' },
  { value: 'mcp.use', label: 'Use MCP' },
  { value: 'tools.configure', label: 'Configure tools' }
] as const;
