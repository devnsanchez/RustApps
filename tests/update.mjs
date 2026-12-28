import { generateKeyPairSync, createHash, sign } from "node:crypto";
import { readFileSync, writeFileSync, mkdtempSync, existsSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { resolve, join } from "node:path";
import { strict as assert } from "node:assert";
const cli = resolve(process.argv[2] || "dist/rustapps-cli.exe");
const folder = mkdtempSync(resolve("target", "test-scheduler-"));
const source = join(folder, "manifest.json"),
  asset = join(folder, "EssaiPlanificateur.exe");
const { privateKey, publicKey } = generateKeyPairSync("ed25519");
function ordered(x) {
  if (Array.isArray(x)) return x.map(ordered);
  if (!x || typeof x !== "object") return x;
  return Object.fromEntries(
    Object.keys(x)
      .sort()
      .map((k) => [k, ordered(x[k])]),
  );
}
function publish(version) {
  const data = JSON.parse(readFileSync("manifests/example-exe.json"));
  const payload = Buffer.concat([readFileSync(cli), Buffer.from(version)]);
  writeFileSync(asset, payload);
  data.version = version;
  Object.assign(data.package, {
    source: "EssaiPlanificateur.exe",
    entry: "EssaiPlanificateur.exe",
    size: payload.length,
    sha256: createHash("sha256").update(payload).digest("hex"),
  });
  data.signature = {
    publicKey: publicKey
      .export({ format: "der", type: "spki" })
      .subarray(-32)
      .toString("base64"),
    value: sign(
      null,
      Buffer.from(JSON.stringify(ordered(data))),
      privateKey,
    ).toString("base64"),
  };
  writeFileSync(source, JSON.stringify(data));
}
function run(action, args = {}) {
  const result = spawnSync(cli, [action, "-"], {
    encoding: "utf8",
    input: JSON.stringify(args),
    env: { ...process.env, RUSTAPPS_DATA: join(folder, "data") },
    windowsHide: true,
  });
  assert.equal(result.status, 0, result.stderr);
  return JSON.parse(result.stdout);
}
publish("1.0.0");
const { revision } = run("apps.inspect", { source });
const { id } = run("apps.add", { source, revision, policy: "auto" });
function apply(action) {
  const { confirm, blocked } = run("updates.plan", { id, action });
  assert(!blocked);
  return run(action, { id, confirm });
}
assert.equal(apply("apps.install").version, "1.0.0");
publish("2.0.0");
const { jobs } = run("tick");
assert.equal(jobs.length, 1);
assert(jobs[0].ok);
const app = run("apps.get", { id });
assert.equal(app.version, "2.0.0");
assert(existsSync(app.path));
assert.equal(apply("apps.rollback").version, "1.0.0");
assert.equal(run("apps.get", { id }).policy, "pin");
assert.equal(apply("apps.uninstall").installed, false);
run("apps.detach", { id });
assert.deepEqual(run("apps.list"), []);
console.log(
  "Mise à jour planifiée Ed25519, restauration, épinglage et désinstallation réussis.",
);
