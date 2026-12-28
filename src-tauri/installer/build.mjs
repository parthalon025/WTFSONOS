// Builds the installer. Everything after the script's name goes to `tauri build`.
//
//   node src-tauri/installer/build.mjs --ci -- --locked
//
// Rust writes the paths of source files into a program, for its error messages. They name the user of
// the PC that built it, so they are shortened here, and the build fails when one is left.
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(fileURLToPath(new URL('../..', import.meta.url)));

/** Folders of this PC, and what a program may say instead. When several match, rustc takes the last. */
export function localFolders({ home, sysroot, cargoHome, target, source }) {
  return [
    [home, 'home'],
    [sysroot, 'rust'],
    [cargoHome, 'cargo'],
    [target, 'target'],
    [source, 'wtfsonos'],
  ];
}

/** For `CARGO_ENCODED_RUSTFLAGS`, which allows spaces in a path. */
export const remapFlags = (folders) =>
  folders.map(([folder, name]) => `--remap-path-prefix=${folder}=${name}`).join('\x1f');

/** The folders that are named in `program`, whichever way the path is written. */
export function pathsIn(program, folders) {
  const plain = (text) => text.toLowerCase().replaceAll('/', '\\');
  const contents = plain(program.toString('latin1'));
  return folders
    .map(([folder]) => folder)
    .filter((folder) =>
      ['utf8', 'utf16le'].some((encoding) =>
        contents.includes(plain(Buffer.from(folder.replaceAll('/', '\\'), encoding).toString('latin1'))),
      ),
    );
}

function main() {
  const output = (command, args) => execFileSync(command, args, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 });
  const target = path.resolve(JSON.parse(output('cargo', ['metadata', '--no-deps', '--format-version=1'])).target_directory);
  const folders = localFolders({
    home: os.homedir(),
    sysroot: path.resolve(output('rustc', ['--print', 'sysroot']).trim()),
    cargoHome: path.resolve(process.env.CARGO_HOME ?? path.join(os.homedir(), '.cargo')),
    target,
    source: root,
  });

  const tauri = path.join(root, 'ui', 'node_modules', '@tauri-apps', 'cli', 'tauri.js');
  if (!existsSync(tauri)) throw new Error('Run `npm ci` in ui first.');
  const env = { ...process.env, CARGO_ENCODED_RUSTFLAGS: remapFlags(folders) };
  // Git Bash puts a different `link` program before the one Rust needs.
  const key = Object.keys(env).find((name) => name.toUpperCase() === 'PATH');
  env[key] = env[key].split(';').filter((folder) => !/[\\/]Git[\\/]usr[\\/]bin[\\/]?$/i.test(folder)).join(';');
  const built = spawnSync(process.execPath, [tauri, 'build', ...process.argv.slice(2)], {
    cwd: path.join(root, 'src-tauri'),
    env,
    stdio: 'inherit',
  });
  if (built.status !== 0) {
    process.exitCode = built.status ?? 1;
    return;
  }

  const program = path.join(target, 'release', 'wtfsonos.exe');
  const found = pathsIn(readFileSync(program), folders);
  if (found.length > 0) {
    console.error(`${program} names folders of this PC:\n${found.join('\n')}`);
    process.exitCode = 1;
  } else {
    console.log('The program names no folder of this PC.');
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main();
