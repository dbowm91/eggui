import { describe, expect, it } from 'vitest';
import { ApiRequestError } from './api';
import {
  codingArtifactsFromContent,
  codingArtifactAttachmentUrl,
  codingArtifactCanPreview,
  codingArtifactContinuePrompt,
  codingArtifactDownloadUrl,
  codingArtifactIsImage,
  codingArtifactKindLabel,
  codingArtifactLibraryHref,
  codingArtifactMaxPerMessage,
  codingArtifactSizeLabel,
  normalizePreviewOrigin,
  parseCodingArtifactPart,
  parsePreviewGrant,
  previewFailureIsSourceUnavailable,
  previewGrantIsExpired,
  resolvePreviewUrl
} from './coding-artifacts';

function part(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    type: 'coding_artifact',
    artifact_id: 'art_1',
    attachment_id: 'att_1',
    library_asset_id: 'lib_1',
    workspace_id: 'ws_1',
    workspace_title: 'Pizza game',
    title: 'Pizza Flappy Bird',
    kind: 'html',
    bytes: 12_345,
    entrypoint: true,
    previewable: true,
    ...overrides
  };
}

describe('parseCodingArtifactPart', () => {
  it('parses a complete part', () => {
    expect(parseCodingArtifactPart(part())).toEqual({
      type: 'coding_artifact',
      artifact_id: 'art_1',
      attachment_id: 'att_1',
      library_asset_id: 'lib_1',
      workspace_id: 'ws_1',
      workspace_title: 'Pizza game',
      title: 'Pizza Flappy Bird',
      kind: 'html',
      bytes: 12_345,
      entrypoint: true,
      previewable: true
    });
  });

  it('keeps null links as null so the card can show degraded states', () => {
    const parsed = parseCodingArtifactPart(part({ library_asset_id: null, workspace_id: null }));
    expect(parsed?.library_asset_id).toBeNull();
    expect(parsed?.workspace_id).toBeNull();
  });

  it('degrades an unknown kind to a download-only file', () => {
    expect(parseCodingArtifactPart(part({ kind: 'binary-elf' }))?.kind).toBe('file');
    expect(parseCodingArtifactPart(part({ kind: '' }))?.kind).toBe('file');
  });

  it('drops parts that cannot be downloaded or titled', () => {
    expect(parseCodingArtifactPart(part({ artifact_id: '  ' }))).toBeNull();
    expect(parseCodingArtifactPart(part({ attachment_id: '' }))).toBeNull();
    expect(parseCodingArtifactPart(part({ title: '   ' }))).toBeNull();
    expect(parseCodingArtifactPart(part({ type: 'coding_result' }))).toBeNull();
    expect(parseCodingArtifactPart(null)).toBeNull();
    expect(parseCodingArtifactPart([])).toBeNull();
  });

  it('bounds the title, workspace title and byte count', () => {
    const parsed = parseCodingArtifactPart(part({
      title: 'x'.repeat(400),
      workspace_title: 'y'.repeat(400),
      bytes: -4
    }));
    expect(Array.from(parsed?.title ?? '')).toHaveLength(120);
    expect(Array.from(parsed?.workspace_title ?? '')).toHaveLength(200);
    expect(parsed?.bytes).toBe(0);
  });

  it('defaults previewability only for HTML when the field is absent', () => {
    const html = part();
    delete html.previewable;
    expect(parseCodingArtifactPart(html)?.previewable).toBe(true);
    const pdf = part({ kind: 'pdf' });
    delete pdf.previewable;
    expect(parseCodingArtifactPart(pdf)?.previewable).toBe(false);
  });
});

describe('codingArtifactsFromContent', () => {
  it('reads every distinct artifact and ignores other parts', () => {
    const content = JSON.stringify([
      { type: 'text', text: 'done' },
      part(),
      part({ artifact_id: 'art_2', title: 'Screenshot', kind: 'image' }),
      part()
    ]);
    const artifacts = codingArtifactsFromContent(content);
    expect(artifacts.map(artifact => artifact.artifact_id)).toEqual(['art_1', 'art_2']);
  });

  it('caps the number of rendered artifacts', () => {
    const content = JSON.stringify(
      Array.from({ length: 40 }, (_, index) => part({ artifact_id: `art_${index}` }))
    );
    expect(codingArtifactsFromContent(content)).toHaveLength(codingArtifactMaxPerMessage);
  });

  it('tolerates invalid JSON and non-array payloads', () => {
    expect(codingArtifactsFromContent('not json')).toEqual([]);
    expect(codingArtifactsFromContent('{"type":"coding_artifact"}')).toEqual([]);
    expect(codingArtifactsFromContent('[]')).toEqual([]);
  });
});

