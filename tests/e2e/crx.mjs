// Builds small extension packages in the store's format (CRX3) and serves them like the store's update server.
import { createHash, createPrivateKey, generateKeyPairSync, sign } from 'node:crypto';
import { createServer } from 'node:http';
import { crc32 } from 'node:zlib';

const u16 = (n) => { const b = Buffer.alloc(2); b.writeUInt16LE(n); return b; };
const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32LE(n >>> 0); return b; };
export function zip(files) {
  const parts = [], dir = [];
  let at = 0;
  for (const [name, text] of Object.entries(files)) {
    const body = Buffer.from(text), n = Buffer.from(name);
    const head = Buffer.concat([u16(20), u16(0x800), u16(0), u32(0), u32(crc32(body)), u32(body.length), u32(body.length), u16(n.length), u16(0)]);
    parts.push(u32(0x04034b50), head, n, body);
    dir.push(u32(0x02014b50), u16(20), head, u16(0), u16(0), u16(0), u32(0), u32(at), n);
    at += 4 + head.length + n.length + body.length;
  }
  const d = Buffer.concat(dir), count = Object.keys(files).length;
  return Buffer.concat([...parts, d, u32(0x06054b50), u16(0), u16(0), u16(count), u16(count), u32(d.length), u32(at), u16(0)]);
}
const varint = (n) => { const o = []; do { o.push((n & 127) | (n > 127 ? 128 : 0)); n = Math.floor(n / 128); } while (n); return Buffer.from(o); };
const field = (n, d) => Buffer.concat([varint(n * 8 + 2), varint(d.length), d]);
const make = (kind, options) => {
  const k = generateKeyPairSync(kind, { ...options, publicKeyEncoding: { type: 'spki', format: 'der' }, privateKeyEncoding: { type: 'pkcs8', format: 'der' } });
  return { ec: kind === 'ec', pub: k.publicKey, secret: createPrivateKey({ key: k.privateKey, format: 'der', type: 'pkcs8' }) };
};
/** A developer's key. The store itself signs with one on the curve P-256. */
export const newKey = () => make('rsa', { modulusLength: 2048 });
const storeKey = make('ec', { namedCurve: 'P-256' });
const hash = (key) => createHash('sha256').update(key.pub).digest().subarray(0, 16);
export const idOf = (key) => [...hash(key).toString('hex')].map((c) => String.fromCharCode(97 + parseInt(c, 16))).join('');
/** A package signed by its developer and by a stand-in for the store. `by` leaves signatures out or takes others. */
export function crx(key, files, by = [storeKey, key]) {
  const about = field(1, hash(key)), body = zip(files);
  const signed = Buffer.concat([Buffer.from('CRX3 SignedData\0'), u32(about.length), about, body]);
  const head = Buffer.concat([...by.map((k) => field(k.ec ? 3 : 2, Buffer.concat([field(1, k.pub), field(2, sign('sha256', signed, k.secret))]))), field(10000, about)]);
  return Buffer.concat([Buffer.from('Cr24'), u32(3), u32(head.length), head, body]);
}

/** `packages` maps an id to {version, body}, and to {mark} for what the store holds against it, such as `_malware`.
    Add ?response=updatecheck and it answers like the real one. */
export async function updateServer(packages) {
  const asked = [];
  const server = createServer((q, r) => {
    const u = new URL(q.url, 'http://x');
    const wanted = u.searchParams.getAll('x').map((x) => new URLSearchParams(x));
    asked.push(q.url);
    if (u.searchParams.get('response') === 'updatecheck') {
      const row = (w) => {
        const p = packages[w.get('id')], mark = p?.mark ? ` ${p.mark}="true"` : '';
        if (!p) return `<app appid="${w.get('id')}" status="error-unknownApplication"/>`;
        return `<app appid="${w.get('id')}" status="ok"><updatecheck${mark} ${p.version !== w.get('v') ? `status="ok" version="${p.version}" codebase="x"` : 'status="noupdate"'}/></app>`;
      };
      return r.end(`<?xml version="1.0"?><gupdate>${wanted.map(row).join('')}</gupdate>`);
    }
    const p = packages[wanted[0]?.get('id')];
    setTimeout(() => { r.writeHead(p?.body ? 200 : 204); r.end(p?.body); }, 150);
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  return { url: `http://127.0.0.1:${server.address().port}/crx`, asked, close: () => { server.closeAllConnections(); server.close(); } };
}

/** Answers every request of `page` to the Web Store with `html`, so the page runs at the store's real address. */
export async function fakeStore(page, html) {
  page.on = ({ method, params }) => {
    if (method !== 'Fetch.requestPaused') return;
    const doc = params.resourceType === 'Document';
    page.send('Fetch.fulfillRequest', { requestId: params.requestId, responseCode: doc ? 200 : 404, responseHeaders: [{ name: 'Content-Type', value: 'text/html; charset=utf-8' }], body: Buffer.from(doc ? html : '').toString('base64') }).catch(() => {});
  };
  await page.send('Fetch.enable', { patterns: [{ urlPattern: 'https://chromewebstore.google.com/*' }] });
}
