import { expect, test } from 'vitest';

// @ts-expect-error -- a plain script without types
import { definedTokens, lintTokens } from '../scripts/token-lint.mjs';

const lint = lintTokens as (file: string, source: string, known: Set<string>) => { problem: string }[];
const known = (definedTokens as (text: string) => Set<string>)(
  ':root { --color-ink: #000; --space-1: 4px; }',
);
const problems = (file: string, source: string) => lint(file, source, known).map(({ problem }) => problem);

test.each([
  ['color: #fff;', 'raw colour'],
  ['background: rgb(0 0 0 / 50%);', 'raw colour'],
  ['border: 0 solid red;', 'named colour'],
  ['padding: 12px;', 'raw size or duration'],
  ['margin: 0 -1.5rem;', 'raw size or duration'],
  ['transition: opacity 200ms;', 'raw size or duration'],
  ['color: var(--color-typo);', '--color-typo is not defined'],
])('css: %s', (declaration, problem) => {
  expect(problems('a.css', `.a {\n  ${declaration}\n}`)).toEqual([problem]);
  expect(problems('a.css', `.a { ${declaration} }`)).toEqual([problem]);
});

test.each([
  'color: var(--color-ink);',
  'margin: 0 auto;',
  'width: 100%;',
  'flex: 1 1 0;',
  'background: transparent;',
  'white-space: nowrap;',
  'padding: calc(var(--space-1) * 2);',
  '/* 12px #fff */',
])('css is fine: %s', (declaration) => {
  expect(problems('a.css', `.a:hover {\n  ${declaration}\n}\n@media (min-width: 600px) {\n}`)).toEqual([]);
});

test('typescript', () => {
  expect(problems('a.tsx', `const c = '#ff0000';`)).toEqual(['raw colour']);
  expect(problems('a.tsx', `<p style={{ width: 4 }} />`)).toEqual(['raw number in a style']);
  expect(problems('a.tsx', `const w = "12px";`)).toEqual(['raw size or duration']);
  expect(problems('a.tsx', `<p style={{ '--level': level }}>#1 for 12px</p> // #fff`)).toEqual([]);
});
