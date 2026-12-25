import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import type { AttachmentMeta, Message } from '../../api';
import * as api from '../../api';
import { app } from '../../app-state.svelte';
import DocumentViewer from './DocumentViewer.svelte';
import MessageBody from './MessageBody.svelte';
import MessageItem from './MessageItem.svelte';

afterEach(() => {
  cleanup();
  app.closeDocumentViewer();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function attachmentMeta(overrides: Partial<AttachmentMeta> = {}): AttachmentMeta {
  return {
    id: 'att_1',
    name: 'report.pdf',
    media_type: 'application/pdf',
    kind: 'pdf',
    bytes: 2048,
    sha256: 'a'.repeat(64),
    extraction: null,
    ...overrides
  };
}

function message(name: string, mediaType: string): Message {
  return {
    id: 'message_1',
    branch_id: 'branch_1',
    conversation_id: 'conversation_1',
    created_at_ms: 1,
    parent_id: null,
    role: 'user',
    content_json: JSON.stringify([{
      type: 'attachment',
      attachment_id: 'att_1',
      name,
      media_type: mediaType
    }])
  };
}

describe('DocumentViewer and attachment actions', () => {
  it('shows Open and Download for PDFs, but only Download for DOCX', () => {
    const pdf = render(MessageItem, { props: { message: message('report.pdf', 'application/pdf') } });
    const open = pdf.getByRole('button', { name: 'Open report.pdf' });
    const download = pdf.getByRole('link', { name: 'Download report.pdf' });
    expect(download.getAttribute('href')).toBe('/api/v1/attachments/att_1');
    expect(download.getAttribute('download')).toBe('report.pdf');
    expect(open.classList.contains('attachment-open')).toBe(true);
    expect(download.classList.contains('attachment-download')).toBe(true);
    cleanup();

    const docx = render(MessageItem, { props: { message: message('report.docx', 'application/octet-stream') } });
    expect(docx.queryByRole('button', { name: 'Open report.docx' })).toBeNull();
    expect(docx.getByRole('link', { name: 'Download report.docx' })).toBeTruthy();
  });

  it('shows the live Read aloud action on assistant messages and keeps Save as page', () => {
    const assistant = {
      ...message('response.txt', 'text/plain'),
      role: 'assistant',
      content_json: JSON.stringify([{ type: 'text', text: 'A response.' }])
    } as Message;
    const view = render(MessageItem, { props: { message: assistant } });

    expect(view.getByRole('button', { name: 'Read aloud' })).toBeTruthy();
    expect(view.queryByRole('button', { name: /coming soon/i })).toBeNull();
    expect(view.getByRole('button', { name: 'Save as page' })).toBeTruthy();
  });

  it('opens a PDF at the citation page in the native frame', async () => {
    vi.spyOn(api, 'attachmentMeta').mockResolvedValue(attachmentMeta());
    render(DocumentViewer);
    app.openDocumentViewer({ attachmentId: 'att_1', name: 'report.pdf', page: 3 });

    await screen.findByRole('dialog');
    await waitFor(() => expect(document.querySelector('iframe[title="report.pdf"]')).not.toBeNull());
    expect(document.querySelector('iframe[title="report.pdf"]')?.getAttribute('src'))
      .toBe('/api/v1/attachments/att_1/view#page=3');
    expect(screen.getByText(/If the preview does not load/)).toBeTruthy();
    expect(screen.getByRole('link', { name: 'Download report.pdf' }).getAttribute('download')).toBe('report.pdf');
  });

  it('fetches Markdown once and renders it through the sanitized document pipeline', async () => {
    vi.spyOn(api, 'attachmentMeta').mockResolvedValue(attachmentMeta({
      kind: 'text',
      name: 'notes.md',
      media_type: 'text/plain'
    }));
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      status: 200,
      text: async () => [
        '# Notes',
        '![relative](../image.png)',
        '[unsafe](javascript:alert(1))',
        '<script>alert(1)</script>',
        '<img src=x onerror=alert(1)>'
      ].join('\n\n')
    });
    vi.stubGlobal('fetch', fetchMock);
    const { container } = render(DocumentViewer);
    app.openDocumentViewer({ attachmentId: 'att_1', name: 'notes.md', page: null });

    await waitFor(() => expect(container.querySelector('.document-viewer-markdown h1')?.textContent).toBe('Notes'));
    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/attachments/att_1/view');
    expect(fetchMock.mock.calls[0][1]).toHaveProperty('signal');
    expect(container.querySelector('.document-viewer-markdown script')).toBeNull();
    expect(container.querySelector('.document-viewer-markdown [onerror]')).toBeNull();
    expect(container.querySelector('.document-viewer-markdown img')?.hasAttribute('src')).toBe(false);
    expect(container.querySelector('.document-viewer-markdown a[href^="javascript:"]')).toBeNull();
    expect(screen.getByRole('link', { name: 'Download notes.md' })).toBeTruthy();
  });

  it.each([
    [415, 'This file can be downloaded but not previewed.'],
    [413, 'This file is too large to preview.']
  ])('shows the typed %i view state and retains Download', async (status, messageText) => {
    vi.spyOn(api, 'attachmentMeta').mockResolvedValue(attachmentMeta({
      kind: 'text',
      name: 'notes.md',
      media_type: 'text/plain'
    }));
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue({ ok: false, status, text: async () => '' }));
    render(DocumentViewer);
    app.openDocumentViewer({ attachmentId: 'att_1', name: 'notes.md', page: null });

    expect(await screen.findByText(messageText)).toBeTruthy();
    expect(screen.getByRole('link', { name: 'Download notes.md' }).getAttribute('href'))
      .toBe('/api/v1/attachments/att_1');
  });

  it('closes with Escape and restores focus to the Open trigger', async () => {
    vi.spyOn(api, 'attachmentMeta').mockResolvedValue(attachmentMeta());
    render(DocumentViewer);
    const messageView = render(MessageItem, { props: { message: message('report.pdf', 'application/pdf') } });
    const trigger = messageView.getByRole('button', { name: 'Open report.pdf' });
    trigger.focus();
    fireEvent.click(trigger);
    await screen.findByRole('dialog');

    fireEvent.keyDown(document, { key: 'Escape', code: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    await waitFor(() => expect(document.activeElement).toBe(trigger));
  });

  it('does not intercept modified citation clicks, but opens on a plain page click', async () => {
    vi.spyOn(api, 'attachmentMeta').mockResolvedValue(attachmentMeta());
    render(DocumentViewer);
    const body = render(MessageBody, {
      props: {
        source: 'citation',
        renderText: () => '<a href="/api/v1/attachments/att_1#page=3">[A1 p.3]</a>'
      }
    });
    const link = body.container.querySelector('.markdown a')!;
    body.container.remove();
    const modified = new MouseEvent('click', { bubbles: true, cancelable: true, button: 0, ctrlKey: true });
    link.dispatchEvent(modified);
    expect(modified.defaultPrevented).toBe(false);
    expect(app.documentViewer).toBeNull();

    const plain = new MouseEvent('click', { bubbles: true, cancelable: true, button: 0 });
    link.dispatchEvent(plain);
    expect(plain.defaultPrevented).toBe(true);
    expect(app.documentViewer).toEqual({ attachmentId: 'att_1', name: 'att_1', page: 3 });
    await screen.findByRole('dialog');
    await waitFor(() => expect(document.querySelector('iframe[title="att_1"]')?.getAttribute('src'))
      .toBe('/api/v1/attachments/att_1/view#page=3'));
  });
});
