// Run only in the tag publish step, after both platform builds are verified.
import { createHash, createPublicKey, sign } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { execFileSync } from "node:child_process";

const key = process.env.BLADIAN_RELEASE_KEY;
const pub = createPublicKey(key).export({ type: "spki", format: "der" });
if (pub.subarray(-32).toString("hex") !== readFileSync(new URL("../src/bladian-public.hex", import.meta.url), "utf8").trim())
  throw Error("Signing key does not match the compiled verifier");
function git(...args) {
  return execFileSync("git", args, { encoding: "utf8" }).trim();
}
const rev = git("rev-parse", "--short=12", "HEAD");
const build = Number(git("show", "-s", "--format=%ct", "HEAD"));
const hashes = {};
for (const platform of ["Windows-x64", "macOS-arm64"]) {
  const name = `WSync-${platform}.zip`;
  hashes[platform] = createHash("sha256").update(readFileSync(name)).digest("hex");
}
const payload = JSON.stringify({ rev, build, hashes });
const signature = sign(null, Buffer.from(payload), key).toString("hex");
writeFileSync("bladian-update.json", JSON.stringify({ payload, signature }));
