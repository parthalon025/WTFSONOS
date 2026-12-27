// Writes latest.json, which installed copies of the app read to find an update. It first checks the
// signature of the installer the way the app does, because a release that the app refuses would leave
// every installed copy on its old version.
//
//   node scripts/release-manifest.mjs --check-key       fail while tauri.conf.json has no public key
//   node scripts/release-manifest.mjs --check-tag <tag> fail unless the tag names the version of the app
//   node scripts/release-manifest.mjs <setup.exe>       check <setup.exe>.sig, write latest.json beside it
import { createHash, createPublicKey, verify } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const read = (file) => readFileSync(path.join(root, file), 'utf8');

/** The lines of a file that Tauri's signer wrote, which is minisign text in base64. */
const lines = (base64) => Buffer.from(base64, 'base64').toString('utf8').trim().split(/\r?\n/);

/** A public key: two letters for the algorithm, eight bytes that name the key, and the key. */
export function parseKey(base64) {
  const bytes = Buffer.from(lines(base64)[1] ?? '', 'base64');
  if (bytes.length !== 42 || bytes.subarray(0, 2).toString() !== 'Ed') {
    throw new Error('plugins.updater.pubkey in src-tauri/tauri.conf.json is not a public key of Tauri\'s signer.');
  }
  const x = bytes.subarray(10).toString('base64url');
  return { id: bytes.subarray(2, 10), key: createPublicKey({ key: { kty: 'OKP', crv: 'Ed25519', x }, format: 'jwk' }) };
}

/** Throws unless `signature` was made for this file and version with the private half of the key. */
export function checkSignature(file, signature, publicKey, version) {
  const { id, key } = parseKey(publicKey);
  const [, first = '', comment = '', second = ''] = lines(signature);
  const bytes = Buffer.from(first, 'base64');
  if (bytes.length !== 74 || bytes.subarray(0, 2).toString() !== 'ED') throw new Error('This is not a signature.');
  if (!bytes.subarray(2, 10).equals(id)) {
    throw new Error('TAURI_SIGNING_PRIVATE_KEY does not belong to the public key in src-tauri/tauri.conf.json.');
  }
  const hash = createHash('blake2b512').update(file).digest();
  if (!verify(null, hash, key, bytes.subarray(10))) throw new Error('The signature is of another file.');
  const trusted = comment.replace(/^trusted comment: /, '');
  const signed = Buffer.concat([bytes.subarray(10), Buffer.from(trusted)]);
  if (!verify(null, signed, key, Buffer.from(second, 'base64'))) throw new Error('The comment of the signature was changed.');
  if (!trusted.split('\t').includes(`version:${version}`)) {
    throw new Error(`The signature is not for version ${version}.`);
  }
}

/**
 * The version of the app. The installer and `latest.json` take it from `ui/package.json`, and the
 * program confirms with the one in `Cargo.toml` that an update has started. If they differed, every
 * installed copy would take the update back.
 */
export function releaseVersion(packageJson, cargoToml, tag) {
  const { version } = JSON.parse(packageJson);
  const cargo = /^\[workspace\.package\]\s[^[]*?^version = "(.+)"$/m.exec(cargoToml)?.[1];
  if (cargo !== version) {
    throw new Error(`The version in ui/package.json is ${version}, and in Cargo.toml it is ${cargo}. Make them the same.`);
  }
  if (tag !== undefined && tag !== `v${version}`) throw new Error(`The tag is ${tag}, but the version is ${version}.`);
  return version;
}

export function manifest({ repository, version, fileName, signature, date = new Date() }) {
  const url = `${repository}/releases/download/v${version}/${fileName}`;
  return {
    version,
    pub_date: date.toISOString(),
    platforms: { 'windows-x86_64': { url, signature } },
  };
}

function main([argument, tag]) {
  if (argument === '--check-tag') return void releaseVersion(read('ui/package.json'), read('Cargo.toml'), tag ?? '');
  const publicKey = JSON.parse(read('src-tauri/tauri.conf.json')).plugins.updater.pubkey;
  if (!publicKey) {
    throw new Error(
      'There is no public key for updates yet: plugins.updater.pubkey in src-tauri/tauri.conf.json is empty. ' +
        'README.md, "Release", says how to make one.',
    );
  }
  if (argument === '--check-key') return void parseKey(publicKey);
  if (!argument) throw new Error('Name the installer.');

  const version = releaseVersion(read('ui/package.json'), read('Cargo.toml'));
  const repository = /^repository = "(.+)"$/m.exec(read('Cargo.toml'))[1];
  const signature = readFileSync(`${argument}.sig`, 'utf8').trim();
  checkSignature(readFileSync(argument), signature, publicKey, version);
  const content = manifest({ repository, version, fileName: path.basename(argument), signature });
  writeFileSync(path.join(path.dirname(argument), 'latest.json'), `${JSON.stringify(content, null, 2)}\n`);
  console.log(`The signature is right. Wrote latest.json for version ${version}.`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
