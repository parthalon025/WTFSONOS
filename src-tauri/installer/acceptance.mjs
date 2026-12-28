// The acceptance test for install and uninstall: record Windows, install, use, uninstall, record
// again. Any difference fails.
//
//   node src-tauri/installer/acceptance.mjs pack <folder> <setup.exe> [<old-setup.exe>]
//   node src-tauri/installer/acceptance.mjs cases <setup.exe> [<old-setup.exe>]
//   node src-tauri/installer/acceptance.mjs run <setup.exe> [--silent]
//   node src-tauri/installer/acceptance.mjs upgrade <old-setup.exe> <new-setup.exe>
//   node src-tauri/installer/acceptance.mjs snapshot <file.json>
//   node src-tauri/installer/acceptance.mjs compare <before.json> <after.json> [--silent]
//
// `cases` needs no person: it installs, repairs, updates, interrupts and removes the app in every way
// that cases.mjs lists. It wants a clean PC: a new Windows, a virtual machine or the Windows Sandbox.
// `pack` puts all it needs into one folder, with Node.js, for a PC that has none of our tools:
// start.cmd runs the test there, and the .wsb files run it in the Windows Sandbox, with and without
// the internet.
//
// `run` and `upgrade` are for what only a person can do, such as naming a sound output after a room.
// They need a PC that does not have WTFSONOS. `run` waits while you use the app, then uninstalls.
// `upgrade` installs one version over another and checks that the startup entry, the assistant
// connections and the sound outputs stay. It leaves the new version installed. `--silent` uninstalls
// with /S, which cannot ask for the administrator that firewall rules need. The snapshot files name
// programs and sound outputs of this PC: do not publish them.
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createInterface } from 'node:readline/promises';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

const APP_ID = 'io.github.parthalon025.wtfsonos';
const PRODUCT = 'WTFSONOS';
const UNINSTALL_KEY = `HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\${PRODUCT}`;

/** Records that Windows keeps about every program it has run. No uninstaller removes them. */
export const IGNORED = [
  { section: 'registry', pattern: /\\Explorer\\(FeatureUsage|UserAssist|RecentDocs|ComDlg32)\\/i },
  { section: 'registry', pattern: /\\AppCompatFlags\\Compatibility Assistant\\Store/i },
  { section: 'registry', pattern: /\\Search\\RecentApps\\/i },
  // The lists of apps for Windows Backup and the Start menu, on a PC with a real user.
  { section: 'registry', pattern: /\\CurrentVersion\\(AppListBackup|CloudStore|Start\\TileProperties)\\/i },
  // Windows Security, which signs itself up for notifications some minutes after Windows starts.
  { section: 'registry', pattern: /\\PushNotifications\\Backup\\Microsoft\.SecHealthUI_\w+!SecHealthUI$/i },
  // The sender of Windows' own messages about startup apps, of any program.
  { section: 'registry', pattern: /\\Notifications\\Settings\\Windows\.SystemToast\.StartupApp$/i },
  // The downloaded installer itself, which stays where the user saved it.
  { section: 'registry', pattern: /\\MuiCache \| .*-setup\.exe\./i },
];

/** Every difference between two snapshots, as `{ change, section, item, before, after }`. */
export function compare(before, after, { silent = false } = {}) {
  const names = [...new Set([...Object.keys(before.sections), ...Object.keys(after.sections)])].sort();
  return names.flatMap((section) => {
    const [was, is] = [before.sections[section], after.sections[section]];
    // A snapshot that could not record something must never pass.
    if (!was || !is) return [{ change: 'missing section', section, item: '' }];
    if (silent && section === 'firewall') return [];
    return [...new Set([...Object.keys(was), ...Object.keys(is)])]
      .sort()
      .filter((item) => was[item] !== is[item])
      .filter((item) => !IGNORED.some((rule) => rule.section === section && rule.pattern.test(item)))
      .map((item) => {
        const change = !(item in was) ? 'added' : !(item in is) ? 'removed' : 'changed';
        return { change, section, item, before: was[item], after: is[item] };
      });
  });
}

