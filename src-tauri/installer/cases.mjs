// Installs and removes the real app in every way that the specification lists, and checks what each
// leaves on the PC. `acceptance.mjs cases` runs it, on a clean PC only: a new Windows, a virtual
// machine or the Windows Sandbox. Needs no person. The app may talk to 127.0.0.1 only while it runs.
import { spawn, spawnSync } from 'node:child_process';
import { lookup } from 'node:dns/promises';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

import { compare, compareUpgrade } from './acceptance.mjs';
import { look } from './preview.mjs';

const EVERYTHING = 'Uninstall and remove everything. A clean break. Settings, presets and history go too.';
const PROGRAM = 'Uninstall and keep my settings. In case we get back together.';
const WEBVIEW = 'HKLM\\SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';

/** What a case can answer besides passing and failing. */
class Skipped extends Error {}

function expect(condition, text) {
  if (!condition) throw new Error(text);
}

async function until(condition, text, seconds = 60) {
  const end = Date.now() + seconds * 1000;
  while (!(await condition())) {
    if (Date.now() > end) throw new Error(`Waited ${seconds} s: ${text}`);
    await sleep(100);
  }
}

const reg = (...args) => spawnSync('reg.exe', args, { encoding: 'utf8' });
const readValue = (key, name) => /REG_\w+\s+(.*?)\r?\n/.exec(reg('query', key, '/v', name).stdout ?? '')?.[1];

/** Processes whose command line or program contains `text`. */
function processes(text) {
  const script =
    'Get-CimInstance Win32_Process | ForEach-Object { "$($_.ProcessId)|$($_.ExecutablePath)|$($_.CommandLine)" }';
  const { stdout } = spawnSync('powershell.exe', ['-NoProfile', '-Command', `[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); ${script}`], {
    encoding: 'utf8',
    maxBuffer: 1 << 26,
  });
  return stdout
    .split(/\r?\n/)
    .filter((line) => line.toLowerCase().includes(text.toLowerCase()))
    .map((line) => Number(line.split('|')[0]))
    .filter((pid) => pid !== process.pid);
}

/** `into` is the folder for the program. NSIS wants it last and without quotes. */
function start(program, args = [], into) {
  const child = spawn(program, into ? [...args, `/D=${into}`] : args, { windowsVerbatimArguments: true });
  const ended = new Promise((resolve) => child.on('exit', resolve));
  return { pid: child.pid, kill: () => child.kill(), ended };
}

/**
 * Runs every case and returns `[{ name, result }]`, where the result is "passed", "not tested: why"
 * or "FAILED: why". `pc` says where things are: see `thisPc` in acceptance.mjs.
 */
