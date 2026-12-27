// The comparison of the acceptance test, on temporary folders. Nothing is installed or read from
// this PC.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterEach, beforeEach, test } from 'node:test';
import { fileURLToPath } from 'node:url';

import { collectClients, collectFiles, compare, compareUpgrade } from './acceptance.mjs';

let root;
let folders;
beforeEach(() => {
  root = mkdtempSync(path.join(os.tmpdir(), 'acceptance-test-'));
  const names = ['home', 'roaming', 'local', 'temp', 'desktop', 'publicDesktop', 'startMenu'];
  folders = Object.fromEntries(names.map((name) => [name, path.join(root, name)]));
  for (const folder of Object.values(folders)) mkdirSync(folder);
});
afterEach(() => rmSync(root, { recursive: true, force: true }));

function write(file, content) {
  mkdirSync(path.dirname(file), { recursive: true });
  writeFileSync(file, typeof content === 'string' ? content : JSON.stringify(content));
}

const record = () => ({ sections: { files: collectFiles(folders), assistants: collectClients(folders) } });
const lines = (differences) => differences.map((d) => `${d.change} ${d.section} ${path.relative(root, d.item)}`);

test('an install that is fully removed leaves no difference', () => {
  const config = path.join(folders.roaming, 'Claude', 'claude_desktop_config.json');
  write(config, { mcpServers: { other: { command: 'other.exe', env: { TOKEN: 'secret' } } } });
  const before = record();

  write(path.join(folders.local, 'WTFSONOS', 'wtfsonos.exe'), 'program');
  assert.notDeepEqual(compare(before, record()), []);
  rmSync(path.join(folders.local, 'WTFSONOS'), { recursive: true });
  // Disconnecting may write the file in another order.
  write(config, { mcpServers: { other: { env: { TOKEN: 'secret' }, command: 'other.exe' } } });
  assert.deepEqual(compare(before, record()), []);
});

test('leftover files, shortcuts and folders are reported', () => {
  const before = record();
  write(path.join(folders.roaming, 'io.github.parthalon025.wtfsonos', 'settings.json'), {});
  write(path.join(folders.startMenu, 'WTFSONOS.lnk'), 'shortcut');
  write(path.join(folders.temp, 'wtfsonos-clip.wav'), 'sound');
  write(path.join(folders.temp, 'unrelated.tmp'), 'noise');
  write(path.join(folders.local, 'Vendor', 'deep', 'WTFSONOS.cache'), 'cache');

  assert.deepEqual(lines(compare(before, record())).sort(), [
    `added files ${path.join('local', 'Vendor')}`,
    `added files ${path.join('local', 'Vendor', 'deep', 'WTFSONOS.cache')}`,
    `added files ${path.join('roaming', 'io.github.parthalon025.wtfsonos')}`,
    `added files ${path.join('roaming', 'io.github.parthalon025.wtfsonos', 'settings.json')}`,
    `added files ${path.join('startMenu', 'WTFSONOS.lnk')}`,
    `added files ${path.join('temp', 'wtfsonos-clip.wav')}`,
  ]);
});

test('assistant entries, new configurations and backups are reported without their contents', () => {
  const code = path.join(folders.home, '.claude.json');
  write(code, { mcpServers: {}, projects: { work: { mcpServers: { db: { command: 'db' } } } }, history: [1] });
  const before = record();

  write(code, {
    mcpServers: { wtfsonos: { command: 'wtfsonos.exe' } },
    projects: { work: { mcpServers: { db: { command: 'changed', env: { TOKEN: 'secret' } } } } },
    history: [1, 2],
  });
  const cursor = path.join(folders.home, '.cursor', 'mcp.json');
  write(cursor, { mcpServers: {} });
  write(`${cursor}.backup`, {});
  const after = record();

  const found = compare(before, after).filter((d) => d.section === 'assistants');
  assert.deepEqual(
    found.map((d) => [d.change, d.item]),
    [
      ['added', `${code}  > wtfsonos`],
      ['changed', `${code} work > db`],
      ['added', cursor],
      ['added', `${cursor}.backup`],
    ].sort((a, b) => (a[1] < b[1] ? -1 : 1)),
  );
  assert.ok(!JSON.stringify(after).includes('secret'));
});

test('a configuration that is not plain JSON is compared as a whole', () => {
  const file = path.join(folders.roaming, 'Code', 'User', 'mcp.json');
  write(file, '// mine\n{ "servers": {} }');
  const before = record();
  write(file, '{ "servers": {} }');
  assert.deepEqual(
    compare(before, record()).map((d) => d.item),
    [`${file} > whole file`],
  );
});

const snapshot = (sections) => ({ sections });
const run = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run | WTFSONOS';

test('every kind of difference fails', () => {
  const before = snapshot({ outputs: { a: 'Digital Output' }, defaultOutput: { console: 'a' }, registry: {} });
  const after = snapshot({ outputs: { a: 'Boathouse' }, defaultOutput: {}, registry: { [run]: 'x' } });
  assert.deepEqual(
    compare(before, after).map((d) => `${d.change} ${d.section}`),
    ['removed defaultOutput', 'changed outputs', 'added registry'],
  );
  assert.deepEqual(compare(before, snapshot({})).map((d) => d.change), [
    'missing section',
    'missing section',
    'missing section',
  ]);
});

test('an update that loses the startup entry or an assistant fails, and a new version passes', () => {
  const version = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\WTFSONOS | DisplayVersion';
  const with_ = (registry, assistants) => snapshot({ registry, assistants, outputs: { a: 'Boathouse' }, defaultOutput: {} });
  const before = with_({ [run]: 'x', [version]: '0.1.0' }, { 'mcp.json  > wtfsonos': '1' });
  const good = with_({ [run]: 'x', [version]: '0.2.0' }, { 'mcp.json  > wtfsonos': '1' });
  assert.deepEqual(compareUpgrade(before, good), []);
  const bad = with_({ [version]: '0.2.0' }, {});
  assert.deepEqual(
    compareUpgrade(before, bad).map((d) => `${d.change} ${d.section}`),
    ['removed assistants', 'removed startup'],
  );
  assert.equal(compareUpgrade(before, snapshot({}))[0].change, 'missing section');
});

test('records Windows keeps about every program are ignored, and firewall rules only when silent', () => {
  const usage = 'search | HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FeatureUsage\\AppSwitched | x';
  const before = snapshot({ registry: {}, firewall: {} });
  const after = snapshot({ registry: { [usage]: '1' }, firewall: { rule: 'present' } });
  assert.deepEqual(compare(before, after).map((d) => d.section), ['firewall']);
  assert.deepEqual(compare(before, after, { silent: true }), []);
});

test('the compare command exits with 1 on a difference', () => {
  const script = fileURLToPath(new URL('acceptance.mjs', import.meta.url));
  const [same, other] = [path.join(root, 'same.json'), path.join(root, 'other.json')];
  write(same, snapshot({ registry: {} }));
  write(other, snapshot({ registry: { [run]: 'x' } }));
  const cli = (...files) => spawnSync(process.execPath, [script, 'compare', ...files], { encoding: 'utf8' });

  assert.equal(cli(same, same).status, 0);
  const failed = cli(same, other);
  assert.equal(failed.status, 1);
  assert.match(failed.stdout, /added +registry: .*WTFSONOS/);
});
