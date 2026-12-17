// License consistency check for khinne-rs. Zero dependencies (Node.js 18+).
// Copyright (c) 2026 Khinne (ImKhinne). Apache-2.0 (see LICENSE).

import { existsSync, readFileSync, readdirSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const failures = [];
const checked = [];

function fail(message) {
  failures.push(message);
}

function sectionValue(text, section, key) {
  const lines = text.split(/\r?\n/);
  let current = '';
  const pattern = new RegExp(`^${key}\\s*=\\s*"([^"]+)"\\s*(?:#.*)?$`);
  for (const line of lines) {
    const trimmed = line.trim();
    if (/^\[.*\]$/.test(trimmed)) {
      current = trimmed.slice(1, -1).trim();
      continue;
    }
    if (current !== section) continue;
    const match = pattern.exec(trimmed);
    if (match) return match[1];
  }
  return null;
}

const rootCargo = readFileSync(path.join(root, 'Cargo.toml'), 'utf8');
const expected = sectionValue(rootCargo, 'workspace.package', 'license');
if (!expected) {
  fail('root Cargo.toml: missing [workspace.package] license');
}

const knownMarkers = {
  'Apache-2.0': [
    'Apache License',
    'Version 2.0, January 2004',
    'END OF TERMS AND CONDITIONS',
  ],
};

if (expected && !(expected in knownMarkers)) {
  fail(`root Cargo.toml: unsupported license "${expected}"`);
}

const licensePath = path.join(root, 'LICENSE');
if (!existsSync(licensePath)) {
  fail('LICENSE: missing');
} else {
  const text = readFileSync(licensePath, 'utf8');
  const header = /^Copyright \(c\) 2026 Khinne \(ImKhinne\)/;
  if (!header.test(text)) {
    fail('LICENSE: first line must be "Copyright (c) 2026 Khinne (ImKhinne)"');
  }
  for (const marker of knownMarkers[expected] || []) {
    if (!text.includes(marker)) {
      fail(`LICENSE: missing marker "${marker}" for ${expected}`);
    }
  }
  if (/\b(?:MIT License|GNU (?:General Public|Lesser General Public) License)\b/i.test(text)) {
    fail('LICENSE: contains a conflicting license title');
  }
  checked.push('LICENSE');
}

function checkCrateLicense(manifestPath, relative) {
  const text = readFileSync(manifestPath, 'utf8');
  const dotted = /^\s*license\.workspace\s*=\s*true\s*(?:#.*)?$/m.test(text);
  const table = /^\s*license\s*=\s*\{\s*workspace\s*=\s*true\s*\}\s*(?:#.*)?$/m.test(text);
  const literalMatch = /^\s*license\s*=\s*"([^"]+)"\s*(?:#.*)?$/m.exec(text);
  const forms = [dotted, table, Boolean(literalMatch)].filter(Boolean).length;

  if (forms === 0) {
    fail(`${relative}: missing license field`);
    return;
  }
  if (forms > 1) {
    fail(`${relative}: ambiguous license declarations`);
    return;
  }
  if (literalMatch) {
    if (literalMatch[1] !== expected) {
      fail(`${relative}: license "${literalMatch[1]}" != "${expected}"`);
      return;
    }
    checked.push(relative);
    return;
  }
  if (expected) checked.push(`${relative} (workspace = ${expected})`);
}

checkCrateLicense(path.join(root, 'Cargo.toml'), 'Cargo.toml');
const cratesDir = path.join(root, 'crates');
if (!existsSync(cratesDir)) {
  fail('crates/: missing');
} else {
  const manifests = readdirSync(cratesDir, { withFileTypes: true })
    .filter((entry) => entry.isDirectory())
    .map((entry) => entry.name)
    .sort();
  if (manifests.length === 0) fail('crates/: no crate manifests found');
  for (const name of manifests) {
    const manifest = path.join(cratesDir, name, 'Cargo.toml');
    const relative = `crates/${name}/Cargo.toml`;
    if (!existsSync(manifest)) {
      fail(`${relative}: missing`);
      continue;
    }
    checkCrateLicense(manifest, relative);
  }
}

const packageJsonPath = path.join(root, 'package.json');
if (existsSync(packageJsonPath)) {
  try {
    const pkg = JSON.parse(readFileSync(packageJsonPath, 'utf8'));
    if (pkg.license !== expected) {
      fail(`package.json: license "${pkg.license}" != "${expected}"`);
    } else {
      checked.push('package.json');
    }
  } catch (err) {
    fail(`package.json: invalid JSON (${err.message})`);
  }
}

const notices = path.join(root, 'THIRD_PARTY_NOTICES.md');
if (!existsSync(notices)) {
  fail('THIRD_PARTY_NOTICES.md: missing');
} else {
  checked.push('THIRD_PARTY_NOTICES.md');
}

if (failures.length > 0) {
  for (const message of failures) console.error(`[FAIL] ${message}`);
  process.exitCode = 1;
} else {
  for (const item of checked) console.log(`[OK  ] license consistent: ${item}`);
  console.log(`[OK  ] license consistency: ${expected}`);
}
