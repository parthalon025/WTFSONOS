import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

import { manifest, releaseVersion } from './release-manifest.mjs';

test('the manifest names the installer of its own release, where the app looks for it', () => {
  const repository = 'https://github.com/owner/app';
  const made = manifest({ repository, version: '1.2.3', fileName: 'app_1.2.3_x64-setup.exe', installer: Buffer.from('test') });
  assert.equal(made.url, `${repository}/releases/download/v1.2.3/app_1.2.3_x64-setup.exe`);
  assert.equal(made.version, '1.2.3');
  assert.equal(made.sha256, '9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08');
});

const file = (name) => readFileSync(new URL(`../${name}`, import.meta.url), 'utf8');

test('a release has one version: in the interface, in the program and in its tag', () => {
  const cargo = (version) => `[workspace]\nresolver = "3"\n\n[workspace.package]\nversion = "${version}"\nedition = "2024"\n`;
  const ui = '{ "version": "1.2.3" }';
  assert.equal(releaseVersion(ui, cargo('1.2.3')), '1.2.3');
  assert.equal(releaseVersion(ui, cargo('1.2.3'), 'v1.2.3'), '1.2.3');
  assert.throws(() => releaseVersion(ui, cargo('1.2.2'), 'v1.2.3'), /1\.2\.3, and in Cargo\.toml it is 1\.2\.2/);
  for (const tag of ['v1.2.4', '1.2.3', '']) assert.throws(() => releaseVersion(ui, cargo('1.2.3'), tag), /The tag is/);
  releaseVersion(file('ui/package.json'), file('Cargo.toml'));
  assert.match(file('.github/workflows/release.yml'), /release-manifest\.mjs --check-tag "\$GITHUB_REF_NAME"/);
});

test('the release workflow publishes what the app looks for', () => {
  const workflow = file('.github/workflows/release.yml');
  assert.match(workflow, /release-manifest\.mjs installer\/\*-setup\.exe/);
  assert.match(workflow, /latest\.json/);
});
