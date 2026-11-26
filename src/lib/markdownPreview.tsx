import React, { useMemo } from 'react';
import { tokenizeCodeLines } from './quickLookLogic';

export const MARKDOWN_MAX_BLOCKS = 800;
export const MARKDOWN_COMPACT_MAX_BLOCKS = 60;
export const MARKDOWN_MAX_INPUT_CHARS = 200_000;
export const MARKDOWN_MAX_CODE_LINES = 1_200;
export const MARKDOWN_MAX_LIST_ITEMS = 800;
export const MARKDOWN_MAX_TABLE_ROWS = 400;

export function isMarkdownFile(
  language?: string | null,
  extension?: string | null,
): boolean {
  const lang = (language ?? '').trim().toLowerCase();
  if (lang === 'markdown') return true;
  const ext = (extension ?? '').trim().toLowerCase().replace(/^\./, '');
  return ext === 'md' || ext === 'markdown' || ext === 'mdx' || ext === 'mkd';
}

export type MarkdownInlineNode =
  | { type: 'text'; text: string }
  | { type: 'code'; text: string }
  | { type: 'strong'; children: MarkdownInlineNode[] }
  | { type: 'em'; children: MarkdownInlineNode[] }
  | { type: 'del'; children: MarkdownInlineNode[] }
  | { type: 'link'; href: string; children: MarkdownInlineNode[] }
  | { type: 'image'; alt: string; src: string }
  | { type: 'br' };

export interface MarkdownListItem {
  indent: number;
  ordered: boolean;
  checked?: boolean;
  children: MarkdownInlineNode[];
}

export type MarkdownAlertKind = 'note' | 'tip' | 'important' | 'warning' | 'caution';

export type MarkdownBlock =
  | { type: 'heading'; level: 1 | 2 | 3 | 4 | 5 | 6; children: MarkdownInlineNode[] }
  | { type: 'paragraph'; children: MarkdownInlineNode[] }
  | { type: 'code'; lang: string; code: string }
  | { type: 'blockquote'; alert?: MarkdownAlertKind; blocks: MarkdownBlock[] }
  | { type: 'list'; ordered: boolean; start: number; items: MarkdownListItem[] }
  | {
      type: 'table';
      headers: MarkdownInlineNode[][];
      aligns: Array<'left' | 'center' | 'right'>;
      rows: MarkdownInlineNode[][][];
    }
  | { type: 'hr' };

export interface MarkdownFrontmatterEntry {
  key: string;
  value: string;
}

export interface MarkdownDocumentAst {
  frontmatter: MarkdownFrontmatterEntry[];
  blocks: MarkdownBlock[];
  truncated: boolean;
}

const SAFE_URL_PROTOCOLS = new Set(['http:', 'https:', 'mailto:']);

export function sanitizeMarkdownUrl(rawUrl: string): string | null {
  const trimmed = rawUrl.trim();
  if (!trimmed) return null;
  // Strip optional angle brackets around URL: <https://example.com>
  const unwrapped =
    trimmed.startsWith('<') && trimmed.endsWith('>') ? trimmed.slice(1, -1).trim() : trimmed;
  if (!unwrapped) return null;
  try {
    const parsed = new URL(unwrapped);
    if (!SAFE_URL_PROTOCOLS.has(parsed.protocol.toLowerCase())) {
      return null;
    }
    return parsed.href;
  } catch {
    return null;
  }
}

function isWordChar(ch: string | undefined): boolean {
  if (!ch) return false;
  return /[\p{L}\p{N}_]/u.test(ch);
}

function findClosingDelimiter(
  text: string,
  from: number,
  delim: string,
  requireWordBoundary: boolean,
): number {
  let idx = from;
  while (idx < text.length) {
    if (text[idx] === '\\') {
      idx += 2;
      continue;
    }
    if (text[idx] === '`') {
      const closeTick = text.indexOf('`', idx + 1);
      if (closeTick > idx) {
        idx = closeTick + 1;
        continue;
      }
    }
    if (text.startsWith(delim, idx)) {
      const prev = idx > 0 ? text[idx - 1] : undefined;
      const next = text[idx + delim.length];
      const notBlankBefore = prev !== undefined && !/\s/.test(prev);
      const boundaryOk = !requireWordBoundary || !isWordChar(next);
      if (notBlankBefore && boundaryOk) {
        return idx;
      }
    }
    idx += 1;
  }
  return -1;
}

const MAX_MD_URL_SCAN_CHARS = 4_096;

interface DelimMatchMaps {
  bracketClose: Map<number, number>;
  parenClose: Map<number, number>;
}

