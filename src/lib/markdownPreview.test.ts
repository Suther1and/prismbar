import { describe, expect, it } from 'vitest';
import {
  isMarkdownFile,
  parseMarkdownDocument,
  parseMarkdownInline,
  sanitizeMarkdownUrl,
} from './markdownPreview';

describe('markdownPreview', () => {
  it('detects markdown files by language or extension', () => {
    expect(isMarkdownFile('markdown', 'txt')).toBe(true);
    expect(isMarkdownFile(null, 'md')).toBe(true);
    expect(isMarkdownFile(null, '.MARKDOWN')).toBe(true);
    expect(isMarkdownFile(null, 'mdx')).toBe(true);
    expect(isMarkdownFile('plaintext', 'txt')).toBe(false);
    expect(isMarkdownFile('rust', 'rs')).toBe(false);
  });

  it('sanitizes links strictly against javascript/data XSS protocols', () => {
    expect(sanitizeMarkdownUrl('https://prismbar.dev/docs')).toBe('https://prismbar.dev/docs');
    expect(sanitizeMarkdownUrl('http://localhost:5173')).toBe('http://localhost:5173/');
    expect(sanitizeMarkdownUrl('mailto:team@example.com')).toBe('mailto:team@example.com');
    expect(sanitizeMarkdownUrl('javascript:alert(1)')).toBeNull();
    expect(sanitizeMarkdownUrl('data:text/html,<script>alert(1)</script>')).toBeNull();
    expect(sanitizeMarkdownUrl('file:///C:/Windows/win.ini')).toBeNull();
  });

  it('parses inline formatting without mangling snake_case identifiers', () => {
    const nodes = parseMarkdownInline(
      'Используй **жирный**, *курсив*, ~~вычеркнутый~~, `code_fn()` и snake_case_name.',
    );
    expect(nodes.some((n) => n.type === 'strong')).toBe(true);
    expect(nodes.some((n) => n.type === 'em')).toBe(true);
    expect(nodes.some((n) => n.type === 'del')).toBe(true);
    expect(nodes.some((n) => n.type === 'code' && n.text === 'code_fn()')).toBe(true);
    // Underscores inside identifiers must stay plain text, never italic
    expect(nodes.some((n) => n.type === 'text' && n.text.includes('snake_case_name'))).toBe(true);
  });

  it('neutralizes unsafe links while preserving safe https links', () => {
    const nodes = parseMarkdownInline(
      'Смотри [документацию](https://example.com) и [xss](javascript:alert(1)).',
    );
    const links = nodes.filter((n) => n.type === 'link');
    expect(links).toHaveLength(1);
    expect(links[0].type === 'link' && links[0].href).toBe('https://example.com/');
    expect(nodes.some((n) => n.type === 'text' && n.text.includes('xss'))).toBe(true);
  });

  it('parses YAML frontmatter, headings, task lists, alerts, fenced code, and GFM tables', () => {
    const md = [
      '---',
      'title: PrismBar 2.0',
      'status: ready',
      '---',
      '',
      '# Заголовок первого уровня',
      '',
      'Обычный абзац с **акцентом** и `inline`.',
      '',
      '- [x] Завершённая задача',
      '- [ ] Открытая задача',
      '',
      '> [!NOTE]',
      '> Важное примечание по сборке.',
      '',
      '| Модуль | Статус |',
      '| :--- | ---: |',
      '| Explorer | Готово |',
      '| Task Manager | Готово |',
      '',
      '```rust',
      'fn main() {}',
      '```',
      '',
      '---',
    ].join('\n');

    const ast = parseMarkdownDocument(md);
    expect(ast.truncated).toBe(false);
    expect(ast.frontmatter).toEqual([
      { key: 'title', value: 'PrismBar 2.0' },
      { key: 'status', value: 'ready' },
    ]);
    expect(ast.blocks.map((b) => b.type)).toEqual([
      'heading',
      'paragraph',
      'list',
      'blockquote',
      'table',
      'code',
      'hr',
    ]);

    const list = ast.blocks[2];
    expect(list.type).toBe('list');
    if (list.type === 'list') {
      expect(list.items).toHaveLength(2);
      expect(list.items[0].checked).toBe(true);
      expect(list.items[1].checked).toBe(false);
    }

    const quote = ast.blocks[3];
    expect(quote.type).toBe('blockquote');
    if (quote.type === 'blockquote') {
      expect(quote.alert).toBe('note');
      expect(quote.blocks).toHaveLength(1);
    }

    const table = ast.blocks[4];
    expect(table.type).toBe('table');
    if (table.type === 'table') {
      expect(table.aligns).toEqual(['left', 'right']);
      expect(table.rows).toHaveLength(2);
    }

    const code = ast.blocks[5];
    expect(code.type).toBe('code');
    if (code.type === 'code') {
      expect(code.lang).toBe('rust');
      expect(code.code).toBe('fn main() {}');
    }
  });

  it('caps block count cleanly for oversized documents', () => {
    const huge = Array.from({ length: 120 }, (_, i) => `## Секция ${i}\n\nТекст ${i}`).join('\n\n');
    const ast = parseMarkdownDocument(huge, 25);
    expect(ast.truncated).toBe(true);
    expect(ast.blocks).toHaveLength(25);
  });

  it('bounds single huge code/table/list blocks and stays linear on unmatched delimiter floods', () => {
    const hugeCode = ['```ts', ...Array.from({ length: 2_000 }, (_, i) => `const x${i} = ${i};`), '```'].join('\n');
    const codeAst = parseMarkdownDocument(hugeCode);
    expect(codeAst.truncated).toBe(true);
    expect(codeAst.blocks[0].type).toBe('code');
    if (codeAst.blocks[0].type === 'code') {
      expect(codeAst.blocks[0].code.split('\n').length).toBeLessThanOrEqual(1_200);
    }

    const start = performance.now();
    const flood = `${'*a '.repeat(4_000)} ${'[x '.repeat(4_000)} ${'~~y '.repeat(2_000)}`;
    const inline = parseMarkdownInline(flood);
    expect(inline.length).toBeGreaterThan(0);
    expect(performance.now() - start).toBeLessThan(200);

    // O(N) guard against pathological unclosed link-paren floods (`[a](` repeated 50k times)
    const parenStart = performance.now();
    const parenFlood = '[a]('.repeat(50_000);
    const parenInline = parseMarkdownInline(parenFlood);
    expect(parenInline.length).toBeGreaterThan(0);
    expect(performance.now() - parenStart).toBeLessThan(250);

    // An earlier unmatched `[` must NEVER drop subsequent valid links in the same paragraph
    const mixed = parseMarkdownInline('[todo see [Docs](https://prismbar.dev) and ![Logo](icon.png)');
    const links = mixed.filter((n) => n.type === 'link');
    expect(links).toHaveLength(1);
    expect(links[0].type === 'link' && links[0].href).toBe('https://prismbar.dev/');
    expect(mixed.some((n) => n.type === 'image' && n.alt === 'Logo')).toBe(true);
  });
});