/** What the user chose. An update must not change it. */
export function compareUpgrade(before, after) {
  const chosen = ({ sections }) => ({
    sections: {
      assistants: sections.assistants,
      outputs: sections.outputs,
      defaultOutput: sections.defaultOutput,
      startup:
        sections.registry &&
        Object.fromEntries(
          Object.entries(sections.registry).filter(([item]) => /\\(StartupApproved\\)?Run \| /i.test(item)),
        ),
    },
  });
  return compare(chosen(before), chosen(after));
}

function entries(folder) {
  try {
    return readdirSync(folder, { withFileTypes: true });
  } catch {
    // Missing, or a folder of Windows that this user may not open.
    return [];
  }
}

/** Calls `found` for everything in `folder`, down to `depth` levels. */
function walk(folder, depth, found) {
  for (const entry of entries(folder)) {
    const full = path.join(folder, entry.name);
    found(full, entry);
    if (depth > 1 && entry.isDirectory()) walk(full, depth - 1, found);
  }
}

/** `folders` has home, roaming, local, temp, desktop, publicDesktop and startMenu. */
export function collectFiles(folders) {
  const files = {};
  const add = (full, entry) => (files[full] = entry.isDirectory() ? 'folder' : 'file');
  const everything = 20;
  // Where the program and its data live, and where shortcuts appear.
  for (const folder of [
    path.join(folders.local, PRODUCT),
    path.join(folders.local, APP_ID),
    path.join(folders.roaming, APP_ID),
    folders.startMenu,
    folders.desktop,
    folders.publicDesktop,
  ]) {
    if (existsSync(folder)) files[folder] = 'folder';
    walk(folder, everything, add);
  }
  // A new folder where programs keep their things.
  for (const folder of [folders.local, folders.roaming, folders.home, path.join(folders.local, 'Programs')]) {
    walk(folder, 1, (full, entry) => entry.isDirectory() && add(full, entry));
  }
  // Anything named after the app, a few levels down.
  for (const folder of [folders.local, folders.roaming, folders.home, folders.temp]) {
    walk(folder, 3, (full, entry) => /wtfsonos/i.test(entry.name) && add(full, entry));
  }
  return files;
}

/** Where the AI clients keep MCP servers: the file, and the property that holds them. */
function clientFiles({ home, roaming, local }) {
  const desktop = 'claude_desktop_config.json';
  const store = entries(path.join(local, 'Packages'))
    .filter((entry) => entry.name.startsWith('Claude_'))
    .map((entry) => path.join(local, 'Packages', entry.name, 'LocalCache', 'Roaming', 'Claude', desktop));
  return [
    // Claude Code rewrites the rest of its file all the time, and keeps its own backups beside it.
    { file: path.join(home, '.claude.json'), key: 'mcpServers', ownFolder: false },
    { file: path.join(roaming, 'Claude', desktop), key: 'mcpServers', ownFolder: true },
    ...store.map((file) => ({ file, key: 'mcpServers', ownFolder: true })),
    { file: path.join(home, '.cursor', 'mcp.json'), key: 'mcpServers', ownFolder: true },
    { file: path.join(roaming, 'Code', 'User', 'mcp.json'), key: 'servers', ownFolder: true },
  ];
}

/** Entries are compared by hash: they can hold passwords and keys of other servers. */
const hash = (text) => createHash('sha256').update(text).digest('hex');
const sorted = (value) =>
  JSON.stringify(value, (_, v) =>
    v && typeof v === 'object' && !Array.isArray(v) ? Object.fromEntries(Object.entries(v).sort()) : v,
  );

