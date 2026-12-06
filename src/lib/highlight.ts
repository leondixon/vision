import hljs from 'highlight.js/lib/core';
import rust from 'highlight.js/lib/languages/rust';
import typescript from 'highlight.js/lib/languages/typescript';
import javascript from 'highlight.js/lib/languages/javascript';
import xml from 'highlight.js/lib/languages/xml';
import css from 'highlight.js/lib/languages/css';
import scss from 'highlight.js/lib/languages/scss';
import json from 'highlight.js/lib/languages/json';
import python from 'highlight.js/lib/languages/python';
import go from 'highlight.js/lib/languages/go';
import swift from 'highlight.js/lib/languages/swift';
import kotlin from 'highlight.js/lib/languages/kotlin';
import java from 'highlight.js/lib/languages/java';
import ruby from 'highlight.js/lib/languages/ruby';
import sql from 'highlight.js/lib/languages/sql';
import bash from 'highlight.js/lib/languages/bash';
import yaml from 'highlight.js/lib/languages/yaml';
import ini from 'highlight.js/lib/languages/ini';
import markdown from 'highlight.js/lib/languages/markdown';
import c from 'highlight.js/lib/languages/c';
import cpp from 'highlight.js/lib/languages/cpp';
import csharp from 'highlight.js/lib/languages/csharp';
import php from 'highlight.js/lib/languages/php';
import dockerfile from 'highlight.js/lib/languages/dockerfile';
import graphql from 'highlight.js/lib/languages/graphql';

hljs.registerLanguage('rust', rust);
hljs.registerLanguage('typescript', typescript);
hljs.registerLanguage('javascript', javascript);
hljs.registerLanguage('xml', xml);
hljs.registerLanguage('css', css);
hljs.registerLanguage('scss', scss);
hljs.registerLanguage('json', json);
hljs.registerLanguage('python', python);
hljs.registerLanguage('go', go);
hljs.registerLanguage('swift', swift);
hljs.registerLanguage('kotlin', kotlin);
hljs.registerLanguage('java', java);
hljs.registerLanguage('ruby', ruby);
hljs.registerLanguage('sql', sql);
hljs.registerLanguage('bash', bash);
hljs.registerLanguage('yaml', yaml);
hljs.registerLanguage('ini', ini);
hljs.registerLanguage('markdown', markdown);
hljs.registerLanguage('c', c);
hljs.registerLanguage('cpp', cpp);
hljs.registerLanguage('csharp', csharp);
hljs.registerLanguage('php', php);
hljs.registerLanguage('dockerfile', dockerfile);
hljs.registerLanguage('graphql', graphql);

const MAX_CACHE_ENTRIES = 8000;
const MAX_LINE_LEN = 1200;
const highlightCache = new Map<string, string>();

const EXT_TO_LANG: Record<string, string> = {
  rs: 'rust',
  ts: 'typescript',
  mts: 'typescript',
  cts: 'typescript',
  tsx: 'typescript',
  js: 'javascript',
  mjs: 'javascript',
  cjs: 'javascript',
  jsx: 'javascript',
  svelte: 'svelte',
  html: 'xml',
  htm: 'xml',
  xml: 'xml',
  svg: 'xml',
  vue: 'xml',
  css: 'css',
  scss: 'scss',
  sass: 'scss',
  json: 'json',
  jsonl: 'json',
  py: 'python',
  pyi: 'python',
  go: 'go',
  swift: 'swift',
  kt: 'kotlin',
  kts: 'kotlin',
  java: 'java',
  rb: 'ruby',
  rake: 'ruby',
  sql: 'sql',
  sh: 'bash',
  bash: 'bash',
  zsh: 'bash',
  yml: 'yaml',
  yaml: 'yaml',
  toml: 'ini',
  ini: 'ini',
  cfg: 'ini',
  conf: 'ini',
  env: 'bash',
  md: 'markdown',
  mdx: 'markdown',
  markdown: 'markdown',
  c: 'c',
  h: 'c',
  cpp: 'cpp',
  cc: 'cpp',
  cxx: 'cpp',
  hpp: 'cpp',
  hh: 'cpp',
  cs: 'csharp',
  php: 'php',
  graphql: 'graphql',
  gql: 'graphql'
};

export function escapeDiffHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

export function detectLanguageFromPath(filePath: string): string | null {
  const base = filePath.split('/').pop() ?? filePath;
  const lowerBase = base.toLowerCase();
  if (lowerBase === 'dockerfile' || lowerBase.startsWith('dockerfile.')) {
    return 'dockerfile';
  }
  if (lowerBase === 'makefile' || lowerBase === 'gnumakefile') {
    return 'bash';
  }
  const dotIdx = lowerBase.lastIndexOf('.');
  if (dotIdx < 0 || dotIdx === lowerBase.length - 1) return null;
  const ext = lowerBase.slice(dotIdx + 1);
  return EXT_TO_LANG[ext] ?? null;
}

function pickSvelteLineLang(trimmed: string): 'xml' | 'css' | 'typescript' {
  if (
    trimmed.startsWith('<') ||
    trimmed.startsWith('{#') ||
    trimmed.startsWith('{/') ||
    trimmed.startsWith('{:') ||
    trimmed.startsWith('{@') ||
    trimmed.startsWith('<!--') ||
    trimmed.startsWith('-->') ||
    trimmed.endsWith('/>')
  ) {
    return 'xml';
  }
  if (
    /^\s*[.#@:][\w-]*.*\{?\s*$/.test(trimmed) ||
    /^[a-z-]+\s*:\s*[^=][^;]*;?\s*$/.test(trimmed) ||
    /^--[\w-]+\s*:/.test(trimmed)
  ) {
    return 'css';
  }
  return 'typescript';
}

export function highlightDiffLine(text: string, lang: string | null): string {
  if (!text) return '';
  if (!lang || text.length > MAX_LINE_LEN) {
    return escapeDiffHtml(text);
  }

  const cacheKey = `${lang}\0${text}`;
  const cached = highlightCache.get(cacheKey);
  if (cached !== undefined) return cached;

  const trimmed = text.trimStart();
  let html: string;

  // Preserve C/JS/Rust multi-line block comment continuation lines cleanly
  if (
    trimmed.startsWith('/*') ||
    trimmed.startsWith('*/') ||
    /^\*(?:\s|$|\/)/.test(trimmed)
  ) {
    html = `<span class="hljs-comment">${escapeDiffHtml(text)}</span>`;
  } else {
    const targetLang = lang === 'svelte' ? pickSvelteLineLang(trimmed) : lang;
    try {
      html = hljs.highlight(text, { language: targetLang, ignoreIllegals: true }).value;
    } catch {
      html = escapeDiffHtml(text);
    }
  }

  if (highlightCache.size >= MAX_CACHE_ENTRIES) {
    highlightCache.clear();
  }
  highlightCache.set(cacheKey, html);
  return html;
}
