// Runs every check. Use it before each commit.
//
//   node scripts/check.mjs                    everything
//   node scripts/check.mjs rust               only the named groups: rust, ui, repo
//   node scripts/check.mjs --complete         also fail while any command is not built yet
//   node scripts/check.mjs --update-bindings  only rewrite ui/src/contract/bindings.ts
import { execFileSync, spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const ui = path.join(root, 'ui');
const args = process.argv.slice(2);
const groups = args.filter((arg) => !arg.startsWith('--'));
const wanted = (group) => groups.length === 0 || groups.includes(group);

/** Git Bash puts a different `link` program before the one Rust needs. */
function cargoEnv() {
  const env = { ...process.env, CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS ?? '4' };
  if (process.platform === 'win32') {
    const key = Object.keys(env).find((name) => name.toUpperCase() === 'PATH');
    env[key] = env[key].split(';').filter((folder) => !/[\\/]Git[\\/]usr[\\/]bin[\\/]?$/i.test(folder)).join(';');
  }
  return env;
}

const failed = [];

/** Runs one check and prints its output in one piece when it ends. */
function check(name, command, { cwd = root, env = process.env } = {}) {
  const started = Date.now();
  return new Promise((resolve) => {
    // A shell, because npm and npx are scripts on Windows. The commands are fixed text.
    const child = spawn(command, { cwd, env, shell: true });
    let output = '';
    child.stdout.on('data', (data) => (output += data));
    child.stderr.on('data', (data) => (output += data));
    child.on('close', (code) => {
      const seconds = ((Date.now() - started) / 1000).toFixed(1);
      console.log(`${code === 0 ? 'ok    ' : 'FAILED'} ${name} (${seconds} s)`);
      if (code !== 0) {
        failed.push(name);
        console.log(output.trimEnd().replace(/^/gm, '       '));
      }
      resolve(code === 0);
    });
  });
}

async function rust() {
  const env = cargoEnv();
  await check('rust format', 'cargo fmt --all --check', { env });
  // These two share one target folder, so they take turns.
  await check('clippy', 'cargo clippy --workspace --all-targets --locked -- -D warnings', { env });
  await check('rust tests and bindings', 'cargo test --workspace --locked --no-fail-fast', { env });
}

async function interfaceChecks() {
  if (!existsSync(path.join(ui, 'node_modules')) && !(await check('npm ci', 'npm ci', { cwd: ui }))) return;
  await Promise.all([
    check('ui types', 'npm run typecheck', { cwd: ui }),
    check('ui lint', 'npm run lint', { cwd: ui }),
    check('ui format', 'npm run format:check', { cwd: ui }),
    check('ui tests', 'npm test', { cwd: ui }),
    check('ui in a browser', 'npm run test:browser', { cwd: ui }),
    check('token lint', 'npm run tokens', { cwd: ui }),
  ]);
}

const repository = () =>
  Promise.all([
    check('private-data scan', 'node scripts/private-scan.mjs'),
    check('script tests', 'node --test scripts/private-scan.test.mjs scripts/release-manifest.test.mjs src-tauri/installer/acceptance.test.mjs src-tauri/installer/hooks.test.mjs'),
  ]);

/** Commands that still answer "not built yet". */
function unfinished() {
  const pattern = 'Error::NotImplemented\\("[^"]*"\\)';
  try {
    const lines = execFileSync('git', ['grep', '--untracked', '-hoE', pattern, '--', 'crates', 'src-tauri'], {
      cwd: root,
      encoding: 'utf8',
    });
    return lines.trim().split('\n').map((line) => /"(.*)"/.exec(line)[1]);
  } catch (error) {
    if (error.status === 1) return []; // git grep: no match
    throw error;
  }
}

if (args.includes('--update-bindings')) {
  const env = { ...cargoEnv(), WTFSONOS_UPDATE_BINDINGS: '1' };
  await check('update bindings', 'cargo test -p wtfsonos-core --test bindings', { env });
} else {
  await Promise.all([
    wanted('rust') && rust(),
    wanted('ui') && interfaceChecks(),
    wanted('repo') && repository(),
  ]);
  const open = unfinished();
  console.log(`${open.length} functions are not built yet${open.length ? '. List them: git grep -n NotImplemented' : ''}.`);
  if (args.includes('--complete') && open.length > 0) failed.push('unfinished functions');
}

console.log(failed.length ? `\nFailed: ${failed.join(', ')}` : '\nAll checks passed.');
process.exitCode = failed.length ? 1 : 0;
