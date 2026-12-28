import { spawnSync } from "node:child_process";
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { readFileSync } from "node:fs";
const full = JSON.parse(readFileSync("manifests/rustpilot.json"));
const projectVersion = readFileSync("Cargo.toml", "utf8")
  .match(/^\[package\]\s*[\s\S]*?^version\s*=\s*"([^"]+)"/m)?.[1];
assert.ok(projectVersion, "Version de RustApps absente de Cargo.toml");
const direct = resolve(process.argv[2] || "dist/rustapps-cli.exe");
const pilot = resolve(process.env.USERPROFILE, ".cargo/bin/rustpilot.exe");
function check(exe, integrated) {
  const requests = [];
  const send = (method, params = {}) =>
    requests.push({ jsonrpc: "2.0", id: requests.length + 1, method, params });
  const tool = (name, args) => send("tools/call", { name, arguments: args });
  send("initialize", {
    protocolVersion: "2025-06-18",
    capabilities: {},
    clientInfo: { name: "RustApps-Test", version: "1" },
  });
  send("tools/list");
  if (integrated) {
    tool("rustpilot_status", {});
    tool("rustpilot_catalog", { app: "rustapps" });
  } else tool("rustapps_catalog", {});
  for (const [action, args] of [
    ["state", {}],
    ["apps.list", { rust: true }],
    ["updates.plan", {}],
    ["benchmarks.get", {}],
    ["apps.uninstall", { id: "demo", confirm: "refused" }],
    ["connectors.read", { app: "rustapps", command: "state" }],
  ])
    tool("rustapps_read", { action, args });
  const r = spawnSync(exe, ["mcp"], {
    input: requests.map((q) => JSON.stringify(q)).join("\n") + "\n",
    encoding: "utf8",
    timeout: 30000,
    maxBuffer: 5000000,
    windowsHide: true,
  });
  assert.equal(r.status, 0, r.stderr);
  const responses = r.stdout
    .trim()
    .split("\n")
    .map((l) => JSON.parse(l));
  const first = integrated ? 4 : 3;
  const result = (i) => JSON.parse(responses[i].result.content[0].text).data;
  assert.equal(responses[0].result.protocolVersion, "2025-06-18");
  assert(responses[1].result.tools.some((t) => t.name === "rustapps_write"));
  assert.deepEqual(result(first - 1), full);
  assert.equal(result(first).version, projectVersion);
  assert(result(first + 1).every((a) => a.rust));
  assert(Array.isArray(result(first + 2)));
  assert(Array.isArray(result(first + 3)));
  assert.equal(responses[first + 4].result.isError, true);
  assert.equal(responses[first + 5].result.isError, true);
  console.log(
    JSON.stringify({
      channel: integrated ? "RustPilot" : "RustApps",
      actions: full.length,
      rust: result(first + 1).length,
      requests: requests.length,
      denied: 2,
    }),
  );
}
check(direct, false);
if (process.argv.includes("--pilot")) check(pilot, true);