describe('artifact presentation helpers', () => {
  it('labels kinds and sizes', () => {
    expect(codingArtifactKindLabel('html')).toBe('HTML page');
    expect(codingArtifactKindLabel('image')).toBe('Image');
    expect(codingArtifactKindLabel('pdf')).toBe('PDF');
    expect(codingArtifactKindLabel('archive')).toBe('Archive');
    expect(codingArtifactKindLabel('file')).toBe('File');
    expect(codingArtifactSizeLabel(12_345)).toBe('12 KiB');
  });

  it('only previews HTML and renders only images inline', () => {
    const html = parseCodingArtifactPart(part())!;
    const pdf = parseCodingArtifactPart(part({ kind: 'pdf', previewable: false }))!;
    const image = parseCodingArtifactPart(part({ kind: 'image', previewable: false }))!;
    expect(codingArtifactCanPreview(html)).toBe(true);
    expect(codingArtifactCanPreview(pdf)).toBe(false);
    expect(codingArtifactCanPreview({ ...html, previewable: false })).toBe(false);
    expect(codingArtifactIsImage(image)).toBe(true);
    expect(codingArtifactIsImage(pdf)).toBe(false);
  });

  it('encodes the attachment and Library links', () => {
    expect(codingArtifactDownloadUrl('att 1')).toBe('/api/v1/attachments/att%201');
    expect(codingArtifactAttachmentUrl(parseCodingArtifactPart(part({ attachment_id: 'a/b' }))!))
      .toBe('/api/v1/attachments/a%2Fb');
    expect(codingArtifactLibraryHref('lib 1')).toBe('#/library?asset=lib%201');
  });

  it('builds the continue-editing prefill without finishing the sentence', () => {
    expect(codingArtifactContinuePrompt('Pizza Flappy Bird'))
      .toBe('Continue editing Pizza Flappy Bird in its workspace: ');
  });
});

describe('preview origin and grant safety', () => {
  it('accepts only a loopback HTTP(S) origin', () => {
    expect(normalizePreviewOrigin('http://127.0.0.1:4175')).toBe('http://127.0.0.1:4175');
    expect(normalizePreviewOrigin('http://localhost:4175/preview/x')).toBe('http://localhost:4175');
    expect(normalizePreviewOrigin('https://127.0.0.1:4175')).toBe('https://127.0.0.1:4175');
    expect(normalizePreviewOrigin('http://example.test:4175')).toBe('');
    expect(normalizePreviewOrigin('http://user:pass@127.0.0.1:4175')).toBe('');
    expect(normalizePreviewOrigin('javascript:alert(1)')).toBe('');
    expect(normalizePreviewOrigin('  ')).toBe('');
    expect(normalizePreviewOrigin(undefined)).toBe('');
  });

  it('builds the absolute preview URL from the relative grant', () => {
    expect(resolvePreviewUrl('/preview/tok/', 'http://127.0.0.1:4175'))
      .toBe('http://127.0.0.1:4175/preview/tok/');
    expect(resolvePreviewUrl('/preview/tok/', '')).toBe('');
    expect(resolvePreviewUrl('//evil.test/preview/tok', 'http://127.0.0.1:4175')).toBe('');
    expect(resolvePreviewUrl('javascript:alert(1)', 'http://127.0.0.1:4175')).toBe('');
    expect(resolvePreviewUrl('http://127.0.0.1:4175/preview/tok/', 'http://127.0.0.1:4175'))
      .toBe('http://127.0.0.1:4175/preview/tok/');
    expect(resolvePreviewUrl('http://127.0.0.1:9999/preview/tok/', 'http://127.0.0.1:4175'))
      .toBe('');
  });

  it('validates the preview grant', () => {
    expect(parsePreviewGrant({ url: '/preview/tok/', origin: 'http://127.0.0.1:4175', expires_at_ms: 10 }))
      .toEqual({ url: '/preview/tok/', origin: 'http://127.0.0.1:4175', expires_at_ms: 10 });
    expect(parsePreviewGrant({ url: '/preview/tok/', origin: 'https://example.test', expires_at_ms: 10 }))
      .toEqual({ url: '/preview/tok/', origin: '', expires_at_ms: 10 });
    expect(parsePreviewGrant({ url: '/preview/tok/', expires_at_ms: 10 }))
      .toEqual({ url: '/preview/tok/', origin: '', expires_at_ms: 10 });
    expect(parsePreviewGrant({ url: '', expires_at_ms: 10 })).toBeNull();
    expect(parsePreviewGrant({ url: '/preview/tok/' })).toBeNull();
    expect(parsePreviewGrant({ url: '/preview/tok/', expires_at_ms: 0 })).toBeNull();
    expect(parsePreviewGrant(null)).toBeNull();
  });

  it('detects an expired grant', () => {
    const grant = { url: '/preview/tok/', origin: 'http://127.0.0.1:4175', expires_at_ms: 1_000 };
    expect(previewGrantIsExpired(grant, 999)).toBe(false);
    expect(previewGrantIsExpired(grant, 1_000)).toBe(true);
  });

  it('treats only explicit source failures as degraded', () => {
    expect(previewFailureIsSourceUnavailable(new ApiRequestError(410, 'gone', 'gone'))).toBe(true);
    expect(previewFailureIsSourceUnavailable(new ApiRequestError(404, 'workspace_deleted', 'gone'))).toBe(true);
    expect(previewFailureIsSourceUnavailable(new ApiRequestError(404, 'not_found', 'missing'))).toBe(false);
    expect(previewFailureIsSourceUnavailable(new Error('boom'))).toBe(false);
    expect(previewFailureIsSourceUnavailable(null)).toBe(false);
  });
});