export function collectClients(folders) {
  const found = {};
  for (const { file, key, ownFolder } of clientFiles(folders)) {
    if (ownFolder) {
      // Backups and temporary files left next to a configuration.
      for (const { name } of entries(path.dirname(file))) {
        if (name.startsWith(path.basename(file))) found[path.join(path.dirname(file), name)] = 'file';
      }
    }
    if (!existsSync(file)) continue;
    found[file] = 'file';
    const text = readFileSync(file, 'utf8');
    try {
      const config = JSON.parse(text);
      const scopes = [['', config], ...Object.entries(config.projects ?? {})];
      for (const [scope, holder] of scopes) {
        for (const [name, entry] of Object.entries(holder?.[key] ?? {})) {
          found[`${file} ${scope} > ${name}`] = hash(sorted(entry));
        }
      }
    } catch {
      // VS Code allows comments, which JSON does not: compare the whole file.
      found[`${file} > whole file`] = hash(text);
    }
  }
  return found;
}

function snapshot() {
  const script = fileURLToPath(new URL('snapshot.ps1', import.meta.url));
  const windows = JSON.parse(
    execFileSync('powershell.exe', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', script], {
      encoding: 'utf8',
      maxBuffer: 1 << 28,
    }),
  );
  const folders = {
    home: os.homedir(),
    roaming: process.env.APPDATA,
    local: process.env.LOCALAPPDATA,
    temp: os.tmpdir(),
    ...windows.folders,
  };
  return {
    folders,
    sections: { ...windows.sections, files: collectFiles(folders), assistants: collectClients(folders) },
  };
}

/** Prints the differences and returns the exit code. */
function report(differences) {
  for (const { change, section, item, before, after } of differences) {
    const values = change === 'changed' ? `: ${before} -> ${after}` : '';
    console.log(`${change.padEnd(8)} ${section}: ${item}${values}`);
  }
  console.log(differences.length ? `\nFAILED: ${differences.length} differences.` : 'PASSED: no difference.');
  return differences.length ? 1 : 0;
}

const installed = () => spawnSync('reg.exe', ['query', UNINSTALL_KEY], { stdio: 'ignore' }).status === 0;

function needInstallers(...setups) {
  if (setups.some((setup) => !setup || !existsSync(setup))) throw new Error('Name the installer to test.');
  if (installed()) {
    throw new Error(`${PRODUCT} is installed. Uninstall it first: the test starts from a PC without it.`);
  }
}

/** Saves the two snapshots of one test in a folder of their own. */
function snapshotFolder() {
  const folder = mkdtempSync(path.join(os.tmpdir(), 'acceptance-'));
  return {
    folder,
    save: (name, value) => writeFileSync(path.join(folder, name), JSON.stringify(value, null, 2)),
  };
}

async function upgrade(oldSetup, newSetup) {
  needInstallers(oldSetup, newSetup);
  const { folder, save } = snapshotFolder();
  const terminal = createInterface({ input: process.stdin, output: process.stdout });
  execFileSync(path.resolve(oldSetup), ['/S'], { stdio: 'inherit' });
  await terminal.question(
    [
      `Installed the old version. Start ${PRODUCT} from the Start menu, turn on start at sign-in, name an`,
      'output after a room and connect each AI client. Leave the app running. Then press Enter. ',
    ].join('\n'),
  );
  const before = snapshot();
  save('before.json', before);
  console.log('The new installer opens now. Press its one button.');
  execFileSync(path.resolve(newSetup), { stdio: 'inherit' });
  await terminal.question(`Wait until ${PRODUCT} has opened again, then press Enter. `);
  terminal.close();
  const after = snapshot();
  save('after.json', after);
  console.log(`Snapshots: ${folder}\n`);
  return report(compareUpgrade(before, after));
}

