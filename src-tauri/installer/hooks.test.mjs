// The installer, run without installing anything: what it decides, what an interruption leaves, and
// what its pages say to the eye, the keyboard and a screen reader. Skipped where Tauri has not
// fetched its NSIS yet.
import assert from 'node:assert/strict';
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { randomFillSync } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterEach, beforeEach, describe, test } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

import { localFolders, pathsIn, remapFlags } from './build.mjs';
import { buildPreview, compile, look, nsis, pictures } from './preview.mjs';

const skip = nsis ? false : 'NSIS is not here: build the installer once';

let folder;
beforeEach(() => {
  folder = mkdtempSync(path.join(os.tmpdir(), 'installer-test-'));
});
afterEach(() => rmSync(folder, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));

const CASES = [
  // On the PC, in the installer, what happens.
  ['', '0.1.0', 'fresh'],
  ['0.1.0', '0.1.0', 'repair'],
  ['0.1.0', '0.2.0', 'update'],
  ['0.9.0', '0.10.0', 'update'],
  ['0.2.0', '0.1.0', 'newer'],
  ['1.0.0', '1.0.0-beta.1', 'newer'],
];

test('running the installer means an install, a repair, an update or nothing', { skip }, () => {
  const decide = fileURLToPath(new URL('decide.nsh', import.meta.url));
  const result = path.join(folder, 'result.txt');
  const program = path.join(folder, 'decide.exe');
  const steps = CASES.map(
    ([installed, offered]) => `  StrCpy $1 "${installed}"
  !insertmacro WtfsonosDecide "$1" "${offered}" $2
  FileWrite $0 "$2$\\n"`,
  );
  writeFileSync(
    path.join(folder, 'decide.nsi'),
    `Unicode true
!addplugindir "${nsis.plugins}"
!include LogicLib.nsh
!include "${decide}"
Name "decide"
OutFile "${program}"
RequestExecutionLevel user
SilentInstall silent
Function .onInit
  FileOpen $0 "${result}" w
${steps.join('\n')}
  ; What the template does before a silent install on a PC without the app.
  nsis_tauri_utils::SemverCompare "0.1.0" ""
  Pop $1
  FileWrite $0 "$1"
  FileClose $0
  SetErrorLevel 0
  Quit
FunctionEnd
Section
SectionEnd
`,
  );
  compile(path.join(folder, 'decide.nsi'));
  execFileSync(program);
  assert.deepEqual(
    readFileSync(result, 'utf8').trim().split(/\r?\n/),
    // -1 would refuse the install as a downgrade.
    [...CASES.map(([, , expected]) => expected), '1'],
  );
});

/** Starts an installer. `into` is its folder, which NSIS wants last and without quotes. */
function start(program, args = [], into) {
  const child = spawn(program, into ? [...args, `/D=${into}`] : args, { windowsVerbatimArguments: true });
  const ended = new Promise((resolve) => child.on('exit', (code) => resolve(code)));
  return { pid: child.pid, kill: () => child.kill(), ended };
}

// Where Windows would list the app. A throwaway key.
const KEY = `Software\\wtfsonos-preview-${process.pid}`;
const reg = (...args) => spawnSync('reg.exe', args, { stdio: 'ignore' });
const pretendInstalled = (version) =>
  reg('add', `HKCU\\${KEY}`, '/v', 'DisplayVersion', '/d', version, '/f', '/reg:64');
afterEach(() => reg('delete', `HKCU\\${KEY}`, '/f', '/reg:64'));

