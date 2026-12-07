import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, render } from '@testing-library/svelte';
import ResearchPaperCard from './ResearchPaperCard.svelte';
import type { ResearchPaper } from '../../api';

afterEach(() => cleanup());

function paper(overrides: Partial<ResearchPaper> = {}): ResearchPaper {
  return {
    attachment_id: 'pdf-1',
    name: 'fixture-report.pdf',
    media_type: 'application/pdf',
    bytes: 2048,
    title: 'Fixture Report',
    cited_sources: 2,
    source_count: 4,
    verification: 'verified',
    audit: {
      claims_checked: 2,
      claims_flagged: 0,
      unknown_citations: 0,
      uncited_paragraphs: 0,
      numeric_mismatches: 0,
      passed: true,
      issues: []
    },
    exports: [
      {
        format: 'pdf',
        attachment_id: 'pdf-1',
        name: 'fixture-report.pdf',
        media_type: 'application/pdf',
        bytes: 2048
      },
      {
        format: 'markdown',
        attachment_id: 'md-1',
        name: 'fixture-report.md',
        media_type: 'text/plain',
        bytes: 512
      }
    ],
    ...overrides
  };
}

describe('ResearchPaperCard', () => {
  it('offers a distinct download action for every export format', () => {
    const { container, getByRole } = render(ResearchPaperCard, { props: { paper: paper() } });

    expect(getByRole('region', { name: 'Research report' })).toBeTruthy();
    const links = Array.from(container.querySelectorAll<HTMLAnchorElement>('a[data-format]'));
    expect(links.map(link => link.dataset.format)).toEqual(['pdf', 'markdown']);
    expect(links.map(link => link.textContent?.trim())).toEqual(['PDF', 'Markdown']);
    expect(links[0].getAttribute('href')).toBe('/api/v1/attachments/pdf-1');
    expect(links[0].getAttribute('download')).toBe('fixture-report.pdf');
    expect(links[1].getAttribute('href')).toBe('/api/v1/attachments/md-1');
    expect(links[1].getAttribute('download')).toBe('fixture-report.md');
    expect(links[0].getAttribute('aria-label')).toBe('Download Fixture Report as PDF');
    expect(links[1].getAttribute('aria-label')).toBe('Download Fixture Report as Markdown');
    expect(container.querySelector('.research-paper-meta')?.textContent).toContain('PDF + Markdown');
    expect(container.querySelector('.research-paper-meta')?.textContent).toContain('citation audit passed');
    expect(getByRole('button', { name: 'Save to Library' })).toBeTruthy();
    expect(container.querySelector('[style]')).toBeNull();
  });

  it('keeps the primary PDF fallback for old messages without exports', () => {
    const { container, getByRole } = render(ResearchPaperCard, {
      props: { paper: paper({ exports: undefined, audit: null, verification: 'draft' }) }
    });

    const links = Array.from(container.querySelectorAll<HTMLAnchorElement>('a[data-format]'));
    expect(links).toHaveLength(1);
    expect(links[0].dataset.format).toBe('pdf');
    expect(links[0].getAttribute('href')).toBe('/api/v1/attachments/pdf-1');
    expect(links[0].getAttribute('download')).toBe('fixture-report.pdf');
    expect(links[0].getAttribute('aria-label')).toBe('Download Fixture Report as PDF');
    expect(container.querySelector('.research-paper-meta')?.textContent).toContain('draft verification');
    expect(getByRole('button', { name: 'Save to Library' })).toBeTruthy();
  });

  it('tolerates an unknown export format with a readable label', () => {
    const { container } = render(ResearchPaperCard, {
      props: {
        paper: paper({
          exports: [
            {
              format: 'html',
              attachment_id: 'html-1',
              name: 'fixture-report.html',
              media_type: 'text/html',
              bytes: 10
            }
          ]
        })
      }
    });

    const links = Array.from(container.querySelectorAll<HTMLAnchorElement>('a[data-format]'));
    expect(links).toHaveLength(1);
    expect(links[0].dataset.format).toBe('html');
    expect(links[0].textContent?.trim()).toBe('HTML');
    expect(links[0].getAttribute('aria-label')).toBe('Download Fixture Report as HTML');
  });

  it('keeps both download actions keyboard reachable', async () => {
    const { container } = render(ResearchPaperCard, { props: { paper: paper() } });

    const links = Array.from(container.querySelectorAll<HTMLAnchorElement>('a[data-format]'));
    expect(links.every(link => link.tabIndex === 0)).toBe(true);
    links[0].focus();
    expect(document.activeElement).toBe(links[0]);
    links[1].focus();
    expect(document.activeElement).toBe(links[1]);
  });

  it('says evidence was checked for a verified report without an audit', () => {
    const { container } = render(ResearchPaperCard, {
      props: { paper: paper({ verification: 'verified', audit: null }) }
    });

    expect(container.querySelector('.research-paper-meta')?.textContent).toContain('evidence checked');
  });

  it('keeps the M008 draft issue label alongside the formats', () => {
    const { container } = render(ResearchPaperCard, {
      props: {
        paper: paper({
          verification: 'draft',
          audit: {
            claims_checked: 2,
            claims_flagged: 1,
            unknown_citations: 1,
            uncited_paragraphs: 1,
            numeric_mismatches: 0,
            passed: false,
            issues: ['unknown citation: src_x']
          }
        })
      }
    });

    expect(container.querySelector('.research-paper-meta')?.textContent).toContain('draft · 2 issues');
    expect(container.querySelector('.research-paper-meta')?.textContent).toContain('PDF + Markdown');
  });
});
