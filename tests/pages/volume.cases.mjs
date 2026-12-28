// What is heard at a level: the real volume of elements, and the signal that reaches the speakers.
import { each, fill, near, ok, same, ui, until } from './edge.mjs';

const KEY = 'k-3f"\\9Zz_';
const at = (level) => fill(ui('volume.js'), { __VOLUME__: String(level), __KEY__: JSON.stringify(KEY) });
// Runs before volume.js: keeps the natives, and listens in on whatever is connected to speakers.
const SPY = `(() => {
  const d = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, 'volume');
  const { connect, disconnect } = AudioNode.prototype;
  const taps = new WeakMap();
  const tap = (s) => { if (!taps.has(s)) { const a = new AnalyserNode(s.context, { fftSize: 8192 }); taps.set(s, a); } return taps.get(s); };
  AudioNode.prototype.connect = { connect(to, ...a) { const r = connect.call(this, to, ...a); if (to instanceof AudioDestinationNode) connect.call(this, tap(to), ...a); return r; } }.connect;
  AudioNode.prototype.disconnect = { disconnect(to, ...a) { const r = arguments.length ? disconnect.call(this, to, ...a) : disconnect.call(this); if (to instanceof AudioDestinationNode) disconnect.call(this, tap(to), ...a); return r; } }.disconnect;
  window.REAL = (el) => d.get.call(el);
  window.HEARD = async (ctx, ms = 260) => { await new Promise((r) => setTimeout(r, ms)); const b = new Float32Array(8192); tap(ctx.destination).getFloatTimeDomainData(b); return Math.sqrt(b.reduce((s, v) => s + v * v, 0) / b.length); };
  window.TONE = (ctx) => { const o = new OscillatorNode(ctx, { frequency: 440 }); o.start(); return o; };
})()`;
const wav = (seconds = 4, rate = 8000) => {
  const n = seconds * rate;
  const b = Buffer.alloc(44 + n * 2);
  b.write('RIFF', 0); b.writeUInt32LE(36 + n * 2, 4); b.write('WAVEfmt ', 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22);
  b.writeUInt32LE(rate, 24); b.writeUInt32LE(rate * 2, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34); b.write('data', 36); b.writeUInt32LE(n * 2, 40);
  for (let i = 0; i < n; i++) b.writeInt16LE(Math.round(Math.sin(i * 2 * Math.PI * 440 / rate) * 16000), 44 + i * 2);
  return b;
};
const FULL = Math.SQRT1_2; // a tone at full strength

