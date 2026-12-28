// Volume per tab. Runs in every frame before the page's own scripts, and once more whenever the user moves the slider.
// The first run takes hold of everything that makes sound; later runs only hand over the new level.
// The page keeps seeing the volume it set itself: what is heard is that times the level.
(() => {
  'use strict'; // also keeps a page from reading this source through a stack trace
  const key = __KEY__;
  let level = __VOLUME__;
  level = level >= 0 && level <= 1 ? level : 1;

  // A new level is handed over as a string assigned to `HTMLMediaElement.prototype.volume`, which only fails in a page
  // where nothing was installed. A page that replaced the setter sees the string but not the key, because the proof is
  // worked out without calling anything a page can replace, not even by accident as `[a, b] = …` would.
  const SIGNS = ' !"#$%&\'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~';
  const proof = (text) => {
    const all = key + text + key;
    let a = 1;
    let b = 2;
    for (let i = 0; i < all.length; i++) {
      let c = 0;
      while (c < SIGNS.length && SIGNS[c] !== all[i]) c++;
      a = ((a ^ c) >>> 0) * 65599 % 4294967291;
      b = ((b ^ a) >>> 0) * 40503 % 4294967279;
    }
    return a + '.' + b;
  };
  try {
    const text = level + ' ' + +performance.now();
    HTMLMediaElement.prototype.volume = text + ' ' + proof(text);
    return;
  } catch { /* the first run */ }
  if (level === 1) return;

  try { install(); } catch { /* a page without sound, or one that broke its own natives */ }

  function install() {
    const { apply, construct } = Reflect;
    const { getOwnPropertyDescriptor: describe, getOwnPropertyNames: namesOf, keys, defineProperty: define } = Object;
    const get = (on, name) => { const f = describe(on.prototype, name).get; return (me) => apply(f, me, []); };
    const own = (o) => { const p = o.constructor.prototype; for (const k of ['get', 'set', 'has', 'add']) if (p[k]) o[k] = p[k]; return o; }; // the page may replace those of the prototype
    const late = !!document.body; // the page was already running: some of what plays has to be found first

    // ---- replacing natives without it showing

    const natives = own(new WeakMap()); // ours → the one it stands for
    const dress = (f, traps) => { const p = new Proxy(f, { __proto__: null, ...traps }); natives.set(p, f); return p; };
    const patch = (on, name, act, kind = 'value') => {
      const d = on && describe(on, name);
      if (typeof d?.[kind] !== 'function' || !d.configurable) return;
      d[kind] = dress(d[kind], { apply: act });
      define(on, name, d);
    };
    const patchNew = (name, act) => {
      const d = describe(window, name);
      if (typeof d?.value !== 'function' || !d.configurable) return;
      d.value = dress(d.value, { construct(f, args, as) { const made = construct(f, args, as); act(made); return made; } });
      define(window, name, d);
    };
    /** Does something with `this` first and then what the native does. */
    const first = (act) => (f, me, args) => { act(me); return apply(f, me, args); };
    patch(Function.prototype, 'toString', (f, me, args) => apply(f, natives.get(me) ?? me, args));

    /** A list that does not keep what is on it alive. */
    const { deref } = WeakRef.prototype;
    const herd = () => {
      let list = [];
      let room = 64;
      const each = (f) => { for (let i = 0; i < list.length; i++) { const o = apply(deref, list[i], []); if (o) f(o); } };
      const add = (o) => {
        if (list.length > room) { const kept = []; each((x) => { kept[kept.length] = new WeakRef(x); }); list = kept; room = 64 + kept.length * 2; }
        list[list.length] = new WeakRef(o);
      };
      return { add, each };
    };

    // ---- audio and video elements

    const media = HTMLMediaElement.prototype;
    const { get: readVolume, set: writeVolume } = describe(media, 'volume');
    const wanted = own(new WeakMap()); // the volume the page gave each element
    const routed = own(new WeakSet()); // elements that are heard through Web Audio, where the level is applied already
    const elements = herd();
    // Silence is a volume nobody can hear instead of 0, so that the page still gets its event when it changes the volume.
    const fit = (el) => apply(writeVolume, el, [wanted.get(el) * (routed.has(el) ? 1 : level || 1e-6)]);
    const meet = (el) => {
      if (wanted.has(el)) return;
      try { wanted.set(el, apply(readVolume, el, [])); elements.add(el); fit(el); } catch { /* not one of them */ }
    };

    let newest = 0;
    const handedOver = (v) => {
      const m = apply(exec, /^(\S+) (\S+)(?= )/, [v]);
      if (!m || v !== m[0] + ' ' + proof(m[0])) return false;
      if (+m[2] >= newest) { newest = +m[2]; change(+m[1]); } // an old level said again does nothing
      return true;
    };
    const { exec } = RegExp.prototype;
    patch(media, 'volume', (f, me, args) => { meet(me); return wanted.has(me) ? wanted.get(me) : apply(f, me, args); }, 'get');
    patch(media, 'volume', (f, me, args) => {
      if (me === media && typeof args[0] === 'string' && handedOver(args[0])) return;
      meet(me);
      if (!wanted.has(me)) return apply(f, me, args);
      const v = +args[0];
      if (!(v >= 0 && v <= 1)) return apply(f, me, [v]); // the native knows what to complain about
      wanted.set(me, v);
      fit(me);
    }, 'set');
    for (const name of ['play', 'load']) patch(media, name, first(meet));
    for (const name of ['src', 'srcObject', 'autoplay']) patch(media, name, first(meet), 'set');
    // An element made before this ran and kept out of the document shows itself when the page asks how it is doing.
    if (late) {
      patch(media, 'pause', first(meet));
      for (const name of ['currentTime', 'paused', 'duration', 'ended', 'readyState', 'muted', 'src', 'currentSrc', 'buffered']) patch(media, name, first(meet), 'get');
      patch(media, 'currentTime', first(meet), 'set');
    }
    patchNew('Audio', meet);
    const named = (i) => (f, me, args) => {
      const el = apply(f, me, args);
      if (typeof args[i] === 'string' && apply(exec, /^(\w+:)?(audio|video)$/i, [args[i]])) meet(el);
      return el;
    };
    patch(Document.prototype, 'createElement', named(0));
    patch(Document.prototype, 'createElementNS', named(1));

    // Elements that came with the page announce themselves before they make a sound. Their events do not leave a shadow tree.
    const { addEventListener: listen } = window;
    const targetOf = get(Event, 'target');
    const rootOf = get(Element, 'shadowRoot');
    const heard = (e) => meet(targetOf(e));
    const watch = (root) => { for (const name of ['loadstart', 'loadedmetadata', 'play', 'playing']) apply(listen, root, [name, heard, true]); };
    const query = { doc: Document.prototype.querySelectorAll, part: DocumentFragment.prototype.querySelectorAll };
    const search = (root) => {
      const all = apply(root === document ? query.doc : query.part, root, ['*']);
      for (let i = 0; i < all.length; i++) {
        const name = all[i].localName;
        if (name === 'audio' || name === 'video') meet(all[i]);
        const inner = rootOf(all[i]);
        if (inner) { watch(inner); search(inner); }
      }
    };
    const start = () => { try { search(document); } catch { /* the page is gone */ } };
    const arm = () => { watch(window); for (const name of ['DOMContentLoaded', 'load']) apply(listen, window, [name, start]); };
    patch(Element.prototype, 'attachShadow', (f, me, args) => { const root = apply(f, me, args); watch(root); return root; });
    // Writing a new document drops every listener.
    for (const name of ['open', 'write', 'writeln']) patch(Document.prototype, name, (f, me, args) => { const out = apply(f, me, args); if (me === document) arm(); return out; });
    arm();
    if (late) start();

    // ---- Web Audio: a gain of ours sits in front of the speakers of every context

    const gates = own(new WeakMap()); // speakers → { gain, used, waiting }
    const allGates = herd();
    let change = (v) => { level = v; elements.each(fit); };
    if (!window.AudioContext) return found();

    const node = AudioNode.prototype;
    const { connect, disconnect } = node;
    const { createGain } = BaseAudioContext.prototype;
    const { setTargetAtTime, cancelScheduledValues } = AudioParam.prototype;
    const { set: writeValue } = describe(AudioParam.prototype, 'value');
    const [contextOf, outputsOf, speakersOf, nowOf, gainOf, elementOf, lengthOf] = [get(AudioNode, 'context'), get(AudioNode, 'numberOfOutputs'), get(BaseAudioContext, 'destination'),
      get(BaseAudioContext, 'currentTime'), get(GainNode, 'gain'), get(MediaElementAudioSourceNode, 'mediaElement'), get(OfflineAudioContext, 'length')];
    const offline = (ctx) => { try { return lengthOf(ctx) >= 0; } catch { return false; } };
    const shape = ['channelCount', 'channelInterpretation'].map((name) => describe(node, name));
    // Mixes channels just as the speakers would.
    const alike = (gain, to) => { for (let i = 0; i < 2; i++) apply(shape[i].set, gain, [apply(shape[i].get, to, [])]); };
    const { set: writeMode } = describe(node, 'channelCountMode');

    const gateOf = (speakers) => {
      if (gates.has(speakers)) return gates.get(speakers);
      const ctx = contextOf(speakers);
      let gate = null;
      if (!offline(ctx)) {
        const gain = apply(createGain, ctx, []);
        apply(writeMode, gain, ['explicit']);
        alike(gain, speakers);
        apply(writeValue, gainOf(gain), [level]);
        apply(connect, gain, [speakers]);
        gate = { gain, used: false, waiting: [] };
        allGates.add(speakers);
      }
      gates.set(speakers, gate);
      return gate;
    };
    /** The gate when `to` is the speakers of a context that plays, else nothing. */
    const gateAt = (to) => { try { return speakersOf(contextOf(to)) === to ? gateOf(to) : null; } catch { return null; } };
    const opened = (gate) => {
      gate.used = true;
      for (let i = 0; i < gate.waiting.length; i++) { const el = apply(deref, gate.waiting[i], []); if (el) { routed.add(el); fit(el); } }
      gate.waiting = [];
    };
    /** An element that plays into a context gets its level there, as soon as anything of that context passes the gate. */
    const taken = (source) => {
      try {
        const el = elementOf(source);
        const gate = gateOf(speakersOf(contextOf(source)));
        meet(el);
        gate.waiting[gate.waiting.length] = new WeakRef(el);
        if (gate.used) opened(gate);
      } catch { /* another kind of node */ }
    };

    // Whether a node from before is connected to the speakers cannot be asked, but disconnecting tells.
    const known = own(new WeakSet());
    const meetNode = (n) => {
      if (!late || known.has(n)) return;
      try {
        const speakers = speakersOf(contextOf(n));
        known.add(n);
        const gate = n !== speakers && gateOf(speakers);
        if (!gate || n === gate.gain) return;
        for (let i = 0; i < outputsOf(n); i++) {
          try { apply(disconnect, n, [speakers, i]); } catch { continue; }
          apply(connect, n, [gate.gain, i]);
          opened(gate);
        }
        taken(n);
      } catch { /* not a node */ }
    };

    patch(node, 'connect', (f, me, args) => {
      meetNode(me);
      meetNode(args[0]);
      const to = args[0];
      const gate = gateAt(to);
      if (!gate) return apply(f, me, args);
      args[0] = gate.gain;
      apply(f, me, args);
      opened(gate);
      return to;
    });
    patch(node, 'disconnect', (f, me, args) => {
      meetNode(me);
      const to = args[0];
      const gate = gates.get(to);
      if (gate) {
        args[0] = gate.gain;
        try { return apply(f, me, args); } catch { args[0] = to; } // the native says what is wrong
      }
      return apply(f, me, args);
    });
    for (const name of ['channelCount', 'channelInterpretation']) {
      patch(node, name, (f, me, args) => { const out = apply(f, me, args); const gate = gates.get(me); if (gate) alike(gate.gain, me); return out; }, 'set');
    }
    patch(AudioContext.prototype, 'createMediaElementSource', (f, me, args) => { const made = apply(f, me, args); taken(made); return made; });
    patchNew('MediaElementAudioSourceNode', taken);
    if (late) {
      patch(GainNode.prototype, 'gain', first(meetNode), 'get');
      for (const name of ['getByteFrequencyData', 'getByteTimeDomainData', 'getFloatFrequencyData', 'getFloatTimeDomainData']) patch(AnalyserNode.prototype, name, first(meetNode));
    }
    change = (v) => {
      level = v;
      elements.each(fit);
      allGates.each((speakers) => {
        // A short slide, because a jump in the level clicks.
        const p = gainOf(gates.get(speakers).gain);
        const now = nowOf(contextOf(speakers));
        apply(cancelScheduledValues, p, [now]);
        apply(setTargetAtTime, p, [level, now, 0.015]);
      });
    };
    found();

    /** Goes through what the page keeps in its globals, where sound libraries hold their nodes and loose elements. */
    function found() {
      if (!late) return;
      const seen = own(new WeakSet());
      const queue = [window];
      const wait = window.setTimeout;
      let i = 0;
      let slices = 0;
      seen.add(window);
      go();
      // A little at a time, so that a page with a lot in it does not stop.
      function go() {
        const from = i;
        const end = performance.now() + 25;
        for (; i < queue.length && i < 20000; i++) {
          if (i % 50 === 0 && i > from && performance.now() > end) { if (++slices < 10) wait(go, 20); return; }
          look(queue[i]);
        }
      }
      function look(o) {
        try {
          if (o instanceof Node && !(o instanceof HTMLMediaElement) || ArrayBuffer.isView(o) || Array.isArray(o) && o.length > 2000) return;
          if (o instanceof HTMLMediaElement) { meet(o); return; }
          if (window.AudioNode && o instanceof AudioNode) { meetNode?.(o); return; }
          const names = o === window ? keys(o) : namesOf(o); // without the thousand things the engine itself put there
          for (let j = 0; j < names.length && j < 3000; j++) {
            const v = describe(o, names[j])?.value;
            if (v && (typeof v === 'object' || typeof v === 'function') && !seen.has(v)) { seen.add(v); queue[queue.length] = v; }
          }
        } catch { /* a window of another site, or something that does not want to be looked at */ }
      }
    }
  }
})();
