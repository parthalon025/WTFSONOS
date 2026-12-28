// Writes THIRD-PARTY-LICENSES.txt, which is installed with the program, from the packages built into
// it. Needs `npm ci` in ui/.
//
//   node src-tauri/installer/licenses.mjs           rewrite the file
//   node src-tauri/installer/licenses.mjs --check   fail when it is out of date
import { execFileSync } from 'node:child_process';
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../..', import.meta.url));
const output = path.join(root, 'THIRD-PARTY-LICENSES.txt');
const LICENCE_FILE = /^(licen[cs]e|copying|copyright|notice|unlicense)/i;

// For the packages that ship no licence file. `$AUTHORS` becomes the authors the package names.
const STANDARD = {
  MIT: `Copyright (c) $AUTHORS

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
associated documentation files (the "Software"), to deal in the Software without restriction,
including without limitation the rights to use, copy, modify, merge, publish, distribute,
sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial
portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT
NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT
OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.`,
  'BSD-3-Clause': `Copyright (c) $AUTHORS

Redistribution and use in source and binary forms, with or without modification, are permitted
provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this list of conditions
   and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions
   and the following disclaimer in the documentation and/or other materials provided with the
   distribution.
3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse
   or promote products derived from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR
IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND
FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR
CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER
IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT
OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.`,
};

/** The licence files a package ships, as `{ file, text }`. */
function licenceTexts(folder, named) {
  const files = readdirSync(folder, { withFileTypes: true })
    .filter((entry) => entry.isFile() && LICENCE_FILE.test(entry.name))
    .map((entry) => entry.name);
  if (named && !files.includes(named) && existsSync(path.join(folder, named))) files.push(named);
  return files.sort().map((file) => ({ file, text: clean(readFileSync(path.join(folder, file), 'utf8')) }));
}

/** Same text on every machine, and no e-mail addresses in this public repository. */
function clean(text) {
  return text
    .replace(/\r\n?/g, '\n')
    .replace(/ ?<[^<>\s]*@[^<>\s]*>/g, '')
    .replace(/[\w.+-]+@[\w-]+(\.[\w-]+)+/g, '(address removed)')
    .replace(/[ \t]+$/gm, '')
    .trim();
}

/** Crates linked into the Windows program: its normal dependencies, not test or build ones. */
function crates() {
  const metadata = JSON.parse(
    execFileSync(
      'cargo',
      ['metadata', '--format-version=1', '--locked', '--filter-platform=x86_64-pc-windows-msvc'],
      { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 },
    ),
  );
  const packages = new Map(metadata.packages.map((p) => [p.id, p]));
  const nodes = new Map(metadata.resolve.nodes.map((n) => [n.id, n]));
  const seen = new Set();
  const queue = [metadata.packages.find((p) => p.name === 'wtfsonos' && p.source === null).id];
  while (queue.length > 0) {
    const id = queue.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    for (const dependency of nodes.get(id).deps) {
      if (dependency.dep_kinds.some(({ kind }) => kind === null)) queue.push(dependency.pkg);
    }
  }
  return [...seen]
    .map((id) => packages.get(id))
    .filter((p) => p.source !== null)
    .map((p) => ({
      name: p.name,
      version: p.version,
      licence: p.license ?? 'see the text',
      source: p.repository ?? `https://crates.io/crates/${p.name}`,
      authors: p.authors,
      texts: licenceTexts(path.dirname(p.manifest_path), p.license_file),
    }));
}

/** Packages bundled into the interface: its `dependencies` and theirs. */
function interfacePackages() {
  const modules = path.join(root, 'ui', 'node_modules');
  const read = (folder) => JSON.parse(readFileSync(path.join(folder, 'package.json'), 'utf8'));
  const found = new Map();
  const queue = Object.keys(read(path.join(root, 'ui')).dependencies);
  while (queue.length > 0) {
    const name = queue.pop();
    if (found.has(name)) continue;
    const folder = path.join(modules, name);
    const manifest = read(folder);
    queue.push(...Object.keys(manifest.dependencies ?? {}));
    found.set(name, {
      name,
      version: manifest.version,
      licence: manifest.license ?? 'see the text',
      source: `https://www.npmjs.com/package/${name}`,
      texts: licenceTexts(folder),
    });
  }
  return [...found.values()];
}

/** The fonts of the installer's pages, unchanged from this package. */
function installerFonts() {
  return [
    {
      name: 'geist',
      version: '1.10.0',
      licence: 'OFL-1.1',
      source: 'https://www.npmjs.com/package/geist',
      texts: licenceTexts(path.join(root, 'src-tauri', 'installer', 'fonts')),
    },
  ];
}

/** A licence text for a package that ships none. */
function standardText(pkg, all) {
  if (pkg.licence === 'MPL-2.0') {
    // Long, and other packages ship it word for word.
    const shipped = all.flatMap((p) => p.texts).find(({ text }) => text.startsWith('Mozilla Public License Version 2.0'));
    if (shipped) return shipped.text;
  }
  const template = STANDARD[pkg.licence];
  if (!template) throw new Error(`${pkg.name} ${pkg.version} (${pkg.licence}) has no licence text. Add one.`);
  const authors = clean((pkg.authors ?? []).join(', ')) || `the authors of ${pkg.name}`;
  return template.replace('$AUTHORS', authors);
}

/** The whole file, from packages as `crates` and `interfacePackages` return them. */
export function render(packages) {
  const byName = (a, b) => (`${a.name} ${a.version}` < `${b.name} ${b.version}` ? -1 : 1);
  const sorted = [...packages]
    .sort(byName)
    .map((p) => (p.texts.length > 0 ? p : { ...p, texts: [{ text: standardText(p, packages) }] }));
  // Packages often ship the same text: print it once and name them all.
  const texts = new Map();
  for (const { name, version, texts: files } of sorted) {
    for (const { text } of files) texts.set(text, (texts.get(text) ?? new Set()).add(`${name} ${version}`));
  }
  const rule = '='.repeat(100);
  return [
    'WTFSONOS includes the open-source software listed here. Each package keeps its own licence.',
    'Where a package offers a choice of licences, WTFSONOS uses it under any one of them.',
    'Generated by src-tauri/installer/licenses.mjs.',
    '',
    'PACKAGES',
    '',
    ...sorted.map((p) => `${p.name} ${p.version} | ${p.licence} | ${p.source}`),
    '',
    'LICENCE TEXTS',
    ...[...texts].flatMap(([text, users]) => ['', rule, `Used by: ${[...users].join(', ')}`, rule, '', text]),
    '',
  ].join('\n');
}

function main() {
  const text = render([...crates(), ...interfacePackages(), ...installerFonts()]);
  if (!process.argv.includes('--check')) {
    writeFileSync(output, text);
    console.log(`Wrote ${path.basename(output)}.`);
  } else if (!existsSync(output) || readFileSync(output, 'utf8').replace(/\r\n/g, '\n') !== text) {
    console.error('THIRD-PARTY-LICENSES.txt is out of date. Run: node src-tauri/installer/licenses.mjs');
    process.exitCode = 1;
  } else {
    console.log('THIRD-PARTY-LICENSES.txt is current.');
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main();
