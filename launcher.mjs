#!/usr/bin/env node
// Khinne launcher - zero-dependency, Node.js 18+ standard library only.
// Copyright (c) 2026 Khinne (ImKhinne). Apache-2.0 (see LICENSE).
//
// Usage:
//   node launcher.mjs [khinne args...]
//   KHINNE_BIN=target/debug/khinne node launcher.mjs doctor --config config.example.toml
//
// Security defaults:
//   - KHINNE_VERSION pins an explicit release (default: 0.1.0, matching Cargo.toml).
//   - KHINNE_AUTO_UPDATE=false: verified cached binaries are reused; set to "true"
//     only to force re-downloading the SAME pinned release.
//   - Downloads come from https://github.com/<KHINNE_REPO>/releases/download/v<version>/
//     only; non-HTTPS URLs, foreign hosts and credentialed URLs are rejected.
//   - Every binary must match a strict `<64-hex>  <filename>` entry in SHA256SUMS.
//     Verification happens before any temp file is written; mismatches never install.
//   - Installs are atomic (.tmp -> rename); an existing binary is preserved as
//     `<binary>.bak`, and restored automatically if a fresh binary exits non-zero
//     within KHINNE_FAST_FAIL_MS (default 1500 ms) before any user signal.

import { spawn } from 'node:child_process';
import { createHash, randomBytes, timingSafeEqual } from 'node:crypto';
import {
  chmodSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import path from 'node:path';

export const APP_NAME = 'khinne';
// Keep in sync with [workspace.package] version in Cargo.toml.
export const DEFAULT_VERSION = '0.1.0';
export const DEFAULT_REPO = 'ImKhinne/khinne-rs';
export const FAST_FAIL_MS_DEFAULT = 1500;

const TARGETS = {
  x64: 'x86_64-unknown-linux-musl',
  arm64: 'aarch64-unknown-linux-musl',
};

const RELEASE_PATH_RE =
  /^\/[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+\/releases\/download\/v[^/]+\/[A-Za-z0-9_.-]+$/;

const ALLOWED_REDIRECT_HOSTS = new Set([
  'github.com',
  'objects.githubusercontent.com',
  'release-assets.githubusercontent.com',
]);

const SHA256_HEX_RE = /^[0-9a-fA-F]{64}$/;

export function resolveTarget(platform = process.platform, arch = process.arch) {
  // Termux reports process.platform === 'android' and runs the same static musl binary.
  if (platform !== 'linux' && platform !== 'android') {
    throw new Error(
      `unsupported platform "${platform}": khinne-rs publishes static Linux/Android (Termux) musl binaries only`,
    );
  }
  const target = TARGETS[arch];
  if (!target) {
    throw new Error(
      `unsupported architecture "${arch}": supported: ${Object.keys(TARGETS).join(', ')}`,
    );
  }
  return target;
}

export function normalizeVersion(raw = DEFAULT_VERSION) {
  const version = String(raw).trim().replace(/^v/i, '');
  if (!/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/.test(version)) {
    throw new Error(
      `invalid KHINNE_VERSION "${raw}": pin an explicit release such as ${DEFAULT_VERSION}`,
    );
  }
  return version;
}

export function normalizeRepo(raw = DEFAULT_REPO) {
  const repo = String(raw).trim();
  if (!/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(repo)) {
    throw new Error(`invalid KHINNE_REPO "${raw}": expected owner/repo`);
  }
  return repo;
}

export function binaryName(target) {
  return `${APP_NAME}-${target}`;
}

export function assertSecureUrl(raw) {
  let url;
  try {
    url = new URL(raw);
  } catch {
    throw new Error(`invalid release URL: ${raw}`);
  }
  if (url.protocol !== 'https:') {
    throw new Error(`refusing non-HTTPS release URL: ${url.protocol}//${url.host}`);
  }
  if (url.port !== '') {
    throw new Error(`refusing non-default port in release URL: ${url.host}`);
  }
  if (url.username || url.password) {
    throw new Error('refusing credentialed release URL');
  }
  if (url.hostname !== 'github.com') {
    throw new Error(`untrusted release host: ${url.hostname}`);
  }
  if (!RELEASE_PATH_RE.test(url.pathname)) {
    throw new Error(`unexpected release path: ${url.pathname}`);
  }
  return url;
}

export function parseSha256Sums(text) {
  const sums = new Map();
  const lines = String(text).split(/\r?\n/);
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i];
    if (line === '') continue;
    const match = /^([0-9a-fA-F]{64})  ([^\s/\\]+)$/.exec(line);
    if (!match) {
      throw new Error(
        `malformed SHA256SUMS line ${i + 1}: expected "<64-hex>  <filename>"`,
      );
    }
    const hex = match[1].toLowerCase();
    const filename = match[2];
    if (sums.has(filename) && sums.get(filename) !== hex) {
      throw new Error(`conflicting checksum entries for ${filename}`);
    }
    sums.set(filename, hex);
  }
  return sums;
}

