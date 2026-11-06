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

hljs.registerLanguage('javascript', javascript);
hljs.registerLanguage('js', javascript);
hljs.registerLanguage('json', json);
hljs.registerLanguage('python', python);
hljs.registerLanguage('rust', rust);
hljs.registerLanguage('typescript', typescript);

const markdown = new MarkdownIt({
  html: false,
  linkify: false,
  breaks: true,
  highlight: (code, language) => language && hljs.getLanguage(language)
    ? hljs.highlight(code, { language, ignoreIllegals: true }).value
    : hljs.highlightAuto(code).value
}).use(texmath, { engine: katex, delimiters: 'dollars', katexOptions: { trust: false, throwOnError: false, output: 'mathml' } });

const defaultFence = markdown.renderer.rules.fence!;
markdown.renderer.rules.fence = (tokens, index, options, env, self) =>
  `<div class="code-block"><button type="button" class="code-copy" data-copy-code>Copy code</button>${defaultFence(tokens, index, options, env, self)}</div>`;

const defaultLinkOpen = markdown.renderer.rules.link_open
  ?? ((tokens, index, options, _env, self) => self.renderToken(tokens, index, options));
markdown.renderer.rules.link_open = (tokens, index, options, env, self) => {
  const href = String(tokens[index].attrGet('href') ?? '');
  if (/^https?:/i.test(href)) {
    tokens[index].attrSet('target', '_blank');
    tokens[index].attrSet('rel', 'noopener noreferrer');
  }
  return defaultLinkOpen(tokens, index, options, env, self);
};

export function renderMarkdown(source: string, evidence: WebEvidence[] = []): string {
  const linked = source.replace(
    /\[source:([A-Za-z0-9_-]{1,128})\]/g,
    (token, id: string) => {
      const sourceItem = evidence.find(item => item.id === id);
      return sourceItem ? `[Source ${id}](${sourceItem.url})` : token;
    }
  );
  return DOMPurify.sanitize(markdown.render(linked), { USE_PROFILES: { html: true, mathMl: true } });
}
