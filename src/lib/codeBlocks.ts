// Code blocks in the message editor: which language a block holds, its colours and its formatting.
// highlight.js and Prettier load on first use of a code block, so start-up does not carry them.
// Colours are written as inline styles: the sent HTML needs no stylesheet and no classes.
import type { HLJSApi } from 'highlight.js';

export interface CodeLanguage {
  id: string;
  label: string;
  /** Prettier parser, where Prettier can format the language. */
  parser?: string;
}

/** Plain text, always offered and never coloured. */
export const PLAIN = 'plaintext';

export const LANGUAGES: CodeLanguage[] = [
  { id: 'json', label: 'JSON', parser: 'json' },
  { id: 'xml', label: 'XML/HTML', parser: 'html' },
  { id: 'css', label: 'CSS', parser: 'css' },
  { id: 'javascript', label: 'JavaScript', parser: 'babel' },
  { id: 'typescript', label: 'TypeScript', parser: 'typescript' },
  { id: 'csharp', label: 'C#' },
  { id: 'python', label: 'Python' },
  { id: 'rust', label: 'Rust' },
  { id: 'java', label: 'Java' },
  { id: 'cpp', label: 'C/C++' },
  { id: 'go', label: 'Go' },
  { id: 'sql', label: 'SQL' },
  { id: 'powershell', label: 'PowerShell' },
  { id: 'bash', label: 'Bash' },
  { id: 'yaml', label: 'YAML', parser: 'yaml' },
  { id: 'ini', label: 'INI/TOML' },
  { id: 'markdown', label: 'Markdown', parser: 'markdown' },
  { id: 'diff', label: 'Diff' },
];

export function canFormat(lang: string): boolean {
  return !!LANGUAGES.find((l) => l.id === lang)?.parser;
}

let hljsLoad: Promise<HLJSApi> | null = null;

function loadHljs(): Promise<HLJSApi> {
  hljsLoad ??= (async () => {
    const hljs = (await import('highlight.js/lib/core')).default;
    const langs = await Promise.all([
      import('highlight.js/lib/languages/json'), import('highlight.js/lib/languages/xml'),
      import('highlight.js/lib/languages/css'), import('highlight.js/lib/languages/javascript'),
      import('highlight.js/lib/languages/typescript'), import('highlight.js/lib/languages/csharp'),
      import('highlight.js/lib/languages/python'), import('highlight.js/lib/languages/rust'),
      import('highlight.js/lib/languages/java'), import('highlight.js/lib/languages/cpp'),
      import('highlight.js/lib/languages/go'), import('highlight.js/lib/languages/sql'),
      import('highlight.js/lib/languages/powershell'), import('highlight.js/lib/languages/bash'),
      import('highlight.js/lib/languages/yaml'), import('highlight.js/lib/languages/ini'),
      import('highlight.js/lib/languages/markdown'), import('highlight.js/lib/languages/diff'),
    ]);
    LANGUAGES.forEach((l, i) => hljs.registerLanguage(l.id, langs[i].default));
    return hljs;
  })().catch((e) => { hljsLoad = null; throw e; }); // a failed load is tried again next time
  return hljsLoad;
}

/** The most likely language of a piece of code, or plain text when nothing fits well. */
export async function detectLanguage(code: string): Promise<string> {
  if (!code.trim()) return PLAIN;
  const hljs = await loadHljs();
  const result = hljs.highlightAuto(code, LANGUAGES.map((l) => l.id));
  return result.language && result.relevance >= 3 ? result.language : PLAIN;
}

// A light theme in the manner of GitHub's, keyed by highlight.js scope.
const SCOPE_STYLES: Record<string, string> = {
  keyword: 'color:#cf222e', 'meta keyword': 'color:#cf222e', built_in: 'color:#953800', type: 'color:#953800',
  literal: 'color:#0550ae', number: 'color:#0550ae', operator: 'color:#0550ae', symbol: 'color:#0550ae',
  attr: 'color:#0550ae', attribute: 'color:#0550ae', property: 'color:#0550ae', variable: 'color:#953800',
  string: 'color:#0a3069', regexp: 'color:#0a3069', char: 'color:#0a3069',
  comment: 'color:#6e7781;font-style:italic', doc: 'color:#6e7781;font-style:italic', quote: 'color:#6e7781',
  title: 'color:#8250df', function: 'color:#8250df', class: 'color:#8250df', params: 'color:#24292f',
  tag: 'color:#116329', name: 'color:#116329', 'selector-tag': 'color:#116329', 'selector-class': 'color:#6639ba',
  'selector-id': 'color:#6639ba', 'selector-attr': 'color:#0550ae', 'selector-pseudo': 'color:#6639ba',
  meta: 'color:#0550ae', section: 'color:#0550ae;font-weight:bold', bullet: 'color:#953800',
  emphasis: 'font-style:italic', strong: 'font-weight:bold', link: 'color:#0a3069;text-decoration:underline',
  addition: 'color:#116329;background-color:#dafbe1', deletion: 'color:#82071e;background-color:#ffebe9',
  subst: 'color:#24292f', template: 'color:#cf222e',
};

function styleFor(classes: string): string {
  const names = classes.split(/\s+/).filter((c) => c.startsWith('hljs-')).map((c) => c.slice(5).replace(/_+$/, ''));
  for (const n of names) if (SCOPE_STYLES[n]) return SCOPE_STYLES[n];
  return '';
}

function escapeText(text: string): string {
  return text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

/** The code as coloured HTML for the inside of a `<pre>`: escaped text and styled spans only. */
export async function highlightCode(code: string, lang: string): Promise<string> {
  if (lang === PLAIN || !LANGUAGES.some((l) => l.id === lang)) return escapeText(code);
  const hljs = await loadHljs();
  const html = hljs.highlight(code, { language: lang, ignoreIllegals: true }).value;
  return html.replace(/<span class="([^"]*)">/g, (_, classes: string) => {
    const style = styleFor(classes);
    return style ? `<span style="${style}">` : '<span>';
  });
}

let prettierLoad: Promise<{ format: (code: string, opts: object) => Promise<string>; plugins: object[] }> | null = null;

function loadPrettier() {
  prettierLoad ??= (async () => {
    const [prettier, ...plugins] = await Promise.all([
      import('prettier/standalone'), import('prettier/plugins/babel'), import('prettier/plugins/estree'),
      import('prettier/plugins/typescript'), import('prettier/plugins/postcss'), import('prettier/plugins/html'),
      import('prettier/plugins/markdown'), import('prettier/plugins/yaml'),
    ]);
    return { format: prettier.format, plugins: plugins.map((p) => p.default ?? p) };
  })().catch((e) => { prettierLoad = null; throw e; });
  return prettierLoad;
}

/** The code reformatted; throws when the language has no formatter or the code does not parse. */
export async function formatCode(code: string, lang: string): Promise<string> {
  const parser = LANGUAGES.find((l) => l.id === lang)?.parser;
  if (!parser) throw new Error('no formatter');
  const { format, plugins } = await loadPrettier();
  return (await format(code, { parser, plugins })).replace(/\n+$/, '');
}
