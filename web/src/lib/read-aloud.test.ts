import { describe, expect, it } from 'vitest';
import { messageSpeechText, pageSpeechText, SPEECH_TEXT_MAX_CHARS } from './read-aloud';

describe('messageSpeechText', () => {
  it('reads only visible text parts and strips Markdown, code, HTML, citations and link metadata', () => {
    const contentJson = JSON.stringify([
      { type: 'work', reasoning: 'Private reasoning must not be spoken.' },
      {
        type: 'text',
        text: '## Title\n\n- First **bold** item\n- Second _italic_ item with `inline code`'
      },
      { type: 'tool', name: 'web_search', text: 'tool metadata text' },
      { type: 'attachment', attachment_id: 'att_1', name: 'chart.png', text: 'attachment text' },
      { type: 'document', attachment_id: 'doc_1', text: 'document body' },
      {
        type: 'text',
        text: [
          '> Quoted [Fixture source](https://example.com/fixture) with a citation[source:src_1] for context.',
          '',
          '```js',
          'const hidden = 1;',
          '```',
          '',
          '```chart',
          '{"data":[1,2]}',
          '```',
          '',
          '```ui',
          '{"surface":true}',
          '```',
          '',
          '<img src=x onerror=alert(1)> <b>Visible</b> HTML text.',
          '',
          'Bare URL https://example.invalid/path is skipped.'
        ].join('\n')
      },
      { type: 'widget', widget_id: 'w1', text: 'widget text' }
    ]);

    expect(messageSpeechText(contentJson)).toBe(
      'Title First bold item Second italic item with inline code Quoted Fixture source with a citation for context. Visible HTML text. Bare URL is skipped.'
    );
    expect(messageSpeechText(contentJson)).not.toMatch(/reasoning|metadata|attachment text|document body|widget text|hidden|surface|example|source:|</);
  });

  it('returns an empty string when only non-text parts remain', () => {
    const contentJson = JSON.stringify([
      { type: 'attachment', attachment_id: 'att_1', name: 'image.png' },
      { type: 'work', reasoning: 'thinking only' },
      { type: 'tool', name: 'generate_image' }
    ]);
    expect(messageSpeechText(contentJson)).toBe('');
  });

  it('returns an empty string when only fenced code, markup or whitespace remains', () => {
    expect(messageSpeechText('```ts\nconst answer = 42;\n```')).toBe('');
    expect(messageSpeechText('<div></div>\n\n---\n\nhttps://example.com')).toBe('');
    expect(messageSpeechText('   \n\n  ')).toBe('');
    expect(messageSpeechText('')).toBe('');
  });

  it('projects plain text through the same Markdown stripping', () => {
    expect(messageSpeechText('# Plain **text** with [a label](https://example.com/x)')).toBe(
      'Plain text with a label'
    );
  });

  it('strips reference links and table separators while keeping readable labels', () => {
    expect(messageSpeechText('See [the guide][guide] for details.')).toBe('See the guide for details.');
    expect(messageSpeechText('| Column | Value |\n| --- | --- |\n| One | Two |')).toBe(
      'Column Value One Two'
    );
  });

  it('exposes the server text limit constant', () => {
    expect(SPEECH_TEXT_MAX_CHARS).toBe(4096);
  });
});

describe('pageSpeechText', () => {
  it('reads the title and prose while excluding code fences, raw Markdown, HTML and citations', () => {
    const markdown = [
      '# Section',
      '',
      'Intro paragraph with [a link](https://example.com/x) and a citation[source:src_1] for context.',
      '',
      '```ts',
      'const hidden = true;',
      '```',
      '',
      '- Bullet **one**',
      '- Bullet two',
      '',
      '<div>HTML block</div>',
      '',
      'https://example.invalid/only-a-url'
    ].join('\n');

    const speech = pageSpeechText('Fixture page', markdown);
    expect(speech).toBe(
      'Fixture page. Section Intro paragraph with a link and a citation for context. Bullet one Bullet two HTML block'
    );
    expect(speech).not.toMatch(/#|source:|https?:|hidden|`|<|>/);
  });

  it('keeps title punctuation when joining title and body', () => {
    expect(pageSpeechText('What changed?', 'Details here.')).toBe('What changed? Details here.');
  });

  it('returns whichever side has readable prose', () => {
    expect(pageSpeechText('Only title', '')).toBe('Only title');
    expect(pageSpeechText('', 'Only **prose**.')).toBe('Only prose.');
    expect(pageSpeechText('', '```js\ncode();\n```')).toBe('');
    expect(pageSpeechText('', '')).toBe('');
  });
});