async function run(setup, silent) {
  needInstallers(setup);
  const { folder, save } = snapshotFolder();
  const terminal = createInterface({ input: process.stdin, output: process.stdout });

  console.log('Recording this PC before the install...');
  const before = snapshot();
  save('before.json', before);
  execFileSync(path.resolve(setup), ['/S'], { stdio: 'inherit' });
  if (!installed()) throw new Error('The installer did not install the app.');
  await terminal.question(
    [
      `Installed. Now use every feature that changes Windows: start ${PRODUCT} from the Start menu,`,
      'turn on start at sign-in, play PC sound with the output renamed, connect each AI client,',
      'trigger a notification. Leave the app running. Then press Enter to uninstall. ',
    ].join('\n'),
  );

  const uninstaller = path.join(process.env.LOCALAPPDATA, PRODUCT, 'uninstall.exe');
  // The uninstaller copies itself elsewhere and returns at once.
  execFileSync(uninstaller, silent ? ['/S', '/DELETEAPPDATA'] : ['/DELETEAPPDATA'], { stdio: 'inherit' });
  if (!silent) await terminal.question('Finish the uninstaller, then press Enter. ');
  for (let second = 0; installed() && second < 180; second += 1) await sleep(1000);
  // The last files go after the registry entry.
  await sleep(10_000);
  terminal.close();

  console.log('Recording this PC after the uninstall...');
  const after = snapshot();
  save('after.json', after);
  console.log(`Snapshots: ${folder}\n`);
  return report(compare(before, after, { silent }));
}

/** Where the app and Windows keep what the cases look at. */
function thisPc() {
  const { roaming, local, desktop, startMenu } = snapshot().folders;
  const [dataFolder, cacheFolder] = [path.join(roaming, APP_ID), path.join(local, APP_ID)];
  const kept = [dataFolder, cacheFolder, 'WTFSONOS contributors'].map((name) => name.toLowerCase());
  return {
    programFolder: path.join(local, PRODUCT),
    dataFolder,
    cacheFolder,
    startMenuEntry: path.join(startMenu, `${PRODUCT}.lnk`),
    desktopEntry: path.join(desktop, `${PRODUCT}.lnk`),
    uninstallKey: UNINSTALL_KEY,
    runKey: 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run',
    assistant: {
      file: path.join(roaming, 'Claude', 'claude_desktop_config.json'),
      config: { mcpServers: { other: { command: 'other.exe' } } },
    },
    // A Windows that is thrown away afterwards: the user of the Windows Sandbox, or a GitHub runner.
    disposable: os.userInfo().username === 'WDAGUtilityAccount' || process.env.RUNNER_ENVIRONMENT === 'github-hosted',
    settle: 10_000,
    snapshot,
    hasWebView: () =>
      ['HKLM\\SOFTWARE\\WOW6432Node', 'HKCU\\Software'].some(
        (root) =>
          spawnSync('reg.exe', [
            'query',
            `${root}\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}`,
            ...['/v', 'pv'],
          ]).status === 0,
      ),
    /** What an uninstall may leave when the person keeps the settings. */
    isKept: (item) => kept.some((name) => item.toLowerCase().includes(name)),
  };
}

const LOOPBACK = ['HKCU\\Environment', '/v', 'WTFSONOS_LOOPBACK_ONLY'];

async function cases(setup, oldSetup) {
  needInstallers(setup, ...(oldSetup ? [oldSetup] : []));
  const pc = thisPc();
  const folders = [pc.programFolder, pc.dataFolder, pc.cacheFolder, pc.assistant.file];
  if (folders.some((folder) => existsSync(folder))) {
    throw new Error('This PC is in use: it has settings of WTFSONOS or of Claude Desktop. Take a clean one, see `pack`.');
  }
  const { runCases } = await import('./cases.mjs');
  // For the app that the installer starts, which gets the environment of Windows and not ours.
  process.env.WTFSONOS_LOOPBACK_ONLY = '1';
  execFileSync('setx.exe', ['WTFSONOS_LOOPBACK_ONLY', '1'], { stdio: 'ignore' });
  let results;
  try {
    results = await runCases(path.resolve(setup), pc, { oldSetup: oldSetup && path.resolve(oldSetup) });
  } finally {
    spawnSync('reg.exe', ['delete', ...LOOPBACK, '/f'], { stdio: 'ignore' });
  }
  const failed = results.filter(({ result }) => result.startsWith('FAILED')).length;
  const skipped = results.filter(({ result }) => result.startsWith('not tested')).length;
  console.log(`\n${results.length} cases: ${failed} failed, ${skipped} not tested.`);
  return failed ? 1 : 0;
}

