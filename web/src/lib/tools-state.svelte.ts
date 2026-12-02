// Tools M001: Settings → Tools state. Loading, an optimistic toggle with
// rollback, and a reset. The server is authoritative: every response replaces
// the row, so `effective` and the summary are never guessed for long.

import {
  ApiRequestError,
  resetTools,
  toolsList,
  updateTool,
  type ToolList,
  type ToolRow,
  type ToolSurfaceBudget
} from './api';
import { toasts } from './toasts.svelte';

function messageOf(cause: unknown, fallback: string): string {
  if (cause instanceof ApiRequestError) return cause.message;
  if (cause instanceof Error && cause.message) return cause.message;
  return fallback;
}

export class ToolsState {
  tools = $state<ToolRow[]>([]);
  effective = $state(0);
  overrides = $state(0);
  mcpAvailable = $state(false);
  /** Tools M005: the measured size of a new chat's definitions, and the goal. */
  surface = $state<ToolSurfaceBudget | null>(null);
  loading = $state(false);
  loaded = $state(false);
  error = $state('');
  /** The id being written, or `reset`. One write at a time keeps the list sane. */
  busy = $state('');

  async load(): Promise<void> {
    if (this.loading || this.busy) return;
    this.loading = true;
    this.error = '';
    try {
      this.apply(await toolsList());
      this.loaded = true;
    } catch (cause) {
      this.error = messageOf(cause, 'The tool list could not be loaded.');
    } finally {
      this.loading = false;
    }
  }

  async toggle(tool: ToolRow, enabled: boolean): Promise<void> {
    if (this.busy || !tool.available) return;
    const previous = this.tools;
    // Optimistic: the switch moves now; `effective` waits for the server
    // because a hard rule may still keep the tool out of a new chat.
    this.tools = this.tools.map(row => (row.id === tool.id ? { ...row, enabled } : row));
    this.busy = tool.id;
    this.error = '';
    try {
      const updated = await updateTool(tool.id, enabled);
      this.tools = this.tools.map(row => (row.id === updated.id ? updated : row));
      this.recount();
      toasts.success(enabled ? `${tool.name} is on for the next run.` : `${tool.name} is off.`);
    } catch (cause) {
      this.tools = previous;
      this.recount();
      this.error = messageOf(cause, 'The tool setting could not be saved.');
      toasts.error(this.error);
    } finally {
      this.busy = '';
    }
  }

  async reset(): Promise<void> {
    if (this.busy) return;
    this.busy = 'reset';
    this.error = '';
    try {
      this.apply(await resetTools());
      toasts.success('Tool settings reset to defaults.');
    } catch (cause) {
      this.error = messageOf(cause, 'The tool settings could not be reset.');
      toasts.error(this.error);
    } finally {
      this.busy = '';
    }
  }

  private apply(list: ToolList) {
    this.tools = list.tools;
    this.effective = list.effective;
    this.overrides = list.overrides;
    this.mcpAvailable = list.mcp?.available ?? false;
    this.surface = list.surface;
    this.recount();
  }

  private recount() {
    this.effective = this.tools.filter(tool => tool.effective).length;
    this.overrides = this.tools.filter(tool => tool.enabled !== tool.default_enabled).length;
  }
}

export const toolsState = new ToolsState();
