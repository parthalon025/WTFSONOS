// Stops private data from reaching this public repository: home addresses, speaker ids, hardware
// addresses, e-mail addresses and Windows user names, in files and in commits not pushed yet.
//
// Words nobody else can guess, such as room names, go one per line into a file outside git: put its
// path in WTFSONOS_PRIVATE_WORDS, or name it local/private-words.txt.
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const ALLOWED_ADDRESSES = [
  /^127\./,
  /^0\.0\.0\.0$/,
  /^255\.255\.255\.255$/,
  /^239\.255\.255\.250$/, // SSDP multicast
  /^(192\.0\.2|198\.51\.100|203\.0\.113)\./, // reserved for documentation
  /^1\.0\.0\.0$/, // the fake speakers' hardware version
];
const ALLOWED_EMAIL = /@(example\.(com|org)|anthropic\.com|users\.noreply\.github\.com)$|^git@github\.com$/i;

const RULES = [
  {
    name: 'IP address',
    pattern: /(?<![\d.])(?:\d{1,3}\.){3}\d{1,3}(?![\d.])/g,
    allowed: (text) =>
      ALLOWED_ADDRESSES.some((allowed) => allowed.test(text)) || text.split('.').some((part) => part > 255),
  },
  { name: 'link-local address', pattern: /\bfe80:[0-9a-f:]+/gi },
  { name: 'speaker id', pattern: /RINCON_[0-9A-F]{8,}/gi, allowed: (text) => /^RINCON_FAKE/.test(text) },
  { name: 'hardware address', pattern: /\b(?:[0-9a-f]{2}[:-]){5}[0-9a-f]{2}\b/gi },
  {
    name: 'e-mail address',
    pattern: /[\w.+-]+@[\w-]+(?:\.[\w-]+)*\.[a-z]{2,}\b/gi,
    allowed: (text) => ALLOWED_EMAIL.test(text),
  },
  {
    name: 'Windows user name',
    pattern: /[\\/]Users[\\/]+[\w.-]+/gi,
    allowed: (text) => /[\\/](you|public|default)$/i.test(text),
  },
];

/** Lists what commits added. A merge shows what is in none of its parents, and git leaves it out unless asked. */
export const PATCHES = [
  ...['log', '-p', '--diff-merges=dense-combined', '--format=commit %h', '--unified=0'],
  ...['--no-color', '--no-ext-diff', '--no-textconv'],
];

/** Returns `{ line, name }` for each finding. The private text itself is never printed. */
export function scan(text, words = []) {
  const escaped = words.map((word) => word.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
  const rules = words.length
    ? [...RULES, { name: 'private word', pattern: new RegExp(`(?<!\\w)(?:${escaped.join('|')})(?!\\w)`, 'gi') }]
    : RULES;
  return text.split('\n').flatMap((line, index) =>
    rules.flatMap(({ name, pattern, allowed }) =>
      [...line.matchAll(pattern)].filter(([found]) => !allowed?.(found)).map(() => ({ line: index + 1, name })),
    ),
  );
}

/**
 * The added lines of `git log -p`, each with its commit and file. The patch of a merge has one column
 * of signs for each parent, and a hunk of it starts with one `@` more than it has columns.
 */
export function scanPatch(patch, words = []) {
  let commit = '';
  let file = '';
  let columns = 0; // 0 outside a hunk, where `+++` names a file and is not an added line.
  const findings = [];
  for (const line of patch.split('\n')) {
    const hunk = /^@@+(?= )/.exec(line);
    if (hunk) columns = hunk[0].length - 1;
    else if (/^(commit|diff) /.test(line)) {
      columns = 0;
      if (line.startsWith('commit ')) commit = line.slice(7);
    } else if (columns === 0) {
      if (line.startsWith('+++ ')) file = line.slice(4).replace(/^b\//, '');
    } else if (line.slice(0, columns).includes('+')) {
      const added = scan(line.slice(columns), words);
      findings.push(...added.map(({ name }) => ({ where: `commit ${commit}, ${file}`, name })));
    }
  }
  return findings;
}

function main() {
  process.chdir(fileURLToPath(new URL('..', import.meta.url)));
  const git = (...args) => execFileSync('git', args, { encoding: 'utf8', maxBuffer: 1 << 28 });

  const wordFile = process.env.WTFSONOS_PRIVATE_WORDS ?? 'local/private-words.txt';
  const words = existsSync(wordFile)
    ? readFileSync(wordFile, 'utf8').split(/\r?\n/).map((word) => word.trim()).filter(Boolean)
    : [];

  const files = git('ls-files', '-z', '--cached', '--others', '--exclude-standard').split('\0');
  const findings = files
    .filter((file) => file && existsSync(file))
    .flatMap((file) => {
      const text = readFileSync(file, 'latin1').includes('\0') ? '' : readFileSync(file, 'utf8');
      return [...scan(text, words), ...scan(file, words)].map((found) => ({ where: `${file}:${found.line}`, ...found }));
    });
  for (const commit of git('log', '--format=%H%n%an %ae %cn %ce%n%B%x00', 'HEAD', '--not', '--remotes').split('\0')) {
    const [id, ...message] = commit.trim().split('\n');
    findings.push(...scan(message.join('\n'), words).map(({ name }) => ({ where: `commit ${id.slice(0, 8)}`, name })));
  }

  // What a commit added stays public even when a later one took it out again.
  const added = git(...PATCHES, 'HEAD', '--not', '--remotes');
  findings.push(...scanPatch(added, words));

  for (const { where, name } of findings) console.error(`${where}: ${name}`);
  if (findings.length > 0) process.exit(1);
  const extra = words.length ? `${words.length} private words` : `no word list at ${wordFile}`;
  console.log(`Private-data scan: ${files.length - 1} files, nothing found (${extra}).`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main();
