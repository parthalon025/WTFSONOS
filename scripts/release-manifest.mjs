// Writes latest.json, which installed copies of the app read to find an update, with the SHA-256
// checksum that the installer must have.
//
//   node scripts/release-manifest.mjs --check-tag <tag> fail unless the tag names the version of the app
//   node scripts/release-manifest.mjs <setup.exe>       write latest.json beside <setup.exe>
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const read = (file) => readFileSync(path.join(root, file), 'utf8');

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

export function manifest({ repository, version, fileName, installer, date = new Date() }) {
  return {
    version,
    pub_date: date.toISOString(),
    url: `${repository}/releases/download/v${version}/${fileName}`,
    sha256: createHash('sha256').update(installer).digest('hex'),
  };
}

function main([argument, tag]) {
  if (argument === '--check-tag') return void releaseVersion(read('ui/package.json'), read('Cargo.toml'), tag ?? '');
  if (!argument) throw new Error('Name the installer.');

  const version = releaseVersion(read('ui/package.json'), read('Cargo.toml'));
  const fileName = path.basename(argument);
  // Otherwise an installer of another version could be offered under this number.
  if (!fileName.includes(`_${version}_`)) throw new Error(`${fileName} is not the installer of version ${version}.`);
  const repository = /^repository = "(.+)"$/m.exec(read('Cargo.toml'))[1];
  const content = manifest({ repository, version, fileName, installer: readFileSync(argument) });
  writeFileSync(path.join(path.dirname(argument), 'latest.json'), `${JSON.stringify(content, null, 2)}\n`);
  console.log(`Wrote latest.json for version ${version}, SHA-256 ${content.sha256}.`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