describe('an interrupted or failed install', { skip }, () => {
  // Spaces, accents, a quote and an ampersand, as in a user name.
  const place = () => path.join(folder, "Zoë O'Brien & Søn", 'WTFSONOS');
  const program = () => path.join(place(), 'wtfsonos.exe');
  const [oldVersion, newVersion] = [Buffer.from('the old version'), randomFillSync(Buffer.alloc(48 << 20))];

  function build(defines) {
    const source = path.join(folder, 'wtfsonos.exe');
    writeFileSync(source, newVersion);
    return buildPreview(path.join(folder, 'preview'), {
      key: KEY,
      defines: { PREVIEW_FILES: 1, MAINBINARYSRCPATH: source, ...defines },
    });
  }
  function installOld() {
    mkdirSync(place(), { recursive: true });
    writeFileSync(program(), oldVersion);
    pretendInstalled('0.1.0');
  }
  /** Kills an install as soon as `file` is there. */
  async function killAt(file, setup) {
    const run = start(setup, ['/S'], place());
    let over = false;
    void run.ended.then(() => (over = true));
    while (!over && !existsSync(file)) await sleep(1);
    run.kill();
    await run.ended;
  }
  const contents = () => existsSync(program()) && readFileSync(program());

  test('puts the new version in place and leaves nothing else', async () => {
    const setup = build();
    assert.equal(await start(setup, ['/S'], place()).ended, 0);
    assert.ok(newVersion.equals(contents()));
    assert.deepEqual(readdirSync(place()), ['wtfsonos.exe']);
  });

  test('leaves the old version, or the new one, whenever it is killed', async () => {
    const setup = build();
    installOld();
    // While the new version is being written.
    await killAt(path.join(place(), 'wtfsonos-new', 'wtfsonos.exe'), setup);
    assert.ok(oldVersion.equals(contents()));

    // And at any other moment of a whole run.
    const started = Date.now();
    await start(setup, ['/S'], place()).ended;
    const whole = Date.now() - started;
    for (let moment = 0; moment <= 12; moment += 1) {
      writeFileSync(program(), oldVersion);
      const run = start(setup, ['/S'], place());
      await sleep((whole * moment) / 12);
      run.kill();
      await run.ended;
      const now = contents();
      assert.ok(oldVersion.equals(now) || newVersion.equals(now), `killed after ${moment}/12 of the run`);
    }

    // The next run repairs whatever was left.
    assert.equal(await start(setup, ['/S'], place()).ended, 0);
    assert.ok(newVersion.equals(contents()));
    assert.deepEqual(readdirSync(place()), ['wtfsonos.exe']);
  });

  test('leaves no program when there was none', async () => {
    const setup = build();
    await killAt(path.join(place(), 'wtfsonos-new'), setup);
    assert.equal(contents(), false);
  });

  test('leaves the old version when the app cannot be closed or replaced', async () => {
    const setup = build();
    const inUse = path.join(folder, 'preview', 'in-use');
    writeFileSync(inUse, '');
    installOld();
    assert.equal(await start(setup, ['/S'], place()).ended, 2);
    assert.ok(oldVersion.equals(contents()));
    assert.deepEqual(readdirSync(place()), ['wtfsonos.exe']);

    // Held by another program, which Windows does not count as the app.
    rmSync(inUse);
    const hold = `$f = [IO.File]::Open("${program()}", "Open", "Read", "Read"); "held"; Start-Sleep 60`;
    const holder = spawn('powershell.exe', ['-NoProfile', '-Command', hold]);
    await new Promise((resolve) => holder.stdout.once('data', resolve));
    try {
      assert.equal(await start(setup, ['/S'], place()).ended, 2);
    } finally {
      holder.kill();
    }
    assert.ok(oldVersion.equals(contents()));
    assert.deepEqual(readdirSync(place()), ['wtfsonos.exe']);
  });

  test('leaves nothing when the files cannot be written or WebView2 does not come', async () => {
    const setup = build();
    const offline = path.join(folder, 'preview', 'no-internet');
    writeFileSync(offline, '');
    assert.equal(await start(setup, ['/S'], place()).ended, 2);
    assert.equal(existsSync(place()), false);

    rmSync(offline);
    mkdirSync(place(), { recursive: true });
    writeFileSync(path.join(place(), 'wtfsonos-new'), 'a file where the folder must go');
    assert.equal(await start(setup, ['/S'], place()).ended, 2);
    assert.equal(contents(), false);
  });
});

