// Rejects raw colours, sizes and durations outside src/styles/tokens.css, and unknown tokens.
import { globSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const TOKENS = 'src/styles/tokens.css';
/** Pretend data and generated types style nothing. */
const SKIP = [TOKENS, 'src/contract/'];

const COLOUR = /#[0-9a-f]{3,8}\b|\b(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color)\(/i;
const NAMED_COLOUR =
  /\b(?:black|white|gr[ae]y|silver|red|maroon|orange|yellow|olive|lime|green|teal|cyan|aqua|blue|navy|purple|magenta|fuchsia|pink|brown|gold|beige|ivory|tomato|coral|crimson|indigo|violet)\b/i;
const COLOUR_PROPERTY = /color|background|border|outline|fill|stroke|shadow|decoration/i;
const SIZE = /(?<![\w#-])-?(?!0(?:px|rem|em)?\b)\d*\.?\d+(?:px|rem|em|pt|vw|vh|vmin|vmax|ch|ms|s)\b/i;

/** Blanks out comments but keeps line numbers. */
const withoutComments = (text) =>
  text.replace(/\/\*[\s\S]*?\*\/|(?<![:'"`\w/])\/\/.*$/gm, (c) => c.replace(/[^\n]/g, ' '));

export const definedTokens = (text) =>
  new Set([...withoutComments(text).matchAll(/(--[\w-]+)['"]?\s*:/g)].map((match) => match[1]));

/** Returns `{ line, problem }` for every raw value in a file. */
export function lintTokens(file, source, known) {
  const problems = [];
  const css = file.endsWith('.css');
  withoutComments(source)
    .split('\n')
    .forEach((text, index) => {
      const report = (problem) => problems.push({ line: index + 1, problem });
      for (const [, name] of text.matchAll(/var\(\s*(--[\w-]+)/g)) {
        if (!known.has(name)) report(`${name} is not defined`);
      }
      // Custom properties do not work in the condition of a media or container query.
      if (css && /^\s*@(media|container|import)\b/.test(text)) return;

      if (css) {
        const [, property, value] = /^\s*(?:[^{}]*\{)?\s*([\w-]+)\s*:\s*([^;{}]+)/.exec(text) ?? [
          null,
          '',
          text,
        ];
        const plain = value.replace(/var\([^)]*\)|url\([^)]*\)|"[^"]*"|'[^']*'/g, '');
        if (/^\s*[^:]*\{\s*$/.test(text)) return;
        if (COLOUR.test(plain)) report('raw colour');
        else if (COLOUR_PROPERTY.test(property) && NAMED_COLOUR.test(plain)) report('named colour');
        if (SIZE.test(plain)) report('raw size or duration');
        return;
      }
      for (const [, literal] of text
        .matchAll(/(?:'([^']*)'|"([^"]*)"|`([^`]*)`)/g)
        .map((m) => [0, m[1] ?? m[2] ?? m[3]])) {
        if (/^#[0-9a-f]{3,8}$/i.test(literal) || /\b(?:rgba?|hsla?|oklch)\(/i.test(literal))
          report('raw colour');
        else if (/^-?\d*\.?\d+(?:px|rem|em|ms|s)$/.test(literal)) report('raw size or duration');
      }
      if (/style=\{\{[^}]*:\s*-?(?!0\b)\d/.test(text)) report('raw number in a style');
    });
  return problems;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  process.chdir(fileURLToPath(new URL('..', import.meta.url)));
  const files = globSync('src/**/*.{css,ts,tsx}').map((file) => file.replaceAll('\\', '/'));
  const sources = new Map(files.map((file) => [file, readFileSync(file, 'utf8')]));
  const known = new Set([...sources.values()].flatMap((text) => [...definedTokens(text)]));
  let count = 0;
  for (const [file, source] of sources) {
    if (SKIP.some((skipped) => file.startsWith(skipped))) continue;
    for (const { line, problem } of lintTokens(file, source, known)) {
      console.error(`ui/${file}:${line}: ${problem}. Use a token from ${TOKENS}.`);
      count += 1;
    }
  }
  if (count > 0) process.exit(1);
  console.log(`Token lint: ${files.length} files, no raw values.`);
}