/**
 * Single O(N) stack prepass matching `[...]` and `(...)` pairs while skipping escaped punctuation
 * and inline code spans. Eliminates O(N^2) backtracking on pathological `"[a](".repeat(50_000)`
 * inputs and ensures an earlier unmatched `[` never breaks subsequent valid links.
 */
function buildDelimMatchMaps(text: string): DelimMatchMaps {
  const bracketClose = new Map<number, number>();
  const parenClose = new Map<number, number>();
  const bracketStack: number[] = [];
  const parenStack: number[] = [];

  let i = 0;
  while (i < text.length) {
    const ch = text[i];
    if (ch === '\\') {
      i += 2;
      continue;
    }
    if (ch === '`') {
      let ticks = 1;
      while (text[i + ticks] === '`') ticks += 1;
      const fence = '`'.repeat(ticks);
      const close = text.indexOf(fence, i + ticks);
      if (close > i + ticks) {
        i = close + ticks;
        continue;
      }
      i += ticks;
      continue;
    }
    if (ch === '[') {
      bracketStack.push(i);
    } else if (ch === ']') {
      const open = bracketStack.pop();
      if (open !== undefined) {
        bracketClose.set(open, i);
      }
    } else if (ch === '(') {
      parenStack.push(i);
    } else if (ch === ')') {
      const open = parenStack.pop();
      if (open !== undefined && i - open <= MAX_MD_URL_SCAN_CHARS) {
        parenClose.set(open, i);
      }
    }
    i += 1;
  }

  return { bracketClose, parenClose };
}

function pushTextNode(out: MarkdownInlineNode[], value: string): void {
  if (!value) return;
  const last = out[out.length - 1];
  if (last && last.type === 'text') {
    last.text += value;
  } else {
    out.push({ type: 'text', text: value });
  }
}