describe('the installer pages', { skip }, () => {
  const running = [];
  afterEach(async () => {
    for (const run of running.splice(0)) {
      run.kill();
      await run.ended;
    }
  });
  const preview = (options) => buildPreview(path.join(folder, 'preview'), { key: KEY, ...options });
  function open(program, args) {
    const run = start(program, args);
    running.push(run);
    return run;
  }
  const flag = (name, text = '') => writeFileSync(path.join(folder, 'preview', name), text);

  test('one page, one button, and it says how it goes', async () => {
    const run = open(preview({ pause: 400 }));
    const page = look(run.pid, { title: 'Install WTFSONOS' });
    assert.deepEqual(page.buttons, ['Install WTFSONOS']);
    assert.equal(page.focus, 'Install WTFSONOS');
    assert.equal(page.window, 'Install WTFSONOS');
    assert.deepEqual(page.skipped, []);
    look(run.pid, { key: 'Enter' });
    const working = look(run.pid, { title: 'Installing WTFSONOS' });
    assert.deepEqual(working.buttons, []);
    assert.equal(await run.ended, 0);
  });

  test('a repair and an update say what they are, and Escape changes nothing', async () => {
    const program = preview();
    pretendInstalled('0.2.0');
    const repair = open(program);
    assert.deepEqual(look(repair.pid, { title: 'Repair WTFSONOS', key: 'Escape' }).buttons, ['Repair WTFSONOS']);
    assert.equal(await repair.ended, 1);
    pretendInstalled('0.1.0');
    const update = open(program);
    const page = look(update.pid, { title: 'Update WTFSONOS', key: 'Escape' });
    assert.ok(page.texts.includes('This replaces version 0.1.0 with version 0.2.0.'));
    await update.ended;
    assert.equal(existsSync(path.join(folder, 'preview', 'uninstall.exe')), false);
  });

  test('says why it refuses, before anything is changed', async () => {
    const said = async (program) => {
      const run = open(program);
      const [text] = look(run.pid, { key: 'Enter' }).texts.filter((line) => line.length > 20);
      await run.ended;
      return text;
    };
    pretendInstalled('0.9.0');
    assert.match(await said(preview()), /newer version of WTFSONOS \(0\.9\.0\) is already installed[^]*Nothing was changed/);
    const old = await said(preview({ defines: { WTFSONOS_NEEDS_BUILD: 99999 } }));
    assert.match(old, /needs Windows 11 on a 64-bit PC[^]*Nothing was installed or changed/);
    const full = preview({ defines: { WTFSONOS_NEEDS_MB: 999999999 } });
    assert.match(await said(full), /not enough free space on drive [A-Z]:\. [^]*Make some space[^]*Nothing was installed/);

    // A silent run shows nothing, and says it on the console.
    assert.equal(await start(full, ['/S']).ended, 2);
    assert.match(readFileSync(path.join(folder, 'preview', 'console.txt'), 'utf8'), /not enough free space/);
  });

  test('a failure says what is left and what to do next', async () => {
    const program = preview();
    flag('no-internet');
    const failure = async () => {
      const run = open(program);
      look(run.pid, { key: 'Enter' });
      const [text] = look(run.pid, { title: 'OK', key: 'Enter' }).texts.filter((line) => line.length > 20);
      await run.ended;
      return text;
    };
    assert.match(await failure(), /WebView2[^]*Nothing was installed\.[^]*on the internet, then run this installer again/);
    pretendInstalled('0.1.0');
    assert.match(await failure(), /Version 0\.1\.0 is still installed and works as before/);
  });

  // The app says "Back together" itself: a page here would say it twice.
  test('an install over kept settings ends without another page', async () => {
    const program = preview();
    mkdirSync(path.join(folder, 'preview', 'data'));
    flag(path.join('data', 'settings.json'), '{}');
    const run = open(program);
    look(run.pid, { press: 'Install WTFSONOS' });
    assert.equal(await run.ended, 0);
  });

  /** The uninstaller, and what it was told to remove. */
  async function uninstaller(options) {
    assert.equal(await start(preview(options), ['/S']).ended, 0);
    const program = path.join(folder, 'preview', 'uninstall.exe');
    const removed = path.join(folder, 'preview', 'removed.txt');
    return {
      // In place: otherwise it goes on as a copy of itself, in another process.
      open: (...args) => open(program, [...args, `_?=${path.join(folder, 'preview')}`]),
      removed: () => existsSync(removed) && readFileSync(removed, 'utf8'),
    };
  }

  const EVERYTHING = 'Uninstall and remove everything. A clean break. Settings, presets and history go too.';
  const PROGRAM = 'Uninstall and keep my settings. In case we get back together.';
  const STAY = 'Stay together. Cancel the uninstall.';

  test('the goodbye asks one question, in the words of the specification', async () => {
    const { open, removed } = await uninstaller({ pause: 400 });
    const run = open();
    const ask = look(run.pid, { title: 'We are breaking up', key: 'Tab' });
    assert.deepEqual(ask.texts, [
      'We are breaking up',
      'The music was good. How should we end it?',
      'Remove everything',
      'A clean break. Settings, presets and history go too.',
      'Keep my settings',
      'In case we get back together.',
      'Stay together',
    ]);
    assert.equal(ask.window, 'Uninstall WTFSONOS');
    assert.deepEqual(ask.buttons, [STAY, PROGRAM, EVERYTHING]);
    assert.deepEqual(ask.skipped, []);
    // The keyboard starts where nothing is lost, and reaches all three.
    assert.equal(ask.focus, STAY);
    assert.equal(look(run.pid, { key: 'Tab' }).focus, EVERYTHING);
    assert.equal(look(run.pid, { key: 'Space' }).focus, PROGRAM);
    const working = look(run.pid, { title: 'Packing my things' });
    assert.ok(working.texts.includes('Removing WTFSONOS from this PC.'));
    assert.deepEqual(working.buttons, []);
    const done = look(run.pid, { title: "It's over", key: 'Enter' });
    assert.deepEqual(done.texts, ["It's over", 'WTFSONOS is gone. Your speakers are all yours.', 'Goodbye']);
    assert.equal(done.focus, 'Goodbye. Close the uninstaller.');
    await run.ended;
    assert.equal(removed(), 'removed:program');
  });

  test('staying together changes nothing, with the button, Enter and Escape', async () => {
    const { open, removed } = await uninstaller();
    for (const step of [{ press: STAY }, { key: 'Enter' }, { key: 'Escape' }]) {
      const run = open();
      look(run.pid, { title: 'We are breaking up', ...step });
      assert.equal(await run.ended, 1);
    }
    assert.equal(removed(), false);
  });

  // The boxes of look.nsh and hooks.nsh: 40 from the left, and a few pixels inside an edge.
  test('a click anywhere in a button counts, not only on its words', async () => {
    const program = preview({ pause: 400 });
    for (const corner of ['43,347', '237,389']) {
      const run = open(program);
      look(run.pid, { title: 'Install WTFSONOS', click: corner });
      look(run.pid, { title: 'Installing WTFSONOS' });
      run.kill();
      await run.ended;
    }
    const { open: openUninstaller, removed } = await uninstaller();
    const stay = openUninstaller();
    look(stay.pid, { title: 'We are breaking up', click: '517,389' });
    assert.equal(await stay.ended, 1);
    for (const [corner, what] of [['517,187', 'everything'], ['43,331', 'program']]) {
      const run = openUninstaller();
      look(run.pid, { title: 'We are breaking up', click: corner });
      look(run.pid, { title: "It's over", click: '237,347' });
      await run.ended;
      assert.equal(removed(), `removed:${what}`);
      rmSync(path.join(folder, 'preview', 'removed.txt'));
    }
  });

  test('a program that has decided already gets the progress and no question', async () => {
    const setup = open(preview({ pause: 400 }), ['/P']);
    assert.deepEqual(look(setup.pid, { title: 'Installing WTFSONOS' }).buttons, []);
    assert.equal(await setup.ended, 0);
    // The template starts the app again from here.
    assert.ok(existsSync(path.join(folder, 'preview', 'succeeded.txt')));

    const { open: openUninstaller, removed } = await uninstaller({ pause: 400 });
    const run = openUninstaller('/P');
    look(run.pid, { title: 'Packing my things' });
    assert.equal(await run.ended, 0);
    // Once, and without a choice.
    assert.equal(removed(), 'removed:');
  });

  test('everything goes when asked, and nothing is shown to a silent uninstall', async () => {
    const { open, removed } = await uninstaller();
    const run = open();
    look(run.pid, { press: EVERYTHING });
    look(run.pid, { title: "It's over", press: 'Goodbye. Close the uninstaller.' });
    await run.ended;
    assert.equal(removed(), 'removed:everything');
    rmSync(path.join(folder, 'preview', 'removed.txt'));

    const silent = open('/S');
    assert.throws(() => look(silent.pid), /did not come/);
    await silent.ended;
    assert.equal(removed(), 'removed:');
  });

  test('an app that cannot be closed stops the uninstall in plain words', async () => {
    const { open, removed } = await uninstaller();
    flag('in-use');
    const run = open();
    look(run.pid, { press: EVERYTHING });
    const message = look(run.pid, { title: 'OK', key: 'Enter' }).texts.join('\n');
    assert.match(message, /in use and could not be closed\. It is still installed\./);
    await run.ended;
    assert.equal(removed(), false);
  });
});

