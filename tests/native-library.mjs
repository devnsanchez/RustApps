// Read-only survey of the local installations. The bridge owns a disposable
// database, cannot call either launch action, and never opens a window.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { once } from "node:events";
import { mkdtempSync, rmdirSync } from "node:fs";
import { resolve } from "node:path";

const connectors = ["aurora","chroma","dorion","luma","rustapps","rustmeeter","rustsynapse","sillage"];
const v2 = [...connectors,"rustify"].sort();
const expected = [...v2,"rustrecord"].sort();
const isolated = mkdtempSync(resolve("target","test-library-"));
async function survey(exe, previous = false) {
  const child = spawn(resolve(exe), [], {
    windowsHide:true, env:{...process.env,RUSTAPPS_DATA:isolated},
    stdio:["pipe","pipe","inherit"],
  });
  const done = once(child, "exit");
  const lines = createInterface({input:child.stdout,crlfDelay:Infinity})[Symbol.asyncIterator]();
  let seq = 0;
  async function call(action) {
    child.stdin.write(JSON.stringify({n:++seq, action, args:{}})+"\n");
    const [n,error,data] = JSON.parse((await lines.next()).value);
    assert.equal(n,seq);
    assert.equal(error,null);
    return data;
  }
  try {
    const {apps} = await call("home.local");
    const ids = previous ? [connectors,v2,expected].find(group=>group.length===apps.length) : expected;
    assert.deepEqual(apps.map(a=>a.id).sort(),ids);
    const timings = [];
    for (let i=0;i<5;i++) {
      const start = performance.now();
      const next = await call("home.local");
      timings.push(Math.round(performance.now()-start));
      assert.deepEqual(next.apps.map(a=>a.installed), apps.map(a=>a.installed));
    }
    console.log(JSON.stringify({exe, timings, median:[...timings].sort((a,b)=>a-b)[2],
      installed:apps.filter(a=>a.installed).length, bytes:Buffer.byteLength(JSON.stringify(apps))}));
    if (!previous && process.argv.includes("--pilot")) {
      const status = await call("suite.status");
      assert.deepEqual(status.map(a=>a.app).sort(),expected);
      assert.ok(status.every(a=>a.running===null || typeof a.running==="boolean"));
      console.log(JSON.stringify({status:status.length, running:status.filter(a=>a.running).length}));
    }
    if (!previous && process.argv.includes("--inventory")) {
      await call("inventory.scan");
      const state = await call("snapshot");
      const list = state.apps.filter(a=>a.kind==="app");
      const store = list.filter(a=>a.source==="Microsoft Store");
      assert.ok(state.apps.every(a=>!a.launchable || a.installed && a.kind==="app" && a.pilot!=="rustapps"));
      assert.ok(store.every(a=>!a.launchable || a.appUserModelId?.startsWith(a.family+"!")));
      const summary = rows => ({
        count:rows.length, launchable:rows.filter(a=>a.launchable).length,
        icons:rows.filter(a=>expected.includes(a.pilot)||a.icon?.startsWith("data:image/png;base64,")).length,
      });
      console.log(JSON.stringify({total:state.apps.length, apps:summary(list), store:summary(store), suite:summary(list.filter(a=>a.pilot))}));
    }
    return apps.map(({id,installed,version,requiresHost,migration,windowsUninstall,alternatives})=>
      ({id,installed,version:id==="rustapps"?null:version,requiresHost,migration,windowsUninstall,alternatives}));
  } finally {
    child.stdin.end();
    const [code] = await done;
    assert.equal(code,0);
  }
}
try {
  const old = process.argv.find(arg=>arg.startsWith("--before="))?.slice(9);
  const baseline = old && await survey(old,true);
  const current = await survey(resolve(process.env.CARGO_TARGET_DIR || "target","release/examples/ui_bridge.exe"));
  if (baseline) assert.deepEqual(current.filter(a=>baseline.some(b=>a.id===b.id)),baseline);
} finally {
  rmdirSync(isolated);
}