export function verifySha256(expectedHex, data) {
  const hex = String(expectedHex);
  if (!SHA256_HEX_RE.test(hex)) return false;
  const actual = createHash('sha256').update(data).digest();
  const expected = Buffer.from(hex, 'hex');
  if (expected.length !== actual.length) return false;
  return timingSafeEqual(actual, expected);
}

export function verifyBufferAgainstSums(sumsText, filename, buffer) {
  const sums = parseSha256Sums(sumsText);
  if (!sums.has(filename)) {
    throw new Error(`SHA256SUMS has no entry for ${filename}`);
  }
  const expectedHex = sums.get(filename);
  if (!verifySha256(expectedHex, buffer)) {
    throw new Error(`SHA-256 mismatch for ${filename}; refusing to install`);
  }
  return expectedHex;
}

export function atomicInstall(data, destPath, { mode = 0o755 } = {}) {
  const dir = path.dirname(destPath);
  mkdirSync(dir, { recursive: true });
  const tmpPath = `${destPath}.${process.pid}.${randomBytes(6).toString('hex')}.tmp`;
  const backupPath = `${destPath}.bak`;
  const payload = Buffer.isBuffer(data) ? data : Buffer.from(data);
  let replaced = false;
  try {
    writeFileSync(tmpPath, payload, { mode });
    chmodSync(tmpPath, mode);
    if (existsSync(destPath)) {
      copyFileSync(destPath, backupPath);
      chmodSync(backupPath, 0o755);
      replaced = true;
    } else {
      rmSync(backupPath, { force: true });
    }
    renameSync(tmpPath, destPath);
    chmodSync(destPath, mode);
  } catch (err) {
    rmSync(tmpPath, { force: true });
    throw err;
  }
  return { destPath, backupPath, replaced };
}

function writeAtomicText(destPath, text) {
  const tmpPath = `${destPath}.${process.pid}.${randomBytes(4).toString('hex')}.tmp`;
  try {
    writeFileSync(tmpPath, text, { mode: 0o644 });
    renameSync(tmpPath, destPath);
  } catch (err) {
    rmSync(tmpPath, { force: true });
    throw err;
  }
}

export function isVerifiedCache(binPath) {
  const sidecar = `${binPath}.sha256`;
  if (!existsSync(binPath) || !existsSync(sidecar)) return false;
  const match = /^([0-9a-fA-F]{64})  /.exec(readFileSync(sidecar, 'utf8'));
  if (!match) return false;
  try {
    return verifySha256(match[1], readFileSync(binPath));
  } catch {
    return false;
  }
}

export function defaultCacheDir() {
  return process.env.KHINNE_CACHE_DIR || path.join(process.env.HOME || '.', '.cache', 'khinne-rs');
}

export async function fetchChecked(url, fetchImpl = fetch) {
  const safeUrl = assertSecureUrl(url);
  const res = await fetchImpl(safeUrl, { redirect: 'follow' });
  if (res.url) {
    const finalUrl = new URL(res.url);
    if (finalUrl.protocol !== 'https:' || !ALLOWED_REDIRECT_HOSTS.has(finalUrl.hostname)) {
      throw new Error(`refusing untrusted redirect target: ${finalUrl.href}`);
    }
  }
  if (!res.ok) {
    throw new Error(`release fetch failed with HTTP ${res.status}: ${safeUrl.href}`);
  }
  return res;
}

export async function ensureBinary({
  version = DEFAULT_VERSION,
  target,
  repo = DEFAULT_REPO,
  cacheDir = defaultCacheDir(),
  autoUpdate = false,
  fetchImpl = fetch,
} = {}) {
  const pinned = normalizeVersion(version);
  const safeRepo = normalizeRepo(repo);
  const asset = binaryName(target);
  const binPath = path.join(cacheDir, target, pinned, APP_NAME);

  if (!autoUpdate && isVerifiedCache(binPath)) return binPath;

  const base = `https://github.com/${safeRepo}/releases/download/v${pinned}`;
  const sumsUrl = assertSecureUrl(`${base}/SHA256SUMS`);
  const assetUrl = assertSecureUrl(`${base}/${asset}`);

  const sumsRes = await fetchChecked(sumsUrl, fetchImpl);
  const sumsText = await sumsRes.text();
  const sums = parseSha256Sums(sumsText);
  if (!sums.has(asset)) {
    throw new Error(`SHA256SUMS has no entry for ${asset}`);
  }

  const assetRes = await fetchChecked(assetUrl, fetchImpl);
  const payload = Buffer.from(await assetRes.arrayBuffer());
  const expectedHex = verifyBufferAgainstSums(sumsText, asset, payload);

  atomicInstall(payload, binPath, { mode: 0o755 });
  writeAtomicText(`${binPath}.sha256`, `${expectedHex}  ${asset}\n`);
  return binPath;
}

