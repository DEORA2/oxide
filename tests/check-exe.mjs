// Looks at a finished program: does it have the protections it was built for? node tests/check-exe.mjs <exe…>
import { readFileSync } from 'node:fs';
import { userInfo } from 'node:os';

const KNOWN = /^(kernel32|user32|gdi32|advapi32|shell32|ole32|oleaut32|combase|ntdll|bcrypt|bcryptprimitives|crypt32|secur32|ws2_32|dwmapi|shlwapi|comctl32|version|rpcrt4|userenv|uxtheme|propsys|winhttp|amsi|wintrust|imm32|gdiplus|comdlg32)\.dll$/i;
let bad = 0;
for (const file of process.argv.slice(2)) {
  const d = readFileSync(file);
  const pe = d.readUInt32LE(0x3c), opt = pe + 24, n = d.readUInt16LE(pe + 6);
  const sections = Array.from({ length: n }, (_, i) => { const at = opt + d.readUInt16LE(pe + 20) + i * 40; return { va: d.readUInt32LE(at + 12), size: Math.max(d.readUInt32LE(at + 8), d.readUInt32LE(at + 16)), raw: d.readUInt32LE(at + 20) }; });
  const off = (rva) => { const s = sections.find((x) => rva >= x.va && rva < x.va + x.size); return rva - s.va + s.raw; };
  const dir = (i) => d.readUInt32LE(opt + 112 + i * 8);
  const text = (rva) => { const at = off(rva); return d.toString('latin1', at, d.indexOf(0, at)); };
  const names = [];
  for (let at = off(dir(1)); d.readUInt32LE(at + 12); at += 20) names.push(text(d.readUInt32LE(at + 12)));
  if (dir(13)) for (let at = off(dir(13)); d.readUInt32LE(at + 4); at += 32) names.push(text(d.readUInt32LE(at + 4)));
  const flags = d.readUInt16LE(opt + 70);
  const user = userInfo().username.toLowerCase(), told = [d.toString('latin1'), d.toString('utf16le')].some((t) => t.toLowerCase().includes(`\\${user}\\`));
  const load = dir(10) ? d.readUInt16LE(off(dir(10)) + 78) : 0; // DependentLoadFlags
  const check = (what, ok, got) => { if (!ok) bad++; console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${ok ? '' : `: ${got}`}`); };
  console.log(file);
  check('loads its libraries from System32 only', load === 0x800, `0x${load.toString(16)}`);
  check('needs no Visual C++ package and nothing unusual', names.every((x) => KNOWN.test(x) || /^api-ms-win-(core|shcore|security|eventing|devices)-/.test(x)), names.filter((x) => !KNOWN.test(x)));
  check('does not tell who built it', !told, `the folder of ${user} is in it`);
  check('has random addresses, no code in data, and Control Flow Guard', (flags & 0x4160) === 0x4160, `0x${flags.toString(16)}`);
}
process.exit(bad ? 1 : 0);
