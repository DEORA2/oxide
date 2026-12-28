// Collects the licenses of everything that ends up in the finished program: node tools/licenses.mjs
// Run it after changing dependencies. The result is assets/licenses.txt.
import { execFileSync } from 'node:child_process';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

const root = join(import.meta.dirname, '..');
const used = new Map();
for (const at of [root, join(root, 'installer')]) {
  const meta = JSON.parse(execFileSync('cargo', ['metadata', '--offline', '--format-version', '1', '--filter-platform', 'x86_64-pc-windows-msvc', '--manifest-path', join(at, 'Cargo.toml')], { maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'ignore'] }));
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
  const todo = [meta.resolve.root];
  const seen = new Set(todo);
  while (todo.length) {
    for (const d of nodes.get(todo.pop()).deps) {
      // What only helps to build is not part of the program.
      if (d.dep_kinds.some((k) => k.kind === null) && !seen.has(d.pkg)) { seen.add(d.pkg); todo.push(d.pkg); }
    }
  }
  for (const p of meta.packages) if (seen.has(p.id) && p.source) used.set(`${p.name} ${p.version}`, p);
}
const texts = new Map();
const bare = [];
for (const [name, p] of [...used].sort(([a], [b]) => a.localeCompare(b))) {
  const dir = dirname(p.manifest_path);
  const files = readdirSync(dir).filter((f) => /^(licen[cs]e|copying|notice|unlicense)/i.test(f) && !/\.(rs|toml|html)$/i.test(f));
  const line = `${name} (${p.license || 'see below'})${p.repository ? `, ${p.repository}` : ''}`;
  if (!files.length) bare.push(line);
  for (const f of files) {
    let text;
    try { text = readFileSync(join(dir, f), 'utf8').replace(/\r/g, '').trim(); } catch { continue; }
    const key = text.replace(/\s+/g, ' ');
    if (!texts.has(key)) texts.set(key, { text, by: new Set() });
    texts.get(key).by.add(line);
  }
}
const rule = '-'.repeat(80);
const out = [`Oxide uses the work of many others. These are their licenses.

FILTER LISTS
EasyList and EasyPrivacy, by the EasyList authors (https://easylist.to/), unchanged. Licensed under
GPL-3.0-or-later and CC BY-SA 3.0-or-later: https://easylist.to/pages/licence.html
https://creativecommons.org/licenses/by-sa/3.0/legalcode

AD BLOCKING ENGINE
The crate "adblock" by Brave is under the Mozilla Public License 2.0, unchanged. Its source is at
https://github.com/brave/adblock-rust and https://crates.io/crates/adblock

ENGINE
Pages are drawn by Microsoft Edge WebView2, a part of Windows under Microsoft's own terms.
The small loader that finds it is built in (Microsoft.Web.WebView2):

Copyright (C) Microsoft Corporation. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

   * Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.
   * Redistributions in binary form must reproduce the above
copyright notice, this list of conditions and the following disclaimer
in the documentation and/or other materials provided with the
distribution.
   * The name of Microsoft Corporation, or the names of its contributors
may not be used to endorse or promote products derived from this
software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

RUST
The Rust standard library, by the Rust Project, is under the MIT license or the Apache License 2.0.
https://github.com/rust-lang/rust

SQLITE
The database library SQLite is in the public domain. https://sqlite.org/copyright.html`];
if (bare.length) out.push(`These come without a license file of their own and are under the license named:\n${bare.join('\n')}`);
for (const { text, by } of [...texts.values()].sort((a, b) => b.by.size - a.by.size)) out.push(`${[...by].join('\n')}\n\n${text}`);
writeFileSync(join(root, 'assets/licenses.txt'), `${out.join(`\n\n${rule}\n\n`)}\n`);
console.log(`${used.size} parts, ${texts.size} texts, ${bare.length} without a file`, bare.join('; ').slice(0, 1500));
const odd = [...used.values()].filter((p) => !/MIT|Apache|BSD|ISC|Zlib|Unicode|MPL|Unlicense|CC0|0BSD/.test(p.license || ''));
if (odd.length) console.log('look at these:', odd.map((p) => `${p.name}: ${p.license}`).join('; '));
