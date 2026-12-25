import MarkdownIt from 'markdown-it';
import DOMPurify from 'dompurify';
import hljs from 'highlight.js/lib/core';
import javascript from 'highlight.js/lib/languages/javascript';
import json from 'highlight.js/lib/languages/json';
import python from 'highlight.js/lib/languages/python';
import rust from 'highlight.js/lib/languages/rust';
import typescript from 'highlight.js/lib/languages/typescript';
import katex from 'katex';
import texmath from 'markdown-it-texmath';
import 'highlight.js/styles/github-dark.css';
import 'katex/dist/katex.min.css';
import 'markdown-it-texmath/css/texmath.css';
import type { WebEvidence } from './api';
import { taskListPlugin } from './markdown-task-list';
import { safeInlineLinkHref } from './inline-format';
import { faviconUrl, remoteImageUrl, sourceLabel } from './sources';

hljs.registerLanguage('javascript', javascript);
hljs.registerLanguage('js', javascript);
hljs.registerLanguage('json', json);
hljs.registerLanguage('python', python);
hljs.registerLanguage('rust', rust);
hljs.registerLanguage('typescript', typescript);

type CitationEnv = {
  evidence: WebEvidence[];
  document?: boolean;
  taskList?: boolean;
  lineOffset?: number;
  taskListDisabled?: boolean;
};

type CitationMeta = {
  href: string;
  title: string;
  label: string;
};

const sourceToken = /^\[source:([A-Za-z0-9_-]{1,128})\]/;

const markdown = new MarkdownIt({
  html: false,
  linkify: true,
  breaks: true,
  highlight: (code, language) => language && hljs.getLanguage(language)
    ? hljs.highlight(code, { language, ignoreIllegals: true }).value
    : hljs.highlightAuto(code).value
}).use(texmath, { engine: katex, delimiters: 'dollars', katexOptions: { trust: false, throwOnError: false, output: 'mathml' } })
  .use(taskListPlugin);

markdown.renderer.rules.eggui_source = (tokens, index) => {
  const meta = tokens[index].meta as CitationMeta | undefined;
  if (!meta) return '';
  const title = markdown.utils.escapeHtml(meta.title);
  const label = markdown.utils.escapeHtml(meta.label);
  const href = markdown.utils.escapeHtml(meta.href);
  const icon = markdown.utils.escapeHtml(faviconUrl(meta.href));
  return `<a class="citation" href="${href}" target="_blank" rel="noopener noreferrer" title="${title}"><span class="citation-favicon" aria-hidden="true"><img src="${icon}" alt="" loading="lazy" decoding="async"></span><span class="citation-title">${label}</span></a>`;
};

markdown.inline.ruler.before('link', 'eggui_source', (state, silent) => {
  const match = state.src.slice(state.pos).match(sourceToken);
  if (!match) return false;
  const env = state.env as CitationEnv;
  const source = env.evidence.find(item => item.id === match[1]);
  if (!source) {
    if (!silent) state.push('text', '', 0).content = '';
    state.pos += match[0].length;
    return true;
  }
  if (!silent) {
    const token = state.push('eggui_source', '', 0);
    token.meta = {
      href: source.url,
      title: source.title,
      label: sourceLabel(source.url, source.title).slice(0, 120)
    } satisfies CitationMeta;
  }
  state.pos += match[0].length;
  return true;
});

const defaultFence = markdown.renderer.rules.fence!;
markdown.renderer.rules.fence = (tokens, index, options, env, self) => {
  const language = tokens[index].info.trim().split(/\s+/)[0] || 'code';
  const label = markdown.utils.escapeHtml(language);
  return `<div class="code-block"><div class="code-block-head"><span class="code-language">${label}</span><button type="button" class="code-copy" data-copy-code>Copy code</button></div>${defaultFence(tokens, index, options, env, self)}</div>`;
};

const defaultTableOpen = markdown.renderer.rules.table_open
  ?? ((tokens, index, options, _env, self) => self.renderToken(tokens, index, options));
markdown.renderer.rules.table_open = (tokens, index, options, env, self) =>
  `<div class="table-wrap">${defaultTableOpen(tokens, index, options, env, self)}`;

const defaultTableClose = markdown.renderer.rules.table_close
  ?? ((tokens, index, options, _env, self) => self.renderToken(tokens, index, options));
markdown.renderer.rules.table_close = (tokens, index, options, env, self) =>
  `${defaultTableClose(tokens, index, options, env, self)}</div>`;

const defaultImage = markdown.renderer.rules.image
  ?? ((tokens, index, options, _env, self) => self.renderToken(tokens, index, options));
markdown.renderer.rules.image = (tokens, index, options, env, self) => {
  const src = String(tokens[index].attrGet('src') ?? '');
  if (/^https?:/i.test(src)) {
    tokens[index].attrSet('src', remoteImageUrl(src));
  } else if ((env as CitationEnv | undefined)?.document) {
    const srcIndex = tokens[index].attrIndex('src');
    if (srcIndex >= 0) tokens[index].attrs?.splice(srcIndex, 1);
  }
  tokens[index].attrSet('loading', 'lazy');
  tokens[index].attrSet('decoding', 'async');
  return defaultImage(tokens, index, options, env, self);
};

