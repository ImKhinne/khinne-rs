// Tests for the zero-dependency Khinne launcher (Node.js 18+, node:test).
// Copyright (c) 2026 Khinne (ImKhinne). Apache-2.0 (see LICENSE).

import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import {
  existsSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import path from 'node:path';
import test from 'node:test';

import {
  atomicInstall,
  assertSecureUrl,
  binaryName,
  ensureBinary,
  isVerifiedCache,
  normalizeRepo,
  normalizeVersion,
  parseSha256Sums,
  resolveTarget,
  runManaged,
  verifyBufferAgainstSums,
  verifySha256,
} from './launcher.mjs';

const TARGET_X64 = 'x86_64-unknown-linux-musl';
const TARGET_ARM64 = 'aarch64-unknown-linux-musl';
const TMP_ROOT = process.env.TMPDIR || '/tmp';

function tempDir(t) {
  const dir = mkdtempSync(path.join(TMP_ROOT, 'khinne-launcher-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

function sha256Hex(buffer) {
  return createHash('sha256').update(buffer).digest('hex');
}

function fakeChild(code, { delayMs = 0, signal = null } = {}) {
  const listeners = {};
  const child = {
    exitCode: null,
    once(event, fn) {
      listeners[event] = fn;
      return child;
    },
    kill() {},
  };
  setTimeout(() => {
    child.exitCode = code;
    if (listeners.exit) listeners.exit(code, signal);
  }, delayMs);
  return child;
}

function errorChild(message) {
  const listeners = {};
  const child = {
    exitCode: null,
    once(event, fn) {
      listeners[event] = fn;
      return child;
    },
    kill() {},
  };
  setTimeout(() => {
    if (listeners.error) listeners.error(new Error(message));
  }, 0);
  return child;
}

function releaseFetchMock({ sums, payload }) {
  const calls = [];
  const fetchImpl = async (url) => {
    const href = String(url);
    calls.push(href);
    if (href.endsWith('/SHA256SUMS')) {
      return { ok: true, status: 200, url: href, text: async () => sums };
    }
    return {
      ok: true,
      status: 200,
      url: href,
      arrayBuffer: async () =>
        payload.buffer.slice(payload.byteOffset, payload.byteOffset + payload.byteLength),
    };
  };
  fetchImpl.calls = calls;
  return fetchImpl;
}

test('resolveTarget maps Linux x64 and arm64, accepts Termux android, rejects others', () => {
  assert.equal(resolveTarget('linux', 'x64'), TARGET_X64);
  assert.equal(resolveTarget('linux', 'arm64'), TARGET_ARM64);
  assert.equal(resolveTarget('android', 'arm64'), TARGET_ARM64);
  assert.throws(() => resolveTarget('linux', 'ia32'), /unsupported architecture "ia32"/);
  assert.throws(() => resolveTarget('android', 'ia32'), /unsupported architecture "ia32"/);
  assert.throws(() => resolveTarget('darwin', 'arm64'), /unsupported platform "darwin"/);
  assert.throws(() => resolveTarget('win32', 'x64'), /unsupported platform "win32"/);
});

test('normalizeVersion requires an explicit semantic version', () => {
  assert.equal(normalizeVersion('0.1.0'), '0.1.0');
  assert.equal(normalizeVersion('v0.1.0'), '0.1.0');
  assert.equal(normalizeVersion(' 1.2.3-rc.1 '), '1.2.3-rc.1');
  assert.throws(() => normalizeVersion('latest'), /invalid KHINNE_VERSION/);
  assert.throws(() => normalizeVersion('..'), /invalid KHINNE_VERSION/);
  assert.throws(() => normalizeVersion(''), /invalid KHINNE_VERSION/);
});

test('normalizeRepo accepts owner/repo and rejects malformed values', () => {
  assert.equal(normalizeRepo('ImKhinne/khinne-rs'), 'ImKhinne/khinne-rs');
  assert.throws(() => normalizeRepo('ImKhinne'), /invalid KHINNE_REPO/);
  assert.throws(() => normalizeRepo('ImKhinne/khinne-rs/extra'), /invalid KHINNE_REPO/);
  assert.throws(() => normalizeRepo('ImKhinne/khinne rs'), /invalid KHINNE_REPO/);
});

test('binaryName follows the release asset naming contract', () => {
  assert.equal(binaryName(TARGET_X64), 'khinne-x86_64-unknown-linux-musl');
  assert.equal(binaryName(TARGET_ARM64), 'khinne-aarch64-unknown-linux-musl');
});

test('parseSha256Sums accepts strict entries and normalizes hex case', () => {
  const hex = 'A'.repeat(64);
  const sums = parseSha256Sums(`${hex}  khinne-x86_64-unknown-linux-musl\n\n${'b'.repeat(64)}  SHA256SUMS\n`);
  assert.equal(sums.size, 2);
  assert.equal(sums.get('khinne-x86_64-unknown-linux-musl'), 'a'.repeat(64));
  assert.equal(sums.get('SHA256SUMS'), 'b'.repeat(64));
});

test('parseSha256Sums rejects malformed lines', () => {
  assert.throws(() => parseSha256Sums('not-a-checksum  file\n'), /malformed SHA256SUMS line 1/);
  assert.throws(() => parseSha256Sums(`${'a'.repeat(64)} file\n`), /malformed SHA256SUMS line 1/);
  assert.throws(() => parseSha256Sums(`${'a'.repeat(63)}  file\n`), /malformed SHA256SUMS line 1/);
  assert.throws(() => parseSha256Sums(`${'a'.repeat(64)}  nested/file\n`), /malformed SHA256SUMS line 1/);
  assert.throws(
    () => parseSha256Sums(`${'a'.repeat(64)}  dup\n${'b'.repeat(64)}  dup\n`),
    /conflicting checksum entries for dup/,
  );
});

test('SHA256SUMS verification rejects missing filenames and wrong checksums', () => {
  const payload = Buffer.from('static-binary');
  const good = `${sha256Hex(payload)}  ${binaryName(TARGET_X64)}\n`;

  assert.equal(verifyBufferAgainstSums(good, binaryName(TARGET_X64), payload), sha256Hex(payload));
  assert.throws(
    () => verifyBufferAgainstSums(good, binaryName(TARGET_ARM64), payload),
    /SHA256SUMS has no entry/,
  );
  const wrong = `${'0'.repeat(64)}  ${binaryName(TARGET_X64)}\n`;
  assert.throws(
    () => verifyBufferAgainstSums(wrong, binaryName(TARGET_X64), payload),
    /SHA-256 mismatch/,
  );
  assert.equal(verifySha256(sha256Hex(payload), payload), true);
  assert.equal(verifySha256('0'.repeat(64), payload), false);
  assert.equal(verifySha256('zz', payload), false);
});

test('assertSecureUrl allows only GitHub HTTPS release URLs', () => {
  const good =
    'https://github.com/ImKhinne/khinne-rs/releases/download/v0.1.0/khinne-x86_64-unknown-linux-musl';
  assert.equal(assertSecureUrl(good).protocol, 'https:');

  assert.throws(() => assertSecureUrl(good.replace('https:', 'http:')), /non-HTTPS/);
  assert.throws(() => assertSecureUrl(good.replace('https:', 'ftp:')), /non-HTTPS/);
  assert.throws(
    () => assertSecureUrl('https://evil.example/ImKhinne/khinne-rs/releases/download/v0.1.0/khinne-x86_64-unknown-linux-musl'),
    /untrusted release host/,
  );
  assert.throws(
    () => assertSecureUrl('https://github.com.evil.example/ImKhinne/khinne-rs/releases/download/v0.1.0/khinne-x86_64-unknown-linux-musl'),
    /untrusted release host/,
  );
  assert.throws(
    () => assertSecureUrl('https://user:pass@github.com/ImKhinne/khinne-rs/releases/download/v0.1.0/khinne-x86_64-unknown-linux-musl'),
    /credentialed/,
  );
  assert.throws(
    () => assertSecureUrl('https://github.com/ImKhinne/khinne-rs/raw/v0.1.0/khinne-x86_64-unknown-linux-musl'),
    /unexpected release path/,
  );
  assert.throws(() => assertSecureUrl('not a url'), /invalid release URL/);
});

test('atomicInstall replaces atomically, preserves .bak, sets 0755 and cleans temp files', () => {
  const dir = mkdtempSync(path.join(TMP_ROOT, 'khinne-atomic-'));
  try {
    const dest = path.join(dir, 'khinne-x86_64-unknown-linux-musl');
    const first = atomicInstall(Buffer.from('v1'), dest);
    assert.equal(first.replaced, false);
    assert.equal(readFileSync(dest, 'utf8'), 'v1');
    assert.equal(statSync(dest).mode & 0o777, 0o755);
    assert.equal(existsSync(`${dest}.bak`), false);

    const second = atomicInstall(Buffer.from('v2'), dest);
    assert.equal(second.replaced, true);
    assert.equal(readFileSync(dest, 'utf8'), 'v2');
    assert.equal(readFileSync(`${dest}.bak`, 'utf8'), 'v1');
    assert.equal(statSync(dest).mode & 0o777, 0o755);

    const leftovers = readdirSync(dir).filter((name) => name.endsWith('.tmp'));
    assert.deepEqual(leftovers, []);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
  assert.equal(existsSync(dir), false);
});

test('runManaged rolls back to .bak when the new binary fails fast', async (t) => {
  const dir = tempDir(t);
  const binPath = path.join(dir, 'khinne');
  const backupPath = `${binPath}.bak`;
  writeFileSync(binPath, 'new-binary');
  writeFileSync(backupPath, 'old-binary');
  writeFileSync(`${binPath}.sha256`, 'stale');

  const seen = [];
  const spawnImpl = (command) => {
    seen.push({ command, content: readFileSync(command, 'utf8') });
    return fakeChild(seen.length === 1 ? 42 : 0);
  };
  const logs = [];

  const code = await runManaged({
    binPath,
    args: ['doctor'],
    spawnImpl,
    fastFailMs: 1500,
    signalTarget: { on() {}, off() {} },
    log: (message) => logs.push(message),
  });

  assert.equal(code, 0);
  assert.equal(seen.length, 2);
  assert.equal(seen[0].content, 'new-binary');
  assert.equal(seen[1].content, 'old-binary');
  assert.equal(readFileSync(binPath, 'utf8'), 'old-binary');
  assert.equal(existsSync(`${binPath}.sha256`), false);
  assert.equal(logs.length, 1);
  assert.match(logs[0], /rolling back/);
});

test('runManaged does not roll back on slow failures or spawn errors', async (t) => {
  const dir = tempDir(t);
  const binPath = path.join(dir, 'khinne');
  writeFileSync(binPath, 'new-binary');
  writeFileSync(`${binPath}.bak`, 'old-binary');

  let calls = 0;
  const slowCode = await runManaged({
    binPath,
    spawnImpl: () => {
      calls += 1;
      return fakeChild(3, { delayMs: 30 });
    },
    fastFailMs: 5,
    signalTarget: { on() {}, off() {} },
    log: () => {},
  });
  assert.equal(slowCode, 3);
  assert.equal(calls, 1);
  assert.equal(readFileSync(binPath, 'utf8'), 'new-binary');

  const errorCode = await runManaged({
    binPath,
    spawnImpl: () => errorChild('boom'),
    fastFailMs: 1500,
    signalTarget: { on() {}, off() {} },
    log: () => {},
  });
  assert.equal(errorCode, 127);
  assert.equal(readFileSync(binPath, 'utf8'), 'new-binary');
});

test('ensureBinary verifies, installs atomically and reuses the verified cache by default', async (t) => {
  const cacheDir = tempDir(t);
  const payload = Buffer.from('fake-static-musl-binary');
  const asset = binaryName(TARGET_X64);
  const sums = `${sha256Hex(payload)}  ${asset}\n`;
  const fetchImpl = releaseFetchMock({ sums, payload });

  const binPath = await ensureBinary({
    version: '0.1.0',
    target: TARGET_X64,
    cacheDir,
    fetchImpl,
  });

  assert.equal(readFileSync(binPath, 'utf8'), 'fake-static-musl-binary');
  assert.equal(statSync(binPath).mode & 0o777, 0o755);
  assert.equal(isVerifiedCache(binPath), true);
  assert.equal(fetchImpl.calls.length, 2);
  assert.equal(
    fetchImpl.calls[0],
    'https://github.com/ImKhinne/khinne-rs/releases/download/v0.1.0/SHA256SUMS',
  );
  assert.equal(fetchImpl.calls[1], `https://github.com/ImKhinne/khinne-rs/releases/download/v0.1.0/${asset}`);

  const cachedFetch = releaseFetchMock({ sums, payload });
  const again = await ensureBinary({
    version: '0.1.0',
    target: TARGET_X64,
    cacheDir,
    fetchImpl: cachedFetch,
  });
  assert.equal(again, binPath);
  assert.equal(cachedFetch.calls.length, 0);

  const refreshFetch = releaseFetchMock({ sums, payload });
  await ensureBinary({
    version: '0.1.0',
    target: TARGET_X64,
    cacheDir,
    autoUpdate: true,
    fetchImpl: refreshFetch,
  });
  assert.equal(refreshFetch.calls.length, 2);
  assert.equal(readFileSync(`${binPath}.bak`, 'utf8'), 'fake-static-musl-binary');
});

test('ensureBinary refuses checksum mismatches and missing entries without leaving files', async (t) => {
  const cacheDir = tempDir(t);
  const payload = Buffer.from('tampered-binary');
  const asset = binaryName(TARGET_ARM64);
  const badSums = `${'f'.repeat(64)}  ${asset}\n`;

  await assert.rejects(
    ensureBinary({
      version: '0.1.0',
      target: TARGET_ARM64,
      cacheDir,
      fetchImpl: releaseFetchMock({ sums: badSums, payload }),
    }),
    /SHA-256 mismatch/,
  );

  const missingEntrySums = `${sha256Hex(payload)}  something-else\n`;
  await assert.rejects(
    ensureBinary({
      version: '0.1.0',
      target: TARGET_ARM64,
      cacheDir,
      fetchImpl: releaseFetchMock({ sums: missingEntrySums, payload }),
    }),
    /SHA256SUMS has no entry/,
  );

  const expectedBin = path.join(cacheDir, TARGET_ARM64, '0.1.0', 'khinne');
  assert.equal(existsSync(expectedBin), false);
  assert.equal(existsSync(`${expectedBin}.bak`), false);
  assert.equal(existsSync(`${expectedBin}.sha256`), false);

  const walk = (dir) =>
    existsSync(dir)
      ? readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
          const full = path.join(dir, entry.name);
          return entry.isDirectory() ? walk(full) : [full];
        })
      : [];
  const leftovers = walk(cacheDir).filter(
    (name) => path.basename(name).startsWith('khinne') || name.endsWith('.tmp'),
  );
  assert.deepEqual(leftovers, []);
});