// [what, level at the start, page, what to check]
const CASES = [
  ['an audio element of the page', 0.5, '<audio id=a src=/tone.wav autoplay loop></audio>', async (t) => {
    await until('the reduced volume', () => t.eval('REAL(a) === 0.5'));
    same(await t.eval('a.volume'), 1, 'the volume the page sees');
    same(await t.eval('a.volume = 0.4, [a.volume, REAL(a)]'), [0.4, 0.2], 'after the page changed it');
    await t.eval(at(0.25));
    same(await t.eval('[a.volume, REAL(a)]'), [0.4, 0.1], 'after the slider moved');
    await t.eval(at(1));
    same(await t.eval('[a.volume, REAL(a)]'), [0.4, 0.4], 'back at full');
  }],
  ['new Audio() that never enters the document', 0.3, '<script>const a = new Audio("/tone.wav"); a.loop = true; a.play()</script>', async (t) => {
    near(await t.eval('REAL(a)'), 0.3, 'the real volume', 1e-9);
    await t.eval(at(0));
    ok(await t.eval('REAL(a) < 1e-5 && a.volume === 1 && !a.paused'), 'silent, still playing, and the page none the wiser');
    ok(await t.eval('new Promise((r) => { a.onvolumechange = () => r(true); a.volume = 0.5; setTimeout(r, 900, false); })'), 'the page still gets its event at level 0');
  }],
  ['elements made by script', 0.5, '<script>const [a, b, c] = [document.createElement("video"), document.createElementNS("http://www.w3.org/1999/xhtml", "audio"), document.createElement("DIV")]</script>', async (t) => {
    same(await t.eval('[REAL(a), REAL(b), a.volume, c.localName]'), [0.5, 0.5, 1, 'div'], 'volumes');
  }],
  ['an element inside a closed shadow root', 0.5, '<p id=h></p><script>const r = h.attachShadow({mode:"closed"}); const t = document.createElement("template"); r.append(document.createElement("p")); r.firstChild.innerHTML = "<audio src=/tone.wav autoplay loop></audio>"; const a = r.querySelector("audio")</script>', async (t) => {
    await until('the reduced volume', () => t.eval('REAL(a) === 0.5'));
  }],
  ['an element in a declarative shadow root', 0.5, '<p id=h><template shadowrootmode=open><audio src=/tone.wav autoplay loop></audio></template></p>', async (t) => {
    await until('the reduced volume', () => t.eval('REAL(h.shadowRoot.querySelector("audio")) === 0.5'));
  }],
  ['a document written anew', 0.5, '<script>onload = () => { document.open(); document.write("<audio id=a src=/tone.wav autoplay loop></audio>"); document.close(); }</script>', async (t) => {
    await until('the reduced volume', () => t.eval('typeof a === "object" && REAL(a) === 0.5'));
  }],
  ['an element in a frame', 0.5, '<iframe src=/inner></iframe>', async (t) => {
    await until('the reduced volume', () => t.eval('REAL(frames[0].document.querySelector("audio")) === 0.5'));
  }],
  ['errors stay those of the native', 0.5, '<audio id=a></audio>', async (t) => {
    const tries = `[() => { a.volume = 2; }, () => { a.volume = NaN; }, () => { a.volume = -1; }, () => HTMLMediaElement.prototype.volume, () => { HTMLMediaElement.prototype.volume = 'x'; }, () => { HTMLMediaElement.prototype.volume = '0.1 5 1.2'; },
      () => HTMLMediaElement.prototype.play.call({}).catch(() => {}), () => new GainNode(new AudioContext()).connect(new AudioContext().destination), () => { const g = new GainNode(new AudioContext()); g.disconnect(g.context.destination); }, () => { const g = new GainNode(new AudioContext()); g.connect(g.context.destination, 5); }]
      .map((f) => { try { f(); return 'none'; } catch (e) { return e.name; } })`;
    same(await t.eval(tries), ['IndexSizeError', 'TypeError', 'IndexSizeError', 'TypeError', 'TypeError', 'TypeError', 'none', 'InvalidAccessError', 'InvalidAccessError', 'IndexSizeError'], 'errors');
    same(await t.eval('[a.volume, REAL(a)]'), [1, 0.5], 'volumes');
  }],
  ['patched functions look native', 0.5, '<audio id=a></audio>', async (t) => {
    const look = `(() => { const d = (o, n) => Object.getOwnPropertyDescriptor(o, n); const f = [HTMLMediaElement.prototype.play, d(HTMLMediaElement.prototype, 'volume').get, d(HTMLMediaElement.prototype, 'volume').set, Audio, document.createElement, Element.prototype.attachShadow, AudioContext.prototype.createMediaElementSource, Function.prototype.toString];
      return f.map((x) => [x.name, x.length, x + '', Function.prototype.toString.call(x), Object.getOwnPropertyNames(x).sort().join()]); })()`;
    const now = await t.eval(look);
    const globals = await t.eval('Object.getOwnPropertyNames(window).sort()');
    await t.scripts([SPY]);
    await t.show('<audio id=a></audio>');
    same(now, await t.eval(look), 'the look of the natives');
    same(globals, await t.eval('Object.getOwnPropertyNames(window).sort()'), 'the globals');
  }],
  ['Web Audio straight to the speakers', 0.5, '<script>const c = new AudioContext(); const o = TONE(c); const back = o.connect(c.destination)</script>', async (t) => {
    ok(await t.eval('back === c.destination'), 'connect gives back what it was given');
    near(await t.eval('HEARD(c)'), FULL * 0.5, 'the signal');
    await t.eval(at(0.1));
    near(await t.eval('HEARD(c, 450)'), FULL * 0.1, 'the signal after the slider moved');
    await t.eval('o.disconnect(c.destination)');
    near(await t.eval('HEARD(c)'), 0, 'the signal after disconnecting', 1e-6);
    await t.eval('o.connect(c.destination, 0, 0); 0');
    near(await t.eval('HEARD(c)'), FULL * 0.1, 'the signal after connecting again');
    await t.eval('o.disconnect(0)');
    near(await t.eval('HEARD(c)'), 0, 'the signal after disconnecting an output', 1e-6);
    await t.eval('o.connect(c.destination); o.disconnect()');
    near(await t.eval('HEARD(c)'), 0, 'the signal after disconnecting everything', 1e-6);
  }],
  ['Web Audio through nodes and a parameter', 0.5, '<script>const c = new AudioContext(); const g = c.createGain(); const k = new ConstantSourceNode(c, { offset: 0.5 }); k.start(); g.gain.value = 0; k.connect(g.gain); TONE(c).connect(g).connect(c.destination)</script>', async (t) => {
    near(await t.eval('HEARD(c)'), FULL * 0.25, 'the signal');
    await t.eval(at(0));
    near(await t.eval('HEARD(c, 600)'), 0, 'the signal at 0', 1e-4);
  }],
  ['an element played through Web Audio is reduced once', 0.5, '<audio id=a src=/tone.wav autoplay loop></audio><script>const c = new AudioContext(); const s = c.createMediaElementSource(a); s.connect(c.destination)</script>', async (t) => {
    await until('sound', () => t.eval('a.currentTime > 0.2'));
    near(await t.eval('HEARD(c)'), FULL * 0.5 * (16000 / 32768), 'the signal', 0.01);
    same(await t.eval('[a.volume, REAL(a)]'), [1, 1], 'volumes');
    await t.eval(at(0.25));
    near(await t.eval('HEARD(c, 450)'), FULL * 0.25 * (16000 / 32768), 'the signal after the slider moved', 0.01);
  }],
  ['an offline context is left alone', 0.5, '<script>const c = new OfflineAudioContext(1, 8000, 44100); TONE(c).connect(c.destination); const done = c.startRendering()</script>', async (t) => {
    near(await t.eval('done.then((b) => { const d = b.getChannelData(0); return Math.sqrt(d.reduce((s, v) => s + v * v, 0) / d.length); })'), FULL, 'the rendered signal');
  }],
  ['a page that replaces natives later', 0.5, `<audio id=a src=/tone.wav></audio><script>
    const calls = []; for (const n of ['get', 'set', 'has']) WeakMap.prototype[n] = () => { calls.push(n); throw 1; }; WeakRef.prototype.deref = () => { throw 1; };
    const p = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, 'volume'); const said = [];
    Object.defineProperty(HTMLMediaElement.prototype, 'volume', { ...p, set(v) { if (typeof v === 'string') said.push(v); p.set.call(this, v); } });
    a.volume = 0.5; Array.prototype[Symbol.iterator] = function () { said.push(JSON.stringify([this.length, this[0], this[1]])); return { next: () => ({ done: true }) }; }</script>`, async (t) => {
    await t.eval(at(0.2));
    near(await t.eval('REAL(a)'), 0.1, 'the real volume', 1e-9);
    const said = await t.eval('said.join("|")');
    ok(said && !said.includes(KEY) && !said.includes('3f'), `the key stays private: ${said}`);
    // Saying the same again, or with another level, changes nothing.
    await t.eval(at(0.6));
    await t.eval('p.set.call(HTMLMediaElement.prototype, said.find((s) => s.startsWith("0.2 ")))');
    near(await t.eval('REAL(a)'), 0.3, 'the real volume after a replay', 1e-9);
    ok(await t.eval('(() => { try { p.set.call(HTMLMediaElement.prototype, said[0].replace("0.2 ", "1 ")); return false; } catch { return true; } })()'), 'a forged level is refused');
  }],
  ['full volume does nothing', 1, '<audio id=a src=/tone.wav></audio>', async (t) => {
    same(await t.eval('[a.volume, REAL(a), /native/.test(HTMLMediaElement.prototype.play), Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, "volume").get.call(a)]'), [1, 1, true, 1], 'volumes');
    ok(await t.eval('AudioNode.prototype.connect.toString().includes("connect.call")'), 'connect is untouched');
  }],
  // The slider is moved for the first time while the page already plays.
  ['late: elements, loose ones too', 1, '<audio id=a src=/tone.wav autoplay loop></audio><p id=h></p><script>h.attachShadow({mode:"open"}).append(new Audio("/tone.wav")); var player = { list: [{ node: new Audio("/tone.wav") }] }; const [b, c] = [h.shadowRoot.firstChild, player.list[0].node]; const loose = (() => { const x = new Audio("/tone.wav"); window.tick = () => x.currentTime; return () => REAL(x); })()</script>', async (t) => {
    await t.eval('a.volume = 0.8');
    await t.eval(at(0.5));
    await t.eval('new Promise((r) => setTimeout(r, 150))'); // a busy page is looked through in slices
    same(await t.eval('[REAL(a), REAL(b), REAL(c), a.volume]'), [0.4, 0.5, 0.5, 0.8], 'volumes');
    same(await t.eval('tick(), loose()'), 0.5, 'the volume of one the page asks about');
    await t.eval(at(0.25));
    same(await t.eval('[REAL(a), REAL(b), REAL(c), loose()]'), [0.2, 0.25, 0.25, 0.25], 'volumes after the slider moved again');
  }],
  ['late: Web Audio in a global', 1, '<script>var Howler = new (class { constructor() { this.ctx = new AudioContext(); this.masterGain = this.ctx.createGain(); this.masterGain.connect(this.ctx.destination); TONE(this.ctx).connect(this.masterGain); } })()</script>', async (t) => {
    near(await t.eval('HEARD(Howler.ctx)'), FULL, 'the signal before');
    await t.eval(at(0.5));
    near(await t.eval('HEARD(Howler.ctx, 450)'), FULL * 0.5, 'the signal');
  }],
  ['late: Web Audio the page keeps to itself', 1, '<script>(() => { const c = new AudioContext(); const m = c.createGain(); m.connect(c.destination); window.heard = () => HEARD(c, 450); window.beep = () => { TONE(c).connect(m); }; })()</script>', async (t) => {
    await t.eval(at(0.5));
    await t.eval('beep()');
    near(await t.eval('heard()'), FULL * 0.5, 'the signal');
  }],
  ['late: a visualiser made before', 1, '<audio id=a src=/tone.wav autoplay loop></audio><script>const c = new AudioContext(); const s = c.createMediaElementSource(a); const n = c.createAnalyser(); s.connect(n); n.connect(c.destination); var keep = { s, n }</script>', async (t) => {
    await until('sound', () => t.eval('a.currentTime > 0.2'));
    await t.eval(at(0.5));
    near(await t.eval('HEARD(c, 450)'), FULL * 0.5 * (16000 / 32768), 'the signal', 0.01);
  }],
];

export async function run(edge, tabs) {
  edge.routes.set('/tone.wav', ['audio/wav', wav()]);
  edge.routes.set('/inner', '<audio src=/tone.wav autoplay loop></audio>');
  const bad = await each(tabs, CASES, async (t, [, level, html, check]) => {
    await t.scripts([SPY, at(level)]);
    await t.show(`<!doctype html><title>t</title><body>${html}`);
    await check(t);
    const errors = t.errors().filter((e) => !/play\(\)|supported source/.test(e));
    ok(!errors.length, `page errors: ${errors}`);
  });
  return [CASES.length, bad];
}