export function restoreBackup(backupPath, binPath) {
  const tmpPath = `${binPath}.restore.${process.pid}.tmp`;
  try {
    copyFileSync(backupPath, tmpPath);
    chmodSync(tmpPath, 0o755);
    renameSync(tmpPath, binPath);
  } catch (err) {
    rmSync(tmpPath, { force: true });
    throw err;
  }
  rmSync(`${binPath}.sha256`, { force: true });
}

function exitCodeFrom(result) {
  if (result.spawnError) return 127;
  if (typeof result.code === 'number') return result.code;
  if (result.signal === 'SIGINT') return 130;
  if (result.signal === 'SIGTERM') return 143;
  return 1;
}

export function runManaged({
  binPath,
  args = [],
  spawnImpl = spawn,
  fastFailMs = FAST_FAIL_MS_DEFAULT,
  signalTarget = process,
  env = process.env,
  log = (message) => console.error(message),
}) {
  const backupPath = `${binPath}.bak`;
  let activeChild = null;
  let userSignaled = false;

  const forward = (signal) => {
    userSignaled = true;
    if (activeChild) {
      try {
        activeChild.kill(signal);
      } catch {
        // Child already gone; nothing left to forward.
      }
    }
  };
  const onSigint = () => forward('SIGINT');
  const onSigterm = () => forward('SIGTERM');

  const spawnAndWait = () =>
    new Promise((resolve) => {
      const started = Date.now();
      let child;
      try {
        child = spawnImpl(binPath, args, { stdio: 'inherit', env });
      } catch (err) {
        resolve({ code: null, signal: null, elapsedMs: 0, spawnError: err });
        return;
      }
      activeChild = child;
      let done = false;
      const finish = (code, signal, spawnError) => {
        if (done) return;
        done = true;
        activeChild = null;
        resolve({ code, signal, elapsedMs: Date.now() - started, spawnError });
      };
      child.once('error', (err) => finish(null, null, err));
      child.once('exit', (code, signal) => finish(code, signal, null));
    });

  return (async () => {
    signalTarget.on('SIGINT', onSigint);
    signalTarget.on('SIGTERM', onSigterm);
    try {
      let result = await spawnAndWait();
      const failedFast =
        !result.spawnError && result.code !== 0 && result.elapsedMs <= fastFailMs;
      if (failedFast && !userSignaled && existsSync(backupPath)) {
        log(
          `khinne: new binary exited fast (code ${result.code}); rolling back to previous binary`,
        );
        try {
          restoreBackup(backupPath, binPath);
        } catch (err) {
          log(`khinne: rollback failed: ${err.message}`);
          return exitCodeFrom(result);
        }
        result = await spawnAndWait();
      }
      return exitCodeFrom(result);
    } finally {
      signalTarget.off('SIGINT', onSigint);
      signalTarget.off('SIGTERM', onSigterm);
    }
  })();
}

function positiveInt(raw, fallback) {
  const value = Number(raw);
  return Number.isFinite(value) && value >= 0 ? Math.floor(value) : fallback;
}

export async function main(argv = process.argv.slice(2), env = process.env) {
  if (env.KHINNE_BIN) {
    const localBin = path.resolve(env.KHINNE_BIN);
    return runManaged({
      binPath: localBin,
      args: argv,
      env,
      fastFailMs: positiveInt(env.KHINNE_FAST_FAIL_MS, FAST_FAIL_MS_DEFAULT),
    });
  }

  const target = resolveTarget(process.platform, process.arch);
  const version = normalizeVersion(env.KHINNE_VERSION || DEFAULT_VERSION);
  const repo = normalizeRepo(env.KHINNE_REPO || DEFAULT_REPO);
  const autoUpdate = env.KHINNE_AUTO_UPDATE === 'true';
  const cacheDir = env.KHINNE_CACHE_DIR || defaultCacheDir();

  const binPath = await ensureBinary({
    version,
    target,
    repo,
    cacheDir,
    autoUpdate,
  });
  return runManaged({
    binPath,
    args: argv,
    env,
    fastFailMs: positiveInt(env.KHINNE_FAST_FAIL_MS, FAST_FAIL_MS_DEFAULT),
  });
}

const entryName = process.argv[1] ? path.basename(path.resolve(process.argv[1])) : '';
if (entryName === 'launcher.mjs') {
  main()
    .then((code) => {
      process.exitCode = code;
    })
    .catch((err) => {
      console.error(`khinne: ${err.message}`);
      process.exitCode = 1;
    });
}