test('the preview saves a picture of every page and leaves nothing behind', { skip }, async () => {
  const before = readdirSync(os.tmpdir()).filter((name) => name.startsWith('installer-preview-'));
  await pictures(folder);
  assert.deepEqual(
    readdirSync(folder).sort(),
    ['goodbye-ask-everything', 'goodbye-ask', 'goodbye-done', 'goodbye-failed', 'goodbye-working', 'install-failed',
      'install', 'installing', 'newer', 'repair', 'unsupported', 'update'].map((name) => `${name}.png`).sort(),
  );
  const after = readdirSync(os.tmpdir()).filter((name) => name.startsWith('installer-preview-'));
  assert.deepEqual(after, before);
  assert.notEqual(reg('query', `HKCU\\${KEY}`, '/reg:64').status, 0);
});

test('our pages end the installer before the pages of the template', () => {
  const hooks = readFileSync(new URL('hooks.nsh', import.meta.url), 'utf8');
  for (const name of ['WtfsonosEnd', 'un.WtfsonosEnd']) {
    const [, end] = hooks.split(`Function ${name}\n`);
    // The template would ask for folders, offer to run the old uninstaller, or uninstall again.
    assert.match(end.split('FunctionEnd')[0], /\n    Quit\s*$/);
  }
  const config = JSON.parse(readFileSync(new URL('../tauri.conf.json', import.meta.url), 'utf8'));
  assert.equal(config.bundle.windows.allowDowngrades, false);
});

