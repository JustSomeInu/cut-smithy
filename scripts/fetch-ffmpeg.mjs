#!/usr/bin/env node
// Download static ffmpeg + ffprobe builds into src-tauri/binaries/ with the
// target-triple suffix Tauri expects for sidecars (externalBin).
//
//   node scripts/fetch-ffmpeg.mjs [target-triple]
//
// Defaults to the host triple. Used by CI before `tauri build --config
// src-tauri/tauri.bundle-ffmpeg.json`; the app also works without sidecars.

import { execFileSync } from "node:child_process";
import { chmodSync, copyFileSync, mkdirSync, mkdtempSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const outDir = join(root, "src-tauri", "binaries");

const riedl = (os, arch, tool) => [
  `https://ffmpeg.martin-riedl.de/redirect/latest/${os}/${arch}/release/${tool}.zip`,
  `https://ffmpeg.martin-riedl.de/redirect/latest/${os}/${arch}/snapshot/${tool}.zip`,
];
const BTBN_WIN64 = ["https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip"];

const SOURCES = {
  "aarch64-apple-darwin": [
    { urls: riedl("macos", "arm64", "ffmpeg"), members: ["ffmpeg"] },
    { urls: riedl("macos", "arm64", "ffprobe"), members: ["ffprobe"] },
  ],
  "x86_64-apple-darwin": [
    { urls: riedl("macos", "amd64", "ffmpeg"), members: ["ffmpeg"] },
    { urls: riedl("macos", "amd64", "ffprobe"), members: ["ffprobe"] },
  ],
  "x86_64-unknown-linux-gnu": [
    { urls: riedl("linux", "amd64", "ffmpeg"), members: ["ffmpeg"] },
    { urls: riedl("linux", "amd64", "ffprobe"), members: ["ffprobe"] },
  ],
  "x86_64-pc-windows-msvc": [{ urls: BTBN_WIN64, members: ["ffmpeg.exe", "ffprobe.exe"] }],
};

function hostTriple() {
  const out = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
  return /^host: (.+)$/m.exec(out)[1].trim();
}

function* walk(dir) {
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) yield* walk(p);
    else yield p;
  }
}

async function download(urls, dest) {
  let lastError;
  for (const url of urls) {
    try {
      const res = await fetch(url, { redirect: "follow" });
      if (!res.ok) throw new Error(`HTTP ${res.status} for ${url}`);
      writeFileSync(dest, Buffer.from(await res.arrayBuffer()));
      console.log(`  ✓ ${url}`);
      return;
    } catch (e) {
      lastError = e;
      console.warn(`  ✗ ${url}: ${e.message}`);
    }
  }
  throw lastError;
}

function unzip(archive, into) {
  mkdirSync(into, { recursive: true });
  if (process.platform === "linux") {
    // GNU tar cannot read zip.
    execFileSync("unzip", ["-q", "-o", archive, "-d", into]);
  } else if (process.platform === "win32") {
    // Use Windows' bundled bsdtar explicitly: Git Bash's GNU tar (often first on
    // PATH in CI) reads "C:" in a path as a remote host and fails.
    const tar = join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe");
    execFileSync(tar, ["-xf", archive, "-C", into]);
  } else {
    // macOS tar is bsdtar, which reads zip.
    execFileSync("tar", ["-xf", archive, "-C", into]);
  }
}

const triple = process.argv[2] ?? hostTriple();
const sources = SOURCES[triple];
if (!sources) {
  console.error(`No ffmpeg download source for ${triple}. Supported: ${Object.keys(SOURCES).join(", ")}`);
  process.exit(1);
}

mkdirSync(outDir, { recursive: true });
const work = mkdtempSync(join(tmpdir(), "cut-forge-ffmpeg-"));
try {
  for (const [i, src] of sources.entries()) {
    console.log(`Fetching ${src.members.join(" + ")} for ${triple}`);
    const archive = join(work, `a${i}.zip`);
    await download(src.urls, archive);
    const extracted = join(work, `x${i}`);
    unzip(archive, extracted);
    for (const member of src.members) {
      const found = [...walk(extracted)].find((p) => p.split(/[\\/]/).pop() === member);
      if (!found) throw new Error(`${member} not found in archive`);
      const exe = member.endsWith(".exe");
      const target = join(outDir, `${member.replace(/\.exe$/, "")}-${triple}${exe ? ".exe" : ""}`);
      copyFileSync(found, target);
      if (!exe) chmodSync(target, 0o755);
      console.log(`  → ${target}`);
    }
  }
} finally {
  rmSync(work, { recursive: true, force: true });
}