/** The Windows Sandbox opens such a file: a clean Windows with our folder in it. */
export const sandbox = (folder, online) => `<Configuration>
  <Networking>${online ? 'Enable' : 'Disable'}</Networking>
  <AudioInput>Disable</AudioInput>
  <MappedFolders>
    <MappedFolder>
      <HostFolder>${folder.replaceAll('&', '&amp;').replaceAll('<', '&lt;')}</HostFolder>
      <SandboxFolder>C:\\acceptance</SandboxFolder>
      <ReadOnly>false</ReadOnly>
    </MappedFolder>
  </MappedFolders>
  <LogonCommand>
    <Command>cmd.exe /c start "" cmd.exe /k C:\\acceptance\\start.cmd ${online ? 'online' : 'offline'}</Command>
  </LogonCommand>
</Configuration>
`;

/** Everything the cases need on a PC that has nothing of ours. */
export function pack(folder, setup, oldSetup) {
  for (const file of [setup, oldSetup]) {
    if (file !== undefined && !existsSync(file)) throw new Error(`There is no ${file}.`);
  }
  mkdirSync(folder, { recursive: true });
  const here = path.dirname(fileURLToPath(import.meta.url));
  for (const name of ['acceptance.mjs', 'cases.mjs', 'preview.mjs', 'snapshot.ps1', 'window.ps1']) {
    copyFileSync(path.join(here, name), path.join(folder, name));
  }
  copyFileSync(process.execPath, path.join(folder, 'node.exe'));
  copyFileSync(setup, path.join(folder, 'new-setup.exe'));
  if (oldSetup) copyFileSync(oldSetup, path.join(folder, 'old-setup.exe'));
  const command = `node.exe acceptance.mjs cases new-setup.exe${oldSetup ? ' old-setup.exe' : ''}`;
  writeFileSync(
    path.join(folder, 'start.cmd'),
    ['@echo off', 'cd /d "%~dp0"', 'echo Testing. The result goes to result-%1.txt', `${command} > result-%1.txt 2>&1`, 'type result-%1.txt', ''].join('\r\n'),
  );
  writeFileSync(path.join(folder, 'online.wsb'), sandbox(path.resolve(folder), true));
  writeFileSync(path.join(folder, 'offline.wsb'), sandbox(path.resolve(folder), false));
}

async function main() {
  const args = process.argv.slice(2);
  const silent = args.includes('--silent');
  const [command, first, second, third] = args.filter((arg) => arg !== '--silent');
  const read = (file) => JSON.parse(readFileSync(file, 'utf8'));
  if (command === 'snapshot' && first) writeFileSync(first, JSON.stringify(snapshot(), null, 2));
  else if (command === 'compare' && second) process.exitCode = report(compare(read(first), read(second), { silent }));
  else if (command === 'upgrade') process.exitCode = await upgrade(first, second);
  else if (command === 'cases') process.exitCode = await cases(first, second);
  else if (command === 'pack' && second) pack(first, second, third);
  else if (command === 'run') process.exitCode = await run(first, silent);
  else {
    console.error(
      'Usage: acceptance.mjs pack <folder> <setup.exe> [<old>] | cases <setup.exe> [<old>] | run <setup.exe> [--silent]' +
        ' | upgrade <old> <new> | snapshot <file> | compare <before> <after> [--silent]',
    );
    process.exitCode = 2;
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  // Not awaited: cases.mjs needs this module, and would wait for it forever.
  main().catch((error) => {
    console.error(error.message);
    process.exitCode = 1;
  });
}