export async function runCases(setup, pc, { oldSetup, only } = {}) {
  const program = path.join(pc.programFolder, 'wtfsonos.exe');
  const settings = path.join(pc.dataFolder, 'settings.json');
  const installed = () => readValue(pc.uninstallKey, 'DisplayVersion');
  const running = () => processes(`|${program}|`);
  const version = () => readFileSync(program).toString('base64');

  /** Installs with the one button, and waits until the app has opened by itself. */
  async function install(title = 'Install WTFSONOS') {
    const before = running();
    const run = start(setup);
    look(run.pid, { title, press: title });
    expect((await run.ended) === 0, 'The installer did not end well.');
    await until(() => running().some((pid) => !before.includes(pid)), 'the app did not open by itself');
  }

  /** The uninstaller goes on as a copy of itself, so the first process says nothing. */
  async function uninstall(press) {
    spawn(path.join(pc.programFolder, 'uninstall.exe'), press ? [] : ['/S', '/DELETEAPPDATA'], { detached: true });
    if (press) {
      let pid;
      await until(() => ([pid] = processes(`_?=${pc.programFolder}`)), 'the uninstaller did not open');
      look(pid, { title: 'We are breaking up', press });
      for (let tries = 0; ; tries += 1) {
        try {
          look(pid, { title: "It's over", press: 'Goodbye. Close the uninstaller.' });
          break;
        } catch (error) {
          if (tries > 15) throw error;
        }
      }
    }
    await until(() => !installed() && !existsSync(pc.programFolder), 'the uninstall did not end', 180);
    await until(() => processes('_?=').length === 0, 'the uninstaller is still open');
  }

  /** What a person changes in Windows with the app, without opening it. */
  function use() {
    const { file, config } = pc.assistant;
    writeFileSync(
      file,
      JSON.stringify({ mcpServers: { ...config.mcpServers, wtfsonos: { command: program, args: ['mcp'] } } }),
    );
    reg('add', pc.runKey, '/v', 'WTFSONOS', '/d', `"${program}" --minimized`, '/f');
    mkdirSync(pc.dataFolder, { recursive: true });
    if (!existsSync(settings)) writeFileSync(settings, JSON.stringify({ version: 1, startAtSignIn: true }));
  }

  const cases = {
    'a new install opens by itself, and a full uninstall leaves nothing': async () => {
      await install();
      expect(installed(), 'Windows does not list the app.');
      expect(existsSync(pc.startMenuEntry), 'There is no Start menu entry.');
      expect(!existsSync(pc.desktopEntry), 'There is an icon on the desktop that nobody asked for.');
      use();
      await uninstall(EVERYTHING);
      return [];
    },

    'a silent uninstall leaves nothing, and shows nothing': async () => {
      expect((await start(setup, ['/S']).ended) === 0, 'The silent install failed.');
      use();
      await uninstall();
      return ['firewall'];
    },

    'a repair works over a running app, and choices stay': async () => {
      await install();
      use();
      const server = spawn(program, ['mcp'], { stdio: 'pipe' });
      const before = pc.snapshot();
      const [original, old] = [version(), running()];
      rmSync(path.join(pc.programFolder, 'LICENSE.txt'));
      await install('Repair WTFSONOS');
      server.kill();
      expect(!running().some((pid) => old.includes(pid)), 'The old copy still runs.');
      expect(version() === original, 'The program is damaged.');
      expect(existsSync(path.join(pc.programFolder, 'LICENSE.txt')), 'The missing file did not come back.');
      const lost = compareUpgrade(before, pc.snapshot());
      expect(lost.length === 0, `Choices were lost: ${lost.map(({ item }) => item).join(', ')}`);
    },

    'an update replaces the old version, and choices stay': async () => {
      expect((await start(oldSetup ?? setup, ['/S']).ended) === 0, 'The old version did not install.');
      if (!oldSetup) {
        // Without an older installer: the same one, made to look older.
        writeFileSync(program, 'an old version');
        reg('add', pc.uninstallKey, '/v', 'DisplayVersion', '/d', '0.0.1', '/f');
      }
      use();
      const [before, old] = [pc.snapshot(), version()];
      await install('Update WTFSONOS');
      expect(installed() !== '0.0.1' && version() !== old, 'The old version is still there.');
      const lost = compareUpgrade(before, pc.snapshot());
      expect(lost.length === 0, `Choices were lost: ${lost.map(({ item }) => item).join(', ')}`);
    },

    'an older installer says so and changes nothing': async () => {
      expect((await start(setup, ['/S']).ended) === 0, 'The install failed.');
      reg('add', pc.uninstallKey, '/v', 'DisplayVersion', '/d', '99.0.0', '/f');
      const before = pc.snapshot();
      const run = start(setup);
      const said = look(run.pid, { title: 'OK', key: 'Enter' }).texts.join(' ');
      await run.ended;
      expect(/newer version .*99\.0\.0.* is already installed/.test(said), `It said: ${said}`);
      expect((await start(setup, ['/S']).ended) !== 0, 'The silent installer did not refuse.');
      const changed = compare(before, pc.snapshot());
      expect(changed.length === 0, `Changed: ${changed.map(({ item }) => item).join(', ')}`);
    },

    'cancelling before the start changes nothing': async () => {
      const run = start(setup);
      look(run.pid, { title: 'Install WTFSONOS', key: 'Escape' });
      expect((await run.ended) !== 0, 'It installed.');
      expect(!existsSync(pc.programFolder), 'There is a program folder.');
    },

    'an install that is killed halfway leaves nothing that runs, or the old version': async () => {
      const staged = path.join(pc.programFolder, 'wtfsonos-new', 'wtfsonos.exe');
      const kill = async () => {
        const run = start(setup, ['/S']);
        let over = false;
        void run.ended.then(() => (over = true));
        while (!over && !existsSync(staged)) await sleep(1);
        const early = over;
        run.kill();
        await run.ended;
        expect(!early, 'It ended before it could be killed.');
      };
      await kill();
      expect(!installed() && !existsSync(program) && !existsSync(pc.startMenuEntry), 'Half an app is installed.');
      await install();
      const whole = version();
      await kill();
      expect(version() === whole && installed(), 'The old version is damaged.');
      await install('Repair WTFSONOS');
    },

    'without the internet it installs, or says what is missing': async () => {
      const online = await lookup('go.microsoft.com').then(() => true, () => false);
      if (online) throw new Skipped('this PC is on the internet');
      if (pc.hasWebView()) {
        await install();
        await uninstall(EVERYTHING);
        return [];
      }
      await expectNoWebView();
      return [];
    },

    'without WebView2 and the internet it installs nothing and says why': async () => {
      if (!pc.disposable) throw new Skipped('only the Windows Sandbox may lose its WebView2');
      const online = await lookup('go.microsoft.com').then(() => true, () => false);
      if (online) throw new Skipped('this PC is on the internet');
      const found = readValue(WEBVIEW, 'pv');
      if (found) reg('delete', WEBVIEW, '/v', 'pv', '/f');
      try {
        await expectNoWebView();
      } finally {
        if (found) reg('add', WEBVIEW, '/v', 'pv', '/d', found, '/f');
      }
      return [];
    },

    'a folder with spaces, accents and a quote works': async () => {
      const folder = path.join(path.dirname(pc.programFolder), "Zoë O'Brien & Søn");
      const there = path.join(folder, 'WTFSONOS');
      expect((await start(setup, ['/S'], there).ended) === 0, 'The install failed.');
      expect(existsSync(path.join(there, 'wtfsonos.exe')), 'The program is not in that folder.');
      const repair = await start(setup, ['/S']).ended;
      expect(repair === 0, `The repair failed with code ${repair}.`);
      expect(!existsSync(pc.programFolder), 'The repair went to another folder.');
      spawn(path.join(there, 'uninstall.exe'), ['/S', '/DELETEAPPDATA'], { detached: true });
      await until(() => !installed() && !existsSync(there), 'the uninstall did not end', 180);
      await until(() => processes('_?=').length === 0, 'the uninstaller is still open');
      rmSync(folder, { recursive: true });
      return ['firewall'];
    },

    'kept settings survive the uninstall and bring the two back together': async () => {
      await install();
      use();
      // Only a person who got past the first steps comes back to something.
      writeFileSync(settings, JSON.stringify({ version: 1, welcomed: true, startAtSignIn: true, volumeStep: 7 }));
      await uninstall(PROGRAM);
      const others = compare(baseline, pc.snapshot()).filter(({ item }) => !pc.isKept(item));
      expect(others.length === 0, `Also left: ${others.map(({ item }) => item).join(', ')}`);
      const { welcomed, startAtSignIn, volumeStep, cameBack } = JSON.parse(readFileSync(settings, 'utf8'));
      expect(welcomed && startAtSignIn && volumeStep === 7, 'The settings changed.');
      expect(cameBack, 'The app will not say "Back together".');
      await install();
      await until(() => readValue(pc.runKey, 'WTFSONOS'), 'the app does not start at sign-in again');
      await uninstall(EVERYTHING);
      return [];
    },
  };

  async function expectNoWebView() {
    const run = start(setup);
    look(run.pid, { title: 'Install WTFSONOS', press: 'Install WTFSONOS' });
    let said;
    await until(() => {
      try {
        said = look(run.pid, { title: 'OK', key: 'Enter' }).texts.join(' ');
        return true;
      } catch {
        return false;
      }
    }, 'the installer did not say what is wrong', 120);
    await run.ended;
    expect(/WebView2.*Nothing was installed/s.test(said), `It said: ${said}`);
    expect(!installed() && !existsSync(pc.programFolder), 'Something is installed.');
  }

  /** Whatever a case left, so that the next one starts clean. */
  async function tidy() {
    // A case may have installed it into another folder.
    const folder = readValue(pc.uninstallKey, 'InstallLocation')?.replaceAll('"', '');
    if (folder && existsSync(path.join(folder, 'uninstall.exe'))) {
      spawn(path.join(folder, 'uninstall.exe'), ['/S', '/DELETEAPPDATA'], { detached: true });
      await until(() => !installed() && !existsSync(folder), 'the uninstall did not end', 180);
      await until(() => processes('_?=').length === 0, 'the uninstaller is still open');
    }
    for (const pid of running()) process.kill(pid);
    rmSync(pc.programFolder, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
    rmSync(pc.dataFolder, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
    rmSync(pc.cacheFolder, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
  }

  // Another program's server beside ours: it must still be there at the end.
  mkdirSync(path.dirname(pc.assistant.file), { recursive: true });
  writeFileSync(pc.assistant.file, JSON.stringify(pc.assistant.config));
  const baseline = pc.snapshot();
  const results = [];
  try {
    for (const [name, body] of Object.entries(cases)) {
      if (only && !name.includes(only)) continue;
      let result = 'passed';
      try {
        // Sections that a case cannot clean, or undefined when it does not end with an uninstall.
        const ignored = await body();
        if (ignored) {
          // Windows writes some records a little later.
          await sleep(pc.settle);
          const left = compare(baseline, pc.snapshot(), { silent: ignored.includes('firewall') });
          expect(left.length === 0, `Left behind: ${left.map((d) => `${d.change} ${d.section} ${d.item}`).join('\n  ')}`);
        }
      } catch (error) {
        result = error instanceof Skipped ? `not tested: ${error.message}` : `FAILED: ${error.message}`;
      }
      results.push({ name, result });
      console.log(`${result}\n    ${name}`);
      try {
        await tidy();
      } catch (error) {
        results.push({ name: `cleaning up after "${name}"`, result: `FAILED: ${error.message}` });
        console.log(`FAILED: cleaning up: ${error.message}`);
        break;
      }
    }
  } finally {
    rmSync(pc.assistant.file, { force: true });
  }
  return results;
}