const defaultLinkOpen = markdown.renderer.rules.link_open
  ?? ((tokens, index, options, _env, self) => self.renderToken(tokens, index, options));
markdown.renderer.rules.link_open = (tokens, index, options, env, self) => {
  const href = String(tokens[index].attrGet('href') ?? '');
  if (/^https?:/i.test(href)) {
    tokens[index].attrSet('target', '_blank');
    tokens[index].attrSet('rel', 'noopener noreferrer');
  } else if ((env as CitationEnv | undefined)?.document) {
    const hrefIndex = tokens[index].attrIndex('href');
    if (hrefIndex >= 0) tokens[index].attrs?.splice(hrefIndex, 1);
  }
  return defaultLinkOpen(tokens, index, options, env, self);
};

export function renderMarkdown(
  source: string,
  evidence: WebEvidence[] = [],
  options: { document?: boolean; taskList?: boolean; lineOffset?: number; taskListDisabled?: boolean } = {}
): string {
  const env: CitationEnv = {
    evidence,
    document: options.document,
    taskList: options.taskList,
    lineOffset: options.lineOffset,
    taskListDisabled: options.taskListDisabled
  };
  return DOMPurify.sanitize(markdown.render(source, env), {
    USE_PROFILES: { html: true, mathMl: true },
    ADD_ATTR: options.document ? ['target'] : []
  });
}

/**
 * Render one block of inline Markdown: emphasis, links, code and math.
 *
 * The block editor renders a block as the formatted text the owner reads,
 * without a paragraph wrapper, so the element around it stays in charge of
 * the block's own typography.
 */
export function renderInlineMarkdown(source: string): string {
  const env: CitationEnv = { evidence: [] };
  return DOMPurify.sanitize(markdown.renderInline(source, env), {
    USE_PROFILES: { html: true, mathMl: true }
  });
}

const INLINE_MARKERS = /[\\`*[\]]/g;

/** The Markdown characters a typed character has to escape to stay literal. */
function escapeInlineMarkdown(value: string): string {
  return value.replace(INLINE_MARKERS, character => '\\' + character);
}

/** Serialize literal text as a CommonMark code span that preserves backticks. */
function inlineCodeMarkdown(value: string): string {
  const text = value.replace(/\r\n?|\n/g, ' ');
  if (!text) return '';
  let longest = 0;
  for (const match of text.matchAll(/`+/g)) longest = Math.max(longest, match[0].length);
  const fence = '`'.repeat(longest + 1);
  const needsPadding = text.startsWith('`')
    || text.endsWith('`')
    || (text.startsWith(' ') && text.endsWith(' ') && text.trim().length > 0);
  return fence + (needsPadding ? ' ' + text + ' ' : text) + fence;
}

/**
 * Turn the inline HTML of an edited block back into inline Markdown.
 *
 * The block editor lets the owner type into formatted text, so the browser
 * hands back HTML. The HTML becomes Markdown again, so the stored body stays
 * the format the page is saved, exported and sent in.
 */
export function inlineMarkdownFromHtml(html: string): string {
  if (!html) return '';
  const parsed = new DOMParser().parseFromString('<div>' + html + '</div>', 'text/html');
  const root = parsed.body.firstElementChild;
  if (!root) return '';
  return inlineMarkdownFromNode(root)
    .replace(/\u00a0/g, ' ')
    .replace(/\n{2,}/g, '\n')
    .replace(/[ \t]+\n/g, '\n')
    .trim();
}

function inlineMarkdownFromNode(node: Node): string {
  if (node.nodeType === 3) return escapeInlineMarkdown(node.nodeValue ?? '');
  if (node.nodeType !== 1) return '';
  const element = node as Element;
  const tag = element.tagName.toLowerCase();
  if (tag === 'br') return '\n';
  const inner = Array.from(element.childNodes).map(inlineMarkdownFromNode).join('');
  switch (tag) {
    case 'strong':
    case 'b':
      return inner.trim() ? '**' + inner + '**' : inner;
    case 'em':
    case 'i':
      return inner.trim() ? '*' + inner + '*' : inner;
    case 'del':
    case 's':
    case 'strike':
      return inner.trim() ? '~~' + inner + '~~' : inner;
    case 'code':
      return inlineCodeMarkdown(element.textContent ?? '');
    case 'a': {
      const href = safeInlineLinkHref(element.getAttribute('href') ?? '');
      if (!href) return inner;
      return '[' + inner + '](' + href.replace(/[()]/g, character => '\\' + character) + ')';
    }
    case 'li': {
      const parent = element.parentElement?.tagName.toLowerCase();
      const marker = parent === 'ol' ? '1. ' : '- ';
      return marker + inner.replace(/\n$/, '');
    }
    case 'p':
    case 'div':
    case 'ul':
    case 'ol':
    case 'blockquote':
      return inner.replace(/\n+$/, '') + '\n';
    default:
      return inner;
  }
}

export function renderMarkdownDocument(source: string): string {
  return renderMarkdown(source, [], { document: true });
}
