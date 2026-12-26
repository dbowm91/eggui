// Settings → Tools → MCP servers state.
//
// The server is authoritative. Every write returns the whole list, so a
// quarantined or changed tool never lingers as "approved" in the page. Review
// descriptions are held separately: they are only fetched by an explicit
// review, and they are never persisted in the browser.

import {
  ApiRequestError,
  addMcpServer,
  approveMcpTool,
  deleteMcpServer,
  disableMcpTool,
  mcpList,
  patchMcpServer,
  reviewMcpServer,
  setMcpKillSwitch,
  type McpPayload,
  type McpReviewTool,
  type McpServerInput,
  type McpServerPatch,
  type McpServerSummary
} from './api';
import { toasts } from './toasts.svelte';

function messageOf(cause: unknown, fallback: string): string {
  if (cause instanceof ApiRequestError) return cause.message;
  if (cause instanceof Error && cause.message) return cause.message;
  return fallback;
}

export class McpServersState {
  servers = $state<McpServerSummary[]>([]);
  available = $state(false);
  enabled = $state(false);
  loading = $state(false);
  loaded = $state(false);
  error = $state('');
  /** `add`, `kill`, a server id, or `review:<id>`. One write at a time. */
  busy = $state('');
  /** The open server detail, if any. */
  selected = $state('');
  /** Review results keyed by server id; descriptions only ever live here. */
  reviews = $state<Record<string, McpReviewTool[]>>({});
  reviewError = $state('');

  async load(): Promise<void> {
    if (this.loading || this.busy) return;
    this.loading = true;
    this.error = '';
    try {
      this.apply(await mcpList());
      this.loaded = true;
    } catch (cause) {
      this.error = messageOf(cause, 'The MCP server list could not be loaded.');
    } finally {
      this.loading = false;
    }
  }

  async setKillSwitch(enabled: boolean): Promise<void> {
    if (this.busy) return;
    this.busy = 'kill';
    this.error = '';
    try {
      const result = await setMcpKillSwitch(enabled);
      this.enabled = result.enabled;
      // `load()` refuses to run while a write owns `busy`, so the
      // authoritative post-toggle list is applied directly. A list failure
      // must not undo the successful toggle; it is reported in the panel.
      try {
        this.apply(await mcpList());
        this.loaded = true;
      } catch (cause) {
        this.error = messageOf(cause, 'The MCP server list could not be loaded.');
      }
      toasts.success(enabled ? 'MCP tools are on.' : 'Every MCP tool is off and every server process was stopped.');
    } catch (cause) {
      this.error = messageOf(cause, 'The MCP kill switch could not be changed.');
      toasts.error(this.error);
    } finally {
      this.busy = '';
    }
  }

  async add(input: McpServerInput): Promise<boolean> {
    if (this.busy) return false;
    this.busy = 'add';
    this.error = '';
    try {
      this.apply(await addMcpServer(input));
      toasts.success(`${input.name} was added. Review its tools before the model can use them.`);
      return true;
    } catch (cause) {
      this.error = messageOf(cause, 'The MCP server could not be saved.');
      toasts.error(this.error);
      return false;
    } finally {
      this.busy = '';
    }
  }

  async update(id: string, patch: McpServerPatch): Promise<boolean> {
    if (this.busy) return false;
    this.busy = id;
    this.error = '';
    try {
      this.apply(await patchMcpServer(id, patch));
      toasts.success('The MCP server was updated.');
      return true;
    } catch (cause) {
      this.error = messageOf(cause, 'The MCP server could not be updated.');
      toasts.error(this.error);
      return false;
    } finally {
      this.busy = '';
    }
  }

  async toggle(server: McpServerSummary): Promise<void> {
    if (this.busy) return;
    await this.update(server.id, { enabled: !server.enabled });
  }

  async remove(id: string): Promise<void> {
    if (this.busy) return;
    this.busy = id;
    this.error = '';
    try {
      await deleteMcpServer(id);
      if (this.selected === id) this.selected = '';
      delete this.reviews[id];
      this.apply(await mcpList());
      toasts.success('The MCP server was removed and its tools are gone.');
    } catch (cause) {
      this.error = messageOf(cause, 'The MCP server could not be removed.');
      toasts.error(this.error);
    } finally {
      this.busy = '';
    }
  }

  async review(id: string): Promise<void> {
    if (this.busy) return;
    this.busy = `review:${id}`;
    this.error = '';
    this.reviewError = '';
    try {
      const review = await reviewMcpServer(id);
      this.reviews = { ...this.reviews, [id]: review.tools };
      this.selected = id;
      this.apply(await mcpList());
    } catch (cause) {
      this.reviewError = messageOf(
        cause,
        'The MCP server did not answer. Check the command or endpoint, then review again.'
      );
    } finally {
      this.busy = '';
    }
  }

  async approve(serverId: string, tool: McpReviewTool): Promise<void> {
    if (this.busy) return;
    this.busy = `tool:${tool.name}`;
    this.reviewError = '';
    try {
      await approveMcpTool(serverId, tool.name, tool.metadata_hash);
      toasts.success(`${tool.name} is approved. The next chat run can use it.`);
      await this.refreshReview(serverId);
    } catch (cause) {
      this.reviewError = messageOf(cause, 'The tool could not be approved.');
    } finally {
      this.busy = '';
    }
  }

  async disable(serverId: string, tool: McpReviewTool): Promise<void> {
    if (this.busy) return;
    this.busy = `tool:${tool.name}`;
    this.reviewError = '';
    try {
      await disableMcpTool(serverId, tool.name);
      toasts.success(`${tool.name} is disabled until you review it again.`);
      await this.refreshReview(serverId);
    } catch (cause) {
      this.reviewError = messageOf(cause, 'The tool could not be disabled.');
    } finally {
      this.busy = '';
    }
  }

  private async refreshReview(id: string): Promise<void> {
    const review = await reviewMcpServer(id);
    this.reviews = { ...this.reviews, [id]: review.tools };
    this.apply(await mcpList());
  }

  private apply(payload: McpPayload) {
    this.servers = payload.servers;
    this.available = payload.available;
    this.enabled = payload.enabled;
  }
}

export const mcpServersState = new McpServersState();
