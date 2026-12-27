// What the installer decides when a version is already on the PC. It compiles the real macro into a
// small program that installs nothing, and is skipped where Tauri has not fetched its NSIS yet.
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const tools = path.join(process.env.LOCALAPPDATA ?? '', 'tauri');
const inTools = (prefix, ...rest) => {
  const folder = existsSync(tools) ? readdirSync(tools).find((name) => name.startsWith(prefix)) : undefined;
  const found = folder && path.join(tools, folder, ...rest);
  return found && existsSync(found) ? found : undefined;
};
const makensis = inTools('NSIS-3', 'makensis.exe');
const pluginsRoot = inTools('NSIS-plugins');
const plugin = pluginsRoot && readdirSync(pluginsRoot).find((name) => name.startsWith('nsis_tauri_utils'));
const skip = makensis && plugin ? false : 'NSIS is not here: build the installer once';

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
  const folder = mkdtempSync(path.join(os.tmpdir(), 'installer-test-'));
  try {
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
!addplugindir "${path.join(pluginsRoot, plugin, 'Plugins', 'x86-unicode')}"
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
    const built = spawnSync(makensis, ['/V2', path.join(folder, 'decide.nsi')], { encoding: 'utf8' });
    assert.equal(built.status, 0, built.stdout + built.stderr);
    execFileSync(program);
    assert.deepEqual(
      readFileSync(result, 'utf8').trim().split(/\r?\n/),
      // -1 would refuse the install as a downgrade.
      [...CASES.map(([, , expected]) => expected), '1'],
    );
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

test('an update never runs the old uninstaller', () => {
  const hooks = readFileSync(new URL('hooks.nsh', import.meta.url), 'utf8');
  const leave = hooks.split('Function WtfsonosPageLeave')[1].split('FunctionEnd')[0];
  // With both set, the template's reinstall page is skipped and goes on without uninstalling.
  assert.match(leave, /StrCpy \$PassiveMode 1/);
  assert.match(leave, /\$WtfsonosRun != "fresh"[^]*StrCpy \$UpdateMode 1/);
  const config = JSON.parse(readFileSync(new URL('../tauri.conf.json', import.meta.url), 'utf8'));
  assert.equal(config.bundle.windows.allowDowngrades, false);
});
