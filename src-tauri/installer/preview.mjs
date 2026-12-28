// Shows the pages of the installer and the uninstaller without installing anything.
//
//   node src-tauri/installer/preview.mjs <folder>
//
// walks through every page and saves a picture of each in the folder. The tests use the same functions.
// Needs the NSIS that `tauri build` fetches.
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));

function findNsis() {
  const tools = path.join(process.env.LOCALAPPDATA ?? '', 'tauri');
  const inTools = (prefix) =>
    existsSync(tools) && readdirSync(tools).find((name) => name.startsWith(prefix) && !name.endsWith('.zip'));
  const [nsis, plugins] = [inTools('NSIS-3'), inTools('NSIS-plugins')];
  if (!nsis || !plugins) return undefined;
  const plugin = readdirSync(path.join(tools, plugins)).find((name) => name.startsWith('nsis_tauri_utils'));
  return (
    plugin && {
      makensis: path.join(tools, nsis, 'makensis.exe'),
      plugins: path.join(tools, plugins, plugin, 'Plugins', 'x86-unicode'),
    }
  );
}

export const nsis = findNsis();

/** Compiles an NSIS script. `defines` are given to it as `/D`. */
export function compile(script, defines = {}) {
  const flags = Object.entries({ TAURIDIR: path.dirname(here), PREVIEW_PLUGINS: nsis.plugins, ...defines });
  const built = spawnSync(
    nsis.makensis,
    ['/V2', '/INPUTCHARSET', 'UTF8', '/WX', ...flags.map(([name, value]) => `/D${name}=${value}`), script],
    { encoding: 'utf8' },
  );
  if (built.status !== 0) throw new Error(`${built.stdout}${built.stderr}`);
}

/**
 * Builds the preview into `folder` and returns the installer. Running it writes `uninstall.exe` beside
 * it. `version` is its own version, `installed` the one it is to find on this PC.
 */
export function buildPreview(folder, { version = '0.2.0', key, pause = 100, defines = {} }) {
  mkdirSync(folder, { recursive: true });
  const program = path.join(folder, `setup-${version}.exe`);
  compile(path.join(here, 'preview.nsi'), {
    PREVIEW_OUT: program,
    PREVIEW_FOLDER: folder,
    PREVIEW_PAUSE: pause,
    VERSION: version,
    UNINSTKEY: key,
    MAINBINARYSRCPATH: nsis.makensis,
    ...defines,
  });
  return program;
}

/** One step with the window of a running preview: see window.ps1. Returns what it shows. */
export function look(pid, { press, click, key, save, title } = {}) {
  const options = Object.entries({ Press: press, Click: click, Key: key, Save: save, Title: title }).filter(
    ([, value]) => value,
  );
  const result = spawnSync(
    'powershell.exe',
    [
      ...['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', path.join(here, 'window.ps1'), '-Id', String(pid)],
      ...options.flatMap(([name, value]) => [`-${name}`, value]),
    ],
    { encoding: 'utf8' },
  );
  if (result.status !== 0) throw new Error(`No such window or button.\n${result.stdout}${result.stderr}`);
  return JSON.parse(result.stdout);
}

/** Walks through every page and saves its picture in `folder`. */
export async function pictures(folder) {
  const work = mkdtempSync(path.join(os.tmpdir(), 'installer-preview-'));
  const key = `Software\\wtfsonos-preview-${process.pid}`;
  const reg = (...args) => spawnSync('reg.exe', args, { stdio: 'ignore' });
  /** Runs a program through `steps`, which are like those of `look`, with the name of a picture. */
  async function walk(program, args, steps) {
    const child = spawn(program, args, { windowsVerbatimArguments: true });
    const ended = new Promise((resolve, reject) => {
      child.on('exit', resolve);
      child.on('error', reject);
    });
    try {
      for (const { name, ...step } of steps) {
        look(child.pid, { ...step, ...(name && { save: path.join(folder, `${name}.png`) }) });
      }
    } finally {
      child.kill();
      await ended;
    }
  }
  try {
    mkdirSync(folder, { recursive: true });
    const program = buildPreview(work, { key, pause: 400 });
    const file = (name) => path.join(work, name);
    const uninstall = [file('uninstall.exe'), [`_?=${work}`]];

    writeFileSync(file('no-internet'), '');
    await walk(program, [], [{ name: 'install', key: 'Enter' }, { name: 'install-failed', title: 'OK' }]);
    rmSync(file('no-internet'));
    await walk(program, [], [
      { key: 'Enter' },
      { name: 'installing', title: 'Installing WTFSONOS' },
    ]);
    // The one before is ended halfway. This one writes the uninstaller.
    const whole = spawnSync(program, ['/S']);
    if (whole.status !== 0) throw new Error(`The preview ended with ${whole.status}.`);
    for (const [name, version] of [['repair', '0.2.0'], ['update', '0.1.0'], ['newer', '0.9.0']]) {
      reg('add', `HKCU\\${key}`, '/v', 'DisplayVersion', '/d', version, '/f', '/reg:64');
      await walk(program, [], [{ name }]);
    }
    await walk(...uninstall, [
      { name: 'goodbye-ask', key: 'Tab' },
      { name: 'goodbye-ask-everything', title: 'We are breaking up', key: 'Enter' },
      { name: 'goodbye-working', title: 'Packing my things' },
      { name: 'goodbye-done', title: "It's over" },
    ]);
    writeFileSync(file('in-use'), '');
    await walk(...uninstall, [{ key: 'Tab' }, { key: 'Enter' }, { name: 'goodbye-failed', title: 'OK' }]);
    const old = buildPreview(work, { key, version: '0.3.0', defines: { WTFSONOS_NEEDS_BUILD: 99999 } });
    await walk(old, [], [{ name: 'unsupported' }]);
  } finally {
    reg('delete', `HKCU\\${key}`, '/f', '/reg:64');
    rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  if (!process.argv[2]) throw new Error('Name the folder for the pictures.');
  if (!nsis) throw new Error('Build the installer once: that fetches NSIS.');
  await pictures(path.resolve(process.argv[2]));
}
