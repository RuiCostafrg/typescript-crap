import { execFileSync } from "node:child_process";
import * as fs from "node:fs/promises";
import path from "node:path";
import { isDeepStrictEqual } from "node:util";
import { digest, policyExclusions, snapshot } from "../../scripts/coverage-snapshot.mjs";
import { parseUniqueJson } from "../../scripts/strict-json.mjs";

const shards = ["1", "2"];
const artifactName = (shard) => `vitest-shard-${shard}`;

const [mode, fixture, input, destination, ...extra] = process.argv.slice(2);
if (
  !fixture ||
  !input ||
  !destination ||
  extra.length ||
  (mode !== "merge" && (mode !== "collect" || !shards.includes(input)))
) {
  throw new Error(
    "Usage: vitest-shards.mjs collect FIXTURE_ROOT SHARD NEW_ARTIFACT_DIR\n" +
      "       vitest-shards.mjs merge FIXTURE_ROOT DOWNLOADED_ARTIFACTS_DIR NEW_REPORT_DIR",
  );
}

const root = await fs.realpath(fixture);
const output = path.resolve(destination);

async function sourceIdentity() {
  const commit = execFileSync("git", ["rev-parse", "--verify", "HEAD"], {
    cwd: root,
    encoding: "utf8",
  }).trim();
  const files = await snapshot(root, {
    supported: (name) => /\.(?:ts|tsx|mts|cts)$/.test(name) && !/\.d\.(?:ts|mts|cts)$/.test(name),
    compareNames: (a, b) => (a < b ? -1 : a > b ? 1 : 0),
    excludedDirectories: await policyExclusions(root),
  });
  const sources = Array.from(files, ([file, { sha256 }]) => [path.relative(root, file), sha256]);
  return { commit, root, sourceSha256: digest(JSON.stringify(sources)) };
}

function vitest(args, reports, collecting) {
  execFileSync(
    process.execPath,
    [
      path.join(root, "node_modules", "vitest", "vitest.mjs"),
      "run",
      "--config",
      "vitest.sharded.config.mjs",
      "--coverage",
      "--coverage.reportsDirectory",
      reports,
      ...args,
    ],
    {
      cwd: root,
      env: { ...process.env, VITEST_COVERAGE_SHARD: collecting ? "1" : "0" },
      stdio: "inherit",
    },
  );
}

const identity = await sourceIdentity();
if (mode === "collect") {
  await fs.mkdir(output);
  const blob = path.join(output, "blob.json");
  vitest(
    ["--shard", `${input}/${shards.length}`, "--reporter", "blob", "--outputFile", blob],
    path.join(output, "coverage"),
    true,
  );
  if (!isDeepStrictEqual(await sourceIdentity(), identity)) {
    throw new Error("Checkout or TypeScript sources changed during shard collection");
  }
  const manifest = {
    version: 1,
    ...identity,
    shard: input,
    blobSha256: digest(await fs.readFile(blob)),
  };
  await fs.writeFile(path.join(output, "manifest.json"), JSON.stringify(manifest), { flag: "wx" });
} else {
  const downloads = path.resolve(input);
  const artifacts = await fs.readdir(downloads, { withFileTypes: true });
  const names = artifacts
    .filter((entry) => entry.isDirectory())
    .map((entry) => entry.name)
    .sort();
  if (artifacts.length !== shards.length || !isDeepStrictEqual(names, shards.map(artifactName))) {
    throw new Error(
      `Expected exactly these shard artifacts: ${shards.map(artifactName).join(", ")}`,
    );
  }
  await fs.mkdir(output);
  const blobs = path.join(output, "blobs");
  await fs.mkdir(blobs);
  for (const shard of shards) {
    const artifact = path.join(downloads, artifactName(shard));
    const manifest = parseUniqueJson(
      await fs.readFile(path.join(artifact, "manifest.json"), "utf8"),
    );
    const blob = await fs.readFile(path.join(artifact, "blob.json"));
    const expected = { version: 1, ...identity, shard, blobSha256: digest(blob) };
    if (!isDeepStrictEqual(manifest, expected)) {
      throw new Error(
        `${artifactName(shard)} does not match the shard, checkout, sources, or blob digest`,
      );
    }
    await fs.writeFile(path.join(blobs, `shard-${shard}.json`), blob, { flag: "wx" });
  }
  vitest(["--merge-reports", blobs], path.join(output, "coverage"), false);
}
