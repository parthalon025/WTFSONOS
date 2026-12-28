import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

import { checkSignature, manifest, parseKey, releaseVersion } from './release-manifest.mjs';

// Public test data of tauri-plugin-updater: a key, and its signature of `test` for version 2.0.0.
const KEY =
  'dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEE0OUVGNDc0NkZBNkU2RDcKUldUWDVxWnZkUFNlcERHV2cyYno4bjZBclFuQk13Z1FLMWdlVm9zb3JjYkx6Y3VuRCtLSitjWWU=';
const SIGNATURE =
  'dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUWDVxWnZkUFNlcFBGMnpzanZQL0wvVFF0QkxSbldSdmFxKzRvbUsxVUV1Z3RRcC9VU3JHaUkxdjc2MnNEeTNpZDNhb3I3YlJDOUVUeWVvdDZsTUhIcldvWjVoalVNMVFjPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzkxNjQ5MDUxCWZpbGU6cGF5bG9hZAl2ZXJzaW9uOjIuMC4wCkREcTJDTE9FbDVjUW1DMmVKUkhsblpQVlZpT1pzdTFDanBQS1FvZWk0QS9YQmZrRHFHTzBCK1FNcmNySGdFUTVxVjNtbmU3NXRkRldoSnBxVVhoOUFBPT0=';
// Public test data of minisign: another key, and its signature of `test` without a version.
const OTHER_KEY =
  'dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXkgRTc2MjBGMTg0MkI0RTgxRgpSV1FmNkxSQ0dBOWk1M21sWWVjTzRJelQ1MVRHUHB2V3VjTlNDaDFDQk0wUVRhTG43M1k3R0ZPMw==';
const OTHER_SIGNATURE =
  'dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIG1pbmlzaWduIHNlY3JldCBrZXkKUlVRZjZMUkNHQTlpNTU5cjNnN1YxcU55SkRBcEdpcDhNZnFjYWRJZ1Q5Q3VoVjNFTWhIb04xbUdUa1VpZEYvejdTcmxRZ1hkeThvZmpiN2JOSkp5bERPb2NyQ284S0x6WndvPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNjMzNzAwODM1CWZpbGU6dGVzdAlwcmVoYXNoZWQKd0xNRGp5OUZMQXV4WjNxNE5sRXZrZ3R5aHJyMGd0VHU2S0M0S0JKZElUYmJPZUFpMXpCSVlvMHY0aVRndDhqSnBJaWRSSm5wOTRBQlFrSkFnQW9vQlE9PQ==';
const FILE = Buffer.from('test');

const changed = (base64, from, to) =>
  Buffer.from(Buffer.from(base64, 'base64').toString().replace(from, to)).toString('base64');

test('a signature counts only for its own file, version and key', () => {
  checkSignature(FILE, SIGNATURE, KEY, '2.0.0');
  const refuses = (reason, ...args) => assert.throws(() => checkSignature(...args), reason);
  refuses(/another file/, Buffer.from('changed'), SIGNATURE, KEY, '2.0.0');
  refuses(/not for version 2\.0\.1/, FILE, SIGNATURE, KEY, '2.0.1');
  refuses(/comment of the signature was changed/, FILE, changed(SIGNATURE, 'version:2.0.0', 'version:2.0.1'), KEY, '2.0.1');
  refuses(/does not belong/, FILE, SIGNATURE, OTHER_KEY, '2.0.0');
  refuses(/not for version 2\.0\.0/, FILE, OTHER_SIGNATURE, OTHER_KEY, '2.0.0');
  refuses(/not a signature/, FILE, '', KEY, '2.0.0');
});

test('a key that is none is named as the problem', () => {
  parseKey(KEY);
  for (const wrong of ['', 'x', SIGNATURE]) assert.throws(() => parseKey(wrong), /plugins\.updater\.pubkey/);
});

test('the manifest names the installer of its own release, where the app looks for it', () => {
  const repository = 'https://github.com/owner/app';
  const made = manifest({ repository, version: '1.2.3', fileName: 'app_1.2.3_x64-setup.exe', signature: 's' });
  assert.deepEqual(made.platforms, {
    'windows-x86_64': { url: `${repository}/releases/download/v1.2.3/app_1.2.3_x64-setup.exe`, signature: 's' },
  });
  assert.equal(made.version, '1.2.3');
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

test('the app and the release workflow agree', () => {
  const { updater } = JSON.parse(file('src-tauri/tauri.conf.json')).plugins;
  // Otherwise an old installer could be offered under a new number.
  assert.equal(updater.requireSignedVersion, true);
  // Another address or a weaker check has no place in the configuration.
  assert.deepEqual(Object.keys(updater).sort(), ['pubkey', 'requireSignedVersion']);
  const workflow = file('.github/workflows/release.yml');
  assert.match(workflow, /signer sign --app-version/);
  assert.match(workflow, /latest\.json/);
});