export function parseMarkdownInline(input: string, depth = 0): MarkdownInlineNode[] {
  if (!input) return [];
  if (depth > 6) return [{ type: 'text', text: input }];

  const out: MarkdownInlineNode[] = [];
  // Track furthest failed scan per delimiter so repeated unmatched markers stay O(N), never O(N^2)
  const noCloseAfter = new Map<string, number>();
  const findBoundedClose = (from: number, delim: string, requireWordBoundary: boolean): number => {
    const key = `${delim}:${requireWordBoundary ? 1 : 0}`;
    if ((noCloseAfter.get(key) ?? -1) <= from && noCloseAfter.has(key)) {
      return -1;
    }
    const found = findClosingDelimiter(input, from, delim, requireWordBoundary);
    if (found < 0) {
      noCloseAfter.set(key, from);
    }
    return found;
  };
  const { bracketClose, parenClose } = buildDelimMatchMaps(input);
  let i = 0;

  while (i < input.length) {
    const ch = input[i];

    // Hard line break encoded by paragraph joiner
    if (ch === '\n') {
      out.push({ type: 'br' });
      i += 1;
      continue;
    }

    // Backslash escape for ASCII punctuation
    if (ch === '\\' && i + 1 < input.length && /[\\`*_{}[\]()#+\-.!~|>]/.test(input[i + 1])) {
      pushTextNode(out, input[i + 1]);
      i += 2;
      continue;
    }

    // Inline code span (supports `code` and ``code with ` tick``)
    if (ch === '`') {
      let ticks = 1;
      while (input[i + ticks] === '`') ticks += 1;
      const fence = '`'.repeat(ticks);
      const close = input.indexOf(fence, i + ticks);
      if (close > i + ticks) {
        let code = input.slice(i + ticks, close);
        if (code.length >= 2 && code.startsWith(' ') && code.endsWith(' ') && code.trim().length > 0) {
          code = code.slice(1, -1);
        }
        out.push({ type: 'code', text: code });
        i = close + ticks;
        continue;
      }
      pushTextNode(out, fence);
      i += ticks;
      continue;
    }

    // Image ![alt](src)
    if (ch === '!' && input[i + 1] === '[') {
      const closeBracket = bracketClose.get(i + 1) ?? -1;
      if (closeBracket > i + 1 && input[closeBracket + 1] === '(') {
        const closeParen = parenClose.get(closeBracket + 1) ?? -1;
        if (closeParen > closeBracket + 1) {
          const alt = input.slice(i + 2, closeBracket).trim();
          const rawSrc = input.slice(closeBracket + 2, closeParen).trim().split(/\s+/)[0] ?? '';
          out.push({ type: 'image', alt: alt || 'Изображение', src: rawSrc });
          i = closeParen + 1;
          continue;
        }
      }
    }

    // Link [label](url)
    if (ch === '[') {
      const closeBracket = bracketClose.get(i) ?? -1;
      if (closeBracket > i && input[closeBracket + 1] === '(') {
        const closeParen = parenClose.get(closeBracket + 1) ?? -1;
        if (closeParen > closeBracket + 1) {
          const labelRaw = input.slice(i + 1, closeBracket);
          const targetRaw = input.slice(closeBracket + 2, closeParen).trim();
          // Strip optional title after whitespace: (https://example.com "Title")
          const urlToken = targetRaw.match(/^<[^>]+>|^\S+/)?.[0] ?? '';
          const safeHref = sanitizeMarkdownUrl(urlToken);
          const children = parseMarkdownInline(labelRaw, depth + 1);
          if (safeHref) {
            out.push({
              type: 'link',
              href: safeHref,
              children: children.length > 0 ? children : [{ type: 'text', text: safeHref }],
            });
          } else {
            // Render unsafe/relative links as readable plain label without executing anything
            if (children.length > 0) {
              out.push(...children);
            } else {
              pushTextNode(out, labelRaw);
            }
          }
          i = closeParen + 1;
          continue;
        }
      }
    }

    // Bold + italic ***text*** or ___text___
    if (
      (input.startsWith('***', i) || input.startsWith('___', i)) &&
      input[i + 3] &&
      !/\s/.test(input[i + 3])
    ) {
      const delim = input.slice(i, i + 3);
      const isUnderscore = ch === '_';
      if (!isUnderscore || !isWordChar(input[i - 1])) {
        const close = findBoundedClose(i + 3, delim, isUnderscore);
        if (close > i + 3) {
          const inner = parseMarkdownInline(input.slice(i + 3, close), depth + 1);
          out.push({ type: 'strong', children: [{ type: 'em', children: inner }] });
          i = close + 3;
          continue;
        }
      }
    }

    // Bold **text** or __text__
    if (
      (input.startsWith('**', i) || input.startsWith('__', i)) &&
      input[i + 2] &&
      !/\s/.test(input[i + 2])
    ) {
      const delim = input.slice(i, i + 2);
      const isUnderscore = ch === '_';
      if (!isUnderscore || !isWordChar(input[i - 1])) {
        const close = findBoundedClose(i + 2, delim, isUnderscore);
        if (close > i + 2) {
          out.push({
            type: 'strong',
            children: parseMarkdownInline(input.slice(i + 2, close), depth + 1),
          });
          i = close + 2;
          continue;
        }
      }
    }

    // Strikethrough ~~text~~
    if (input.startsWith('~~', i) && input[i + 2] && !/\s/.test(input[i + 2])) {
      const close = findBoundedClose(i + 2, '~~', false);
      if (close > i + 2) {
        out.push({
          type: 'del',
          children: parseMarkdownInline(input.slice(i + 2, close), depth + 1),
        });
        i = close + 2;
        continue;
      }
    }

    // Italic *text* or _text_
    if ((ch === '*' || ch === '_') && input[i + 1] && input[i + 1] !== ch && !/\s/.test(input[i + 1])) {
      const isUnderscore = ch === '_';
      if (!isUnderscore || !isWordChar(input[i - 1])) {
        const close = findBoundedClose(i + 1, ch, isUnderscore);
        if (close > i + 1) {
          out.push({
            type: 'em',
            children: parseMarkdownInline(input.slice(i + 1, close), depth + 1),
          });
          i = close + 1;
          continue;
        }
      }
    }

    // Bare autolink https://... or http://...
    if (
      (input.startsWith('https://', i) || input.startsWith('http://', i)) &&
      (i === 0 || /[\s([<]/.test(input[i - 1]))
    ) {
      const match = input.slice(i).match(/^https?:\/\/[^\s<>()[\]]+/);
      if (match) {
        let rawUrl = match[0];
        while (/[.,;:!?]$/.test(rawUrl)) {
          rawUrl = rawUrl.slice(0, -1);
        }
        const safeHref = sanitizeMarkdownUrl(rawUrl);
        if (safeHref) {
          out.push({ type: 'link', href: safeHref, children: [{ type: 'text', text: rawUrl }] });
          i += rawUrl.length;
          continue;
        }
      }
    }

    pushTextNode(out, ch);
    i += 1;
  }

  return out;
}

function isHorizontalRuleLine(trimmed: string): boolean {
  if (trimmed.length < 3) return false;
  return /^(-[ \t]*){3,}$/.test(trimmed) || /^(\*[ \t]*){3,}$/.test(trimmed) || /^(_[ \t]*){3,}$/.test(trimmed);
}

function parseFenceStart(line: string): { marker: '`' | '~'; count: number; lang: string } | null {
  const m = line.match(/^\s{0,3}(`{3,}|~{3,})([^\n]*)$/);
  if (!m) return null;
  const marker = m[1][0] as '`' | '~';
  const langRaw = m[2].trim();
  if (marker === '`' && langRaw.includes('`')) return null;
  const lang = langRaw.split(/\s+/)[0]?.toLowerCase() ?? '';
  return { marker, count: m[1].length, lang };
}

function splitTableRow(line: string): string[] {
  let trimmed = line.trim();
  if (trimmed.startsWith('|')) trimmed = trimmed.slice(1);
  if (trimmed.endsWith('|') && !trimmed.endsWith('\\|')) trimmed = trimmed.slice(0, -1);
  const cells: string[] = [];
  let cur = '';
  for (let i = 0; i < trimmed.length; i += 1) {
    if (trimmed[i] === '\\' && trimmed[i + 1] === '|') {
      cur += '|';
      i += 1;
      continue;
    }
    if (trimmed[i] === '|') {
      cells.push(cur.trim());
      cur = '';
      continue;
    }
    cur += trimmed[i];
  }
  cells.push(cur.trim());
  return cells;
}

function parseTableDelimiterRow(line: string): Array<'left' | 'center' | 'right'> | null {
  if (!line.includes('|') && !line.includes('-')) return null;
  const cells = splitTableRow(line);
  if (cells.length === 0) return null;
  const aligns: Array<'left' | 'center' | 'right'> = [];
  for (const cell of cells) {
    const clean = cell.trim();
    if (!/^:?-{2,}:?$/.test(clean)) return null;
    const left = clean.startsWith(':');
    const right = clean.endsWith(':');
    if (left && right) aligns.push('center');
    else if (right) aligns.push('right');
    else aligns.push('left');
  }
  return aligns;
}

interface ParsedListLine {
  indent: number;
  ordered: boolean;
  startNum: number;
  checked?: boolean;
  content: string;
}

function parseListLine(line: string): ParsedListLine | null {
  const expanded = line.replace(/\t/g, '  ');
  const ul = expanded.match(/^(\s*)([-*+])\s+(.*)$/);
  if (ul) {
    const indent = Math.min(4, Math.floor(ul[1].length / 2));
    let content = ul[3];
    let checked: boolean | undefined;
    const task = content.match(/^\[([ xX])\]\s+(.*)$/);
    if (task) {
      checked = task[1].toLowerCase() === 'x';
      content = task[2];
    }
    return { indent, ordered: false, startNum: 1, checked, content };
  }
  const ol = expanded.match(/^(\s*)(\d{1,5})[.)]\s+(.*)$/);
  if (ol) {
    const indent = Math.min(4, Math.floor(ol[1].length / 2));
    return {
      indent,
      ordered: true,
      startNum: Math.max(1, Number.parseInt(ol[2], 10) || 1),
      content: ol[3],
    };
  }
  return null;
}

function extractYamlFrontmatter(
  lines: string[],
): { frontmatter: MarkdownFrontmatterEntry[]; startIndex: number } {
  if (lines.length < 3 || lines[0].trim() !== '---') {
    return { frontmatter: [], startIndex: 0 };
  }
  const entries: MarkdownFrontmatterEntry[] = [];
  const limit = Math.min(lines.length, 40);
  for (let i = 1; i < limit; i += 1) {
    const trimmed = lines[i].trim();
    if (trimmed === '---' || trimmed === '...') {
      if (entries.length > 0) {
        return { frontmatter: entries, startIndex: i + 1 };
      }
      return { frontmatter: [], startIndex: 0 };
    }
    if (!trimmed || trimmed.startsWith('#')) continue;
    const kv = trimmed.match(/^([A-Za-z0-9_\-.А-Яа-яЁё]+)\s*:\s*(.*)$/);
    if (kv) {
      const val = kv[2].trim().replace(/^["']|["']$/g, '');
      if (val) {
        entries.push({ key: kv[1], value: val });
      }
    }
  }
  return { frontmatter: [], startIndex: 0 };
}

function isBlockBoundary(lines: string[], idx: number): boolean {
  const line = lines[idx];
  const trimmed = line.trim();
  if (!trimmed) return true;
  if (/^\s{0,3}#{1,6}(?:\s|$)/.test(line)) return true;
  if (parseFenceStart(line) !== null) return true;
  if (/^\s{0,3}>/.test(line)) return true;
  if (isHorizontalRuleLine(trimmed)) return true;
  if (parseListLine(line) !== null) return true;
  if (
    idx + 1 < lines.length &&
    line.includes('|') &&
    parseTableDelimiterRow(lines[idx + 1]) !== null
  ) {
    return true;
  }
  return false;
}

interface ParseBudget {
  codeLinesLeft: number;
  listItemsLeft: number;
  tableRowsLeft: number;
  truncated: boolean;
}

function stripTrailingHeadingHashes(raw: string): string {
  const trimmed = raw.trim();
  let end = trimmed.length;
  while (end > 0 && trimmed[end - 1] === '#') {
    end -= 1;
  }
  if (end < trimmed.length && (end === 0 || /\s/.test(trimmed[end - 1]))) {
    return trimmed.slice(0, end).trimEnd();
  }
  return trimmed;
}

function parseBlocksFromLines(
  lines: string[],
  maxBlocks: number,
  budget: ParseBudget,
  depth = 0,
): { blocks: MarkdownBlock[]; truncated: boolean } {
  const blocks: MarkdownBlock[] = [];
  let i = 0;

  while (i < lines.length) {
    if (blocks.length >= maxBlocks || budget.truncated) {
      budget.truncated = true;
      return { blocks, truncated: true };
    }

    const line = lines[i];
    const trimmed = line.trim();
    if (!trimmed) {
      i += 1;
      continue;
    }

    // Fenced code block (bounded by remaining code-line DOM budget)
    const fence = parseFenceStart(line);
    if (fence) {
      const codeLines: string[] = [];
      i += 1;
      const closeRe = new RegExp(`^\\s{0,3}${fence.marker}{${fence.count},}\\s*$`);
      while (i < lines.length && !closeRe.test(lines[i])) {
        if (budget.codeLinesLeft > 0) {
          codeLines.push(lines[i]);
          budget.codeLinesLeft -= 1;
        } else {
          budget.truncated = true;
        }
        i += 1;
      }
      if (i < lines.length) i += 1;
      blocks.push({
        type: 'code',
        lang: fence.lang,
        code: codeLines.join('\n'),
      });
      continue;
    }

    // ATX heading (# .. ######)
    const headingMatch = line.match(/^\s{0,3}(#{1,6})(?:\s+(.*))?$/);
    if (headingMatch) {
      const level = headingMatch[1].length as 1 | 2 | 3 | 4 | 5 | 6;
      const content = stripTrailingHeadingHashes(headingMatch[2] ?? '');
      blocks.push({
        type: 'heading',
        level,
        children: parseMarkdownInline(content),
      });
      i += 1;
      continue;
    }

    // Horizontal rule
    if (isHorizontalRuleLine(trimmed)) {
      blocks.push({ type: 'hr' });
      i += 1;
      continue;
    }

    // Blockquote (with GitHub alert detection)
    if (/^\s{0,3}>/.test(line)) {
      const quoteLines: string[] = [];
      while (i < lines.length && /^\s{0,3}>/.test(lines[i])) {
        quoteLines.push(lines[i].replace(/^\s{0,3}>\s?/, ''));
        i += 1;
      }
      let alert: MarkdownAlertKind | undefined;
      if (quoteLines.length > 0) {
        const alertMatch = quoteLines[0].trim().match(/^\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]$/i);
        if (alertMatch) {
          alert = alertMatch[1].toLowerCase() as MarkdownAlertKind;
          quoteLines.shift();
        }
      }
      const nested =
        depth < 3
          ? parseBlocksFromLines(
              quoteLines,
              Math.max(20, maxBlocks - blocks.length),
              budget,
              depth + 1,
            )
          : {
              blocks: [
                {
                  type: 'paragraph' as const,
                  children: parseMarkdownInline(quoteLines.join(' ')),
                },
              ],
              truncated: false,
            };
      blocks.push({ type: 'blockquote', alert, blocks: nested.blocks });
      continue;
    }

    // GFM Pipe Table (bounded by remaining table-row DOM budget)
    if (i + 1 < lines.length && line.includes('|')) {
      const aligns = parseTableDelimiterRow(lines[i + 1]);
      if (aligns && aligns.length > 0) {
        const rawHeaders = splitTableRow(line);
        const colCount = Math.max(rawHeaders.length, aligns.length);
        const normAligns: Array<'left' | 'center' | 'right'> = Array.from(
          { length: colCount },
          (_, c) => aligns[c] ?? 'left',
        );
        const headers = Array.from({ length: colCount }, (_, c) =>
          parseMarkdownInline(rawHeaders[c] ?? ''),
        );
        const rows: MarkdownInlineNode[][][] = [];
        i += 2;
        while (i < lines.length && lines[i].trim() && lines[i].includes('|')) {
          if (budget.tableRowsLeft > 0) {
            const cells = splitTableRow(lines[i]);
            rows.push(
              Array.from({ length: colCount }, (_, c) => parseMarkdownInline(cells[c] ?? '')),
            );
            budget.tableRowsLeft -= 1;
          } else {
            budget.truncated = true;
          }
          i += 1;
        }
        blocks.push({ type: 'table', headers, aligns: normAligns, rows });
        continue;
      }
    }

    // List (unordered / ordered / GFM task list, bounded by list-item DOM budget)
    const firstList = parseListLine(line);
    if (firstList) {
      const items: MarkdownListItem[] = [];
      const listOrdered = firstList.ordered;
      const listStart = firstList.startNum;
      while (i < lines.length) {
        const parsed = parseListLine(lines[i]);
        if (parsed) {
          // Break into separate list if top-level list type switches
          if (parsed.indent === 0 && parsed.ordered !== listOrdered) {
            break;
          }
          const itemLines = [parsed.content];
          i += 1;
          while (
            i < lines.length &&
            lines[i].trim() !== '' &&
            /^\s{2,}/.test(lines[i]) &&
            parseListLine(lines[i]) === null &&
            parseFenceStart(lines[i]) === null
          ) {
            itemLines.push(lines[i].trim());
            i += 1;
          }
          if (budget.listItemsLeft > 0) {
            items.push({
              indent: parsed.indent,
              ordered: parsed.ordered,
              ...(parsed.checked !== undefined ? { checked: parsed.checked } : {}),
              children: parseMarkdownInline(itemLines.join(' ')),
            });
            budget.listItemsLeft -= 1;
          } else {
            budget.truncated = true;
          }
          continue;
        }
        if (lines[i].trim() === '' && i + 1 < lines.length) {
          const peek = parseListLine(lines[i + 1]);
          if (peek && (peek.indent > 0 || peek.ordered === listOrdered)) {
            i += 1;
            continue;
          }
        }
        break;
      }
      blocks.push({ type: 'list', ordered: listOrdered, start: listStart, items });
      continue;
    }

    // Setext heading underline (Title\n=== or Title\n---)
    if (i + 1 < lines.length) {
      const nextTrim = lines[i + 1].trim();
      if (/^={3,}$/.test(nextTrim)) {
        blocks.push({ type: 'heading', level: 1, children: parseMarkdownInline(trimmed) });
        i += 2;
        continue;
      }
      if (/^-{3,}$/.test(nextTrim) && !line.includes('|')) {
        blocks.push({ type: 'heading', level: 2, children: parseMarkdownInline(trimmed) });
        i += 2;
        continue;
      }
    }

    // Paragraph (join soft-wrapped lines, keep trailing 2-space hard breaks)
    const paraParts: string[] = [];
    while (i < lines.length) {
      const rawLine = lines[i];
      if (paraParts.length > 0 && isBlockBoundary(lines, i)) {
        break;
      }
      const hasHardBreak = / {2,}$/.test(rawLine);
      const cleaned = rawLine.trim();
      if (paraParts.length > 0) {
        const prevEndedBreak = paraParts[paraParts.length - 1].endsWith('\n');
        paraParts.push(prevEndedBreak ? cleaned : ` ${cleaned}`);
      } else {
        paraParts.push(cleaned);
      }
      if (hasHardBreak) {
        paraParts[paraParts.length - 1] += '\n';
      }
      i += 1;
      // Stop before setext underline of a subsequent single-line heading
      if (i < lines.length && (/^={3,}$/.test(lines[i].trim()) || /^-{3,}$/.test(lines[i].trim()))) {
        break;
      }
    }
    const paraText = paraParts.join('').replace(/\n+$/, '');
    if (paraText) {
      blocks.push({
        type: 'paragraph',
        children: parseMarkdownInline(paraText),
      });
    }
  }

  return { blocks, truncated: budget.truncated };
}

export function parseMarkdownDocument(
  source: string,
  maxBlocks = MARKDOWN_MAX_BLOCKS,
): MarkdownDocumentAst {
  const inputTruncated = source.length > MARKDOWN_MAX_INPUT_CHARS;
  const boundedSource = inputTruncated ? source.slice(0, MARKDOWN_MAX_INPUT_CHARS) : source;
  const normalized = boundedSource.replace(/\r\n?/g, '\n');
  const lines = normalized.split('\n');
  const { frontmatter, startIndex } = extractYamlFrontmatter(lines);
  const bodyLines = startIndex > 0 ? lines.slice(startIndex) : lines;
  const budget: ParseBudget = {
    codeLinesLeft: MARKDOWN_MAX_CODE_LINES,
    listItemsLeft: MARKDOWN_MAX_LIST_ITEMS,
    tableRowsLeft: MARKDOWN_MAX_TABLE_ROWS,
    truncated: inputTruncated,
  };
  const { blocks, truncated } = parseBlocksFromLines(bodyLines, maxBlocks, budget);
  return { frontmatter, blocks, truncated: truncated || inputTruncated };
}

const ALERT_LABELS_RU: Record<MarkdownAlertKind, string> = {
  note: 'Заметка',
  tip: 'Совет',
  important: 'Важно',
  warning: 'Внимание',
  caution: 'Осторожно',
};

function renderInlineNodes(
  nodes: readonly MarkdownInlineNode[],
  onOpenExternalUrl?: (url: string) => void,
  keyPrefix = 'in',
): React.ReactNode {
  return nodes.map((node, idx) => {
    const key = `${keyPrefix}-${idx}`;
    switch (node.type) {
      case 'text':
        return <React.Fragment key={key}>{node.text}</React.Fragment>;
      case 'br':
        return <br key={key} />;
      case 'code':
        return (
          <code key={key} className="exp-md-inline-code exp-mono">
            {node.text}
          </code>
        );
      case 'strong':
        return (
          <strong key={key} className="exp-md-strong">
            {renderInlineNodes(node.children, onOpenExternalUrl, key)}
          </strong>
        );
      case 'em':
        return (
          <em key={key} className="exp-md-em">
            {renderInlineNodes(node.children, onOpenExternalUrl, key)}
          </em>
        );
      case 'del':
        return (
          <del key={key} className="exp-md-del">
            {renderInlineNodes(node.children, onOpenExternalUrl, key)}
          </del>
        );
      case 'image':
        return (
          <span key={key} className="exp-md-img-chip" title={node.src || node.alt}>
            {node.alt}
          </span>
        );
      case 'link':
        return (
          <a
            key={key}
            href={node.href}
            className="exp-md-link"
            title={node.href}
            rel="noopener noreferrer"
            onMouseDown={(e) => {
              if (e.button === 1) {
                e.preventDefault();
              }
            }}
            onAuxClick={(e) => {
              if (e.button === 1) {
                e.preventDefault();
                e.stopPropagation();
                onOpenExternalUrl?.(node.href);
              }
            }}
            onClick={(e) => {
              e.preventDefault();
              e.stopPropagation();
              onOpenExternalUrl?.(node.href);
            }}
          >
            {renderInlineNodes(node.children, onOpenExternalUrl, key)}
          </a>
        );
    }
  });
}

function renderCodeBlock(code: string, lang: string, key: string, compact: boolean): React.ReactNode {
  const tokenized = tokenizeCodeLines(code, lang || null);
  return (
    <div key={key} className={`exp-md-code-block${compact ? ' is-compact' : ''}`}>
      {lang && !compact && <div className="exp-md-code-lang exp-mono">{lang}</div>}
      <pre className="exp-md-pre exp-mono">
        {tokenized.map((line) => (
          <div key={line.lineNumber} className="exp-md-code-line">
            {line.tokens.length === 0
              ? ' '
              : line.tokens.map((tok, i) => (
                  <span key={i} className={`exp-ql-tok-${tok.kind}`}>
                    {tok.text}
                  </span>
                ))}
          </div>
        ))}
      </pre>
    </div>
  );
}

function renderMarkdownBlocks(
  blocks: readonly MarkdownBlock[],
  compact: boolean,
  onOpenExternalUrl?: (url: string) => void,
  keyPrefix = 'blk',
): React.ReactNode {
  return blocks.map((block, idx) => {
    const key = `${keyPrefix}-${idx}`;
    switch (block.type) {
      case 'heading': {
        const Tag = `h${block.level}` as 'h1' | 'h2' | 'h3' | 'h4' | 'h5' | 'h6';
        return (
          <Tag key={key} className={`exp-md-h exp-md-h${block.level}`}>
            {renderInlineNodes(block.children, onOpenExternalUrl, key)}
          </Tag>
        );
      }
      case 'paragraph':
        return (
          <p key={key} className="exp-md-p">
            {renderInlineNodes(block.children, onOpenExternalUrl, key)}
          </p>
        );
      case 'hr':
        return <hr key={key} className="exp-md-hr" />;
      case 'code':
        return renderCodeBlock(block.code, block.lang, key, compact);
      case 'blockquote':
        return (
          <blockquote
            key={key}
            className={`exp-md-quote${block.alert ? ` is-alert is-alert-${block.alert}` : ''}`}
          >
            {block.alert && (
              <div className="exp-md-alert-title">{ALERT_LABELS_RU[block.alert]}</div>
            )}
            {renderMarkdownBlocks(block.blocks, compact, onOpenExternalUrl, key)}
          </blockquote>
        );
      case 'list': {
        const ListTag = block.ordered ? 'ol' : 'ul';
        return (
          <ListTag
            key={key}
            className={`exp-md-list${block.ordered ? ' is-ordered' : ' is-unordered'}`}
            start={block.ordered && block.start !== 1 ? block.start : undefined}
          >
            {block.items.map((item, itemIdx) => {
              const isTask = item.checked !== undefined;
              return (
                <li
                  key={`${key}-li-${itemIdx}`}
                  className={`exp-md-li${isTask ? ' is-task' : ''}${item.checked ? ' is-checked' : ''}`}
                  style={
                    item.indent > 0
                      ? ({ '--md-indent': item.indent } as React.CSSProperties)
                      : undefined
                  }
                >
                  {isTask && (
                    <span
                      className={`exp-md-checkbox${item.checked ? ' is-checked' : ''}`}
                      aria-hidden="true"
                    >
                      {item.checked && (
                        <svg viewBox="0 0 12 12" width="10" height="10" fill="none">
                          <path
                            d="M2.5 6.2L5 8.7L9.6 3.5"
                            stroke="currentColor"
                            strokeWidth="1.8"
                            strokeLinecap="round"
                            strokeLinejoin="round"
                          />
                        </svg>
                      )}
                    </span>
                  )}
                  <span className="exp-md-li-body">
                    {renderInlineNodes(item.children, onOpenExternalUrl, `${key}-li-${itemIdx}`)}
                  </span>
                </li>
              );
            })}
          </ListTag>
        );
      }
      case 'table':
        return (
          <div key={key} className="exp-md-table-wrap">
            <table className="exp-md-table">
              <thead>
                <tr>
                  {block.headers.map((head, cIdx) => (
                    <th key={`${key}-th-${cIdx}`} style={{ textAlign: block.aligns[cIdx] }}>
                      {renderInlineNodes(head, onOpenExternalUrl, `${key}-th-${cIdx}`)}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {block.rows.map((row, rIdx) => (
                  <tr key={`${key}-tr-${rIdx}`}>
                    {row.map((cell, cIdx) => (
                      <td
                        key={`${key}-td-${rIdx}-${cIdx}`}
                        style={{ textAlign: block.aligns[cIdx] }}
                      >
                        {renderInlineNodes(cell, onOpenExternalUrl, `${key}-td-${rIdx}-${cIdx}`)}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        );
    }
  });
}

export interface MarkdownPreviewProps {
  content: string;
  compact?: boolean;
  onOpenExternalUrl?: (url: string) => void;
}

export const MarkdownPreview: React.FC<MarkdownPreviewProps> = ({
  content,
  compact = false,
  onOpenExternalUrl,
}) => {
  const maxBlocks = compact ? MARKDOWN_COMPACT_MAX_BLOCKS : MARKDOWN_MAX_BLOCKS;
  const ast = useMemo(() => parseMarkdownDocument(content, maxBlocks), [content, maxBlocks]);

  const hasVisibleBody = ast.blocks.length > 0 || (!compact && ast.frontmatter.length > 0);

  return (
    <div
      className={`exp-md-doc${compact ? ' is-compact' : ''}`}
      data-md-rendered="true"
      data-md-compact={compact ? 'true' : 'false'}
    >
      {!compact && ast.frontmatter.length > 0 && (
        <div className="exp-md-frontmatter" aria-label="Метаданные документа">
          {ast.frontmatter.slice(0, 8).map((entry, idx) => (
            <span key={`${entry.key}-${idx}`} className="exp-md-fm-chip">
              <span className="exp-md-fm-key">{entry.key}</span>
              <span className="exp-md-fm-val">{entry.value}</span>
            </span>
          ))}
        </div>
      )}

      {hasVisibleBody ? (
        renderMarkdownBlocks(ast.blocks, compact, onOpenExternalUrl)
      ) : (
        <p className="exp-md-empty">Пустой документ Markdown</p>
      )}

      {ast.truncated && !compact && (
        <div className="exp-md-trunc-note exp-mono">
          Показаны первые {maxBlocks} блоков документа. Переключитесь в «Исходник» для просмотра всего файла.
        </div>
      )}
    </div>
  );
};
