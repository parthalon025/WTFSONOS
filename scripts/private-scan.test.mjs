import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';

import { PATCHES, scan, scanPatch } from './private-scan.mjs';

// Joined at run time, so that this file passes the scan itself.
const join = (...parts) => parts.join('');
const names = (text, words) => scan(text, words).map(({ name }) => name);

test('private data is found', () => {
  assert.deepEqual(names(join('http://192.168', '.1.20:1400/')), ['IP address']);
  assert.deepEqual(names(join('10.0', '.0.7')), ['IP address']);
  assert.deepEqual(names(join('RINCON_', '000E58A1B2C301400')), ['speaker id']);
  assert.deepEqual(names(join('00:0E:58', ':A1:B2:C3')), ['hardware address']);
  assert.deepEqual(names(join('someone', '@mail.test')), ['e-mail address']);
  assert.deepEqual(names(join('C:\\Users', '\\somebody\\x')), ['Windows user name']);
  assert.deepEqual(names('in the Den.', ['den']), ['private word']);
});

test('test data is not', () => {
  const fine = '127.0.0.1 192.0.2.9 239.255.255.250 RINCON_FAKE0000000101400 a@example.com C:\\Users\\you 0.53.1 hidden';
  assert.deepEqual(names(fine, ['den']), []);
});

test('what a commit added is found, and what it removed is not', () => {
  const address = join('192.168', '.1.20');
  const patch = ['commit abc123', '--- a/x.txt', '+++ b/x.txt', '@@ -1 +1 @@', `-${address}`, `+${address}`].join('\n');
  assert.deepEqual(scanPatch(patch), [{ where: 'commit abc123, x.txt', name: 'IP address' }]);
});

test('what a merge added itself is found', () => {
  const address = join('192.168', '.1.20');
  const patch = [
    'commit abc123', 'diff --cc x.txt', '--- a/x.txt', '+++ b/x.txt', '@@@ -1,1 -1,1 +1,2 @@@',
    `- ${address}`, ` -${address}`, `++${address}`, '++fine',
    'commit def456', 'diff --git a/y.txt b/y.txt', '--- a/y.txt', '+++ b/y.txt', '@@ -0,0 +1 @@', `+++ ${address}`,
  ].join('\n');
  assert.deepEqual(scanPatch(patch).map(({ where }) => where), ['commit abc123, x.txt', 'commit def456, y.txt']);
});

test('a merge that git really made is read', () => {
  const folder = mkdtempSync(path.join(os.tmpdir(), 'private-scan-'));
  try {
    const git = (...args) =>
      execFileSync('git', ['-c', 'user.name=a', '-c', 'user.email=a@example.com', '-c', 'commit.gpgsign=false', ...args], {
        cwd: folder, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'],
      });
    const commit = (text) => {
      writeFileSync(path.join(folder, 'x.txt'), text);
      git('add', '.');
      git('commit', '-qm', 'x');
    };
    git('init', '-qb', 'one');
    commit('start\n');
    git('checkout', '-qb', 'two');
    commit('two\n');
    git('checkout', '-q', 'one');
    commit('one\n');
    assert.throws(() => git('merge', '-q', 'two'));
    commit(`${join('192.168', '.1.20')}\n`);
    assert.deepEqual(scanPatch(git(...PATCHES, 'HEAD')).map(({ name }) => name), ['IP address']);
  } finally {
    rmSync(folder, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  }
});

test('the line is reported', () => {
  assert.equal(scan(join('one\ntwo 172.16', '.0.1'))[0].line, 2);
});
