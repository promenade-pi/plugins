#!/usr/bin/env node
/**
 * Package-time gate. Two layers, neither of which needs the app running.
 *
 *   1. The manifest is validated by the **host's own** validator, the same
 *      code that would reject it at install. This package declares an artifact
 *      type to be table-shaped, and that declaration becomes physical storage
 *      — one DuckDB view per relation, named after it — so a bad column name
 *      or an unknown column type has to fail here rather than on someone
 *      else's machine after a download.
 *
 *   2. `check.py` covers the parts of the plugin that do not need pandas: the
 *      train/test split and the conversions every column passes through on
 *      its way to the host. See its own docstring for why those and not
 *      others.
 *
 * What neither layer covers is the feature building itself, which is pandas
 * and is verified live against real logs. That is stated in the README rather
 * than implied by a green check here.
 */

import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

import { validateManifest } from '../../app/src/host/plugins/manifest.ts';

const HERE = dirname(fileURLToPath(import.meta.url));
let failures = 0;

function check(what, condition, detail) {
  if (condition) return;
  failures++;
  console.error(`✗ ${what}${detail ? `\n    ${detail}` : ''}`);
}

// --- the manifest, by the host's own rules -----------------------------

const manifest = JSON.parse(readFileSync(join(HERE, 'manifest.json'), 'utf8'));

/** Every file the package will contain, as the installer would see it. */
function packagedFiles() {
  const files = new Set();
  const walk = (dir, prefix) => {
    for (const entry of readdirSync(join(HERE, dir), { withFileTypes: true })) {
      const at = join(dir, entry.name);
      if (entry.isDirectory()) walk(at, prefix);
      else files.add(relative(HERE, join(HERE, at)));
    }
  };
  files.add('plugin.py');
  files.add('README.md');
  files.add('CHANGELOG.md');
  for (const dir of ['view', 'docs']) {
    try { walk(dir); } catch { /* not built yet */ }
  }
  return files;
}

const result = validateManifest(manifest, packagedFiles());
check('the manifest passes the host\'s own validation', result.ok, result.errors.join('\n    '));

const featureTable = (manifest.artifactTypes ?? []).find((t) => t.id === 'FeatureTable');
check('FeatureTable is declared table-shaped', !!featureTable?.table);
const features = featureTable?.table?.relations?.find((r) => r.name === 'features');
check('its "features" relation is open', features?.open === true,
  'the columns are named after the log\'s activities, which no manifest can know in advance');
check(
  'every action writes into that one relation',
  (manifest.actions ?? []).every((a) => a.outputs?.[0]?.type === 'FeatureTable'),
);

// The required columns are the contract the Python side has to keep; naming
// them here means a rename on one side fails the build rather than the run.
const required = (features?.columns ?? []).filter((c) => c.required).map((c) => c.name).sort();
check('the declared required columns are row_id and subject', JSON.stringify(required) === '["row_id","subject"]',
  JSON.stringify(required));

const source = readFileSync(join(HERE, 'plugin.py'), 'utf8');
for (const column of required) {
  check(`plugin.py produces the required column "${column}"`, source.includes(`"${column}"`));
}

// --- the Python half ---------------------------------------------------

try {
  const out = execFileSync('python3', [join(HERE, 'check.py')], { encoding: 'utf8' });
  process.stdout.write(out);
} catch (e) {
  failures++;
  process.stdout.write(e.stdout ?? '');
  process.stderr.write(e.stderr ?? '');
  console.error('✗ check.py failed');
}

if (failures) {
  console.error(`\n${failures} check(s) failed`);
  process.exit(1);
}
console.log('ok: manifest and python checks pass');