test('the pages use the colours of the interface', () => {
  const look = readFileSync(new URL('look.nsh', import.meta.url), 'utf8');
  const tokens = readFileSync(new URL('../../ui/src/styles/tokens.css', import.meta.url), 'utf8');
  const [light, dark] = [0, 1].map((side) => (name) => {
    const [, ...pair] = new RegExp(`--color-${name}: light-dark\\((#\\w+), (#\\w+)\\)`).exec(tokens);
    return pair[side].slice(1).toUpperCase();
  });
  const ours = (name) => new RegExp(`!define ${name} +"(\\w+)"`).exec(look)[1];
  assert.deepEqual(['GROUND', 'INK', 'MUTED', 'LINE', 'ACCENT'].map((name) => ours(`PAPER_${name}`)),
    ['paper', 'ink', 'ink-muted', 'line', 'accent'].map(light));
  assert.equal(ours('BLACK_ACCENT'), dark('accent'));
  // And no others, whichever way they are written.
  const elsewhere = look.replace(/^!define (PAPER|BLACK)_\w+ +"\w{6}"$/gm, '');
  assert.deepEqual(elsewhere.match(/(?<!\w)(0x)?[0-9A-F]{6}(?!\w)/gi), null);
});

test('a program that names a folder of this PC is found, however the path is written', () => {
  const folders = localFolders({
    home: 'C:\\Home\\Some One',
    sysroot: 'C:\\Rust',
    cargoHome: 'C:\\Home\\Some One\\.cargo',
    target: 'D:\\build',
    source: 'D:\\src',
  });
  assert.deepEqual(pathsIn(Buffer.from('nothing C:\\Home\\Other'), folders), []);
  assert.deepEqual(pathsIn(Buffer.from('at c:/home/some one/file.rs'), folders), ['C:\\Home\\Some One']);
  assert.deepEqual(pathsIn(Buffer.from('D:\\build\\x', 'utf16le'), folders), ['D:\\build']);
  // rustc takes the last that matches, so the more exact folder comes later.
  const flags = remapFlags(folders).split('\x1f');
  assert.ok(flags.indexOf('--remap-path-prefix=C:\\Home\\Some One=home') < flags.indexOf('--remap-path-prefix=C:\\Home\\Some One\\.cargo=cargo'));
});
