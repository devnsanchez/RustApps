// Usage: node scripts/package-manifest.mjs template.json portable.exe output.json
import { createHash, createPrivateKey, createPublicKey, sign } from 'node:crypto';
import { createReadStream, readFileSync, statSync, writeFileSync } from 'node:fs';
import { basename, dirname, resolve } from 'node:path';
const [model, asset, output] = process.argv.slice(2);
if (!output) throw Error('Indiquez le gabarit, le paquet et le nouveau fichier JSON.');
const data = JSON.parse(readFileSync(model, 'utf8').replace(/^\uFEFF/, ''));
delete data.signature;
const p = data.package;
if (!asset.toLowerCase().endsWith('.' + p.format)) throw Error('Extension incompatible.');
if (!p.source.startsWith('https://')) {
  if (resolve(dirname(output)) !== resolve(dirname(asset))) throw Error('Placez le manifeste local à côté de son paquet.');
  p.source = basename(asset);
}
if (p.format === 'exe') p.entry = basename(asset);
const hash = createHash('sha256');
for await (const chunk of createReadStream(asset)) hash.update(chunk);
p.sha256 = hash.digest('hex');
p.size = statSync(asset).size;
function canonical(x) {
  if (Array.isArray(x)) return x.map(canonical);
  if (!x || typeof x !== 'object') return x;
  return Object.fromEntries(Object.keys(x).sort().map(k => [k, canonical(x[k])]));
}
if (process.env.RUSTAPPS_SIGNING_KEY_FILE) {
  const key = createPrivateKey(readFileSync(process.env.RUSTAPPS_SIGNING_KEY_FILE));
  if (key.asymmetricKeyType !== 'ed25519') throw Error('Clé Ed25519 attendue.');
  const publicKey = createPublicKey(key).export({format:'der', type:'spki'}).subarray(-32).toString('base64');
  const value = sign(null, Buffer.from(JSON.stringify(canonical(data))), key).toString('base64');
  data.signature = { publicKey, value };
}
writeFileSync(output, JSON.stringify(data, null, 2) + '\n', {flag:'wx'});
