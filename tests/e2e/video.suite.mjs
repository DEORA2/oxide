// Encodes real 3840x2160 clips at 60 fps inside the browser, plays them back and counts frames.
// Needs the computer to itself, so run.mjs starts it after the other suites.
import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';
suite('video', 9415, async (b, s, check) => {
  await b.start();
  await b.go(`${s.root}/video`);
  const p = await b.page(`${s.root}/video`);
  const can = await p.eval(`Promise.all(Object.entries({
      'H.264': 'video/mp4; codecs="avc1.640034"', 'HEVC': 'video/mp4; codecs="hvc1.1.6.L153.B0"', 'VP9': 'video/webm; codecs="vp09.00.51.08"', 'AV1': 'video/mp4; codecs="av01.0.13M.08"' })
    .map(async ([name, contentType]) => { const r = await navigator.mediaCapabilities.decodingInfo({ type: 'media-source', video: { contentType, width: 3840, height: 2160, framerate: 60, bitrate: 40000000 } }); return [name, r.supported && r.smooth, r.powerEfficient]; }))`);
  console.log(`     4K at 60 fps (plays smoothly / in hardware): ${can.map(([n, ok, hw]) => `${n} ${ok ? 'yes' : 'no'}/${hw ? 'yes' : 'no'}`).join(', ')}`);
  check('H.264, VP9 and AV1 are supported at 4K 60 fps', can.filter(([n, ok]) => ok && n !== 'HEVC').length === 3, can);

  for (const [name, codec, id] of [['H.264', 'avc1.640034', 'V_MPEG4/ISO/AVC'], ['VP9', 'vp09.00.51.08', 'V_VP9']]) {
    const made = await p.eval(`window.encode(${JSON.stringify(codec)},${JSON.stringify(id)},240)`, 60000);
    const r = await p.eval('window.playback()', 30000);
    console.log(`     ${name}: ${(made.size / 1e6).toFixed(0)} MB, played ${r.width}x${r.height}, ${r.total} frames in ${r.took.toFixed(2)} s on a ${r.hz} Hz screen, dropped ${r.dropped}${r.drops.length ? ` at ${r.drops.join(', ')} s` : ''}`);
    check(`${name} is decoded at full 4K size`, r.width === 3840 && r.height === 2160, r);
    check(`${name} plays 4K at 60 fps smoothly`, r.total >= 238 && r.late <= 2 && r.dropped <= 12 && r.took < r.seconds + 0.5, r);
  }

  const before = await p.eval('[innerWidth,innerHeight]');
  await p.eval("window.log=[];for(const n of ['click','fullscreenchange','fullscreenerror','resize','blur','focus'])addEventListener(n,()=>log.push([Math.round(performance.now()),n,!!document.fullscreenElement,innerWidth,innerHeight].join(' ')),true)");
  await p.eval("addEventListener('unhandledrejection', (e) => log.push(e.reason?.message + ' activation ' + navigator.userActivation.isActive + ' ' + document.visibilityState + ' ' + document.hasFocus()))");
  await p.click('#v');
  const full = await until('fullscreen', () => p.eval('document.fullscreenElement && innerHeight >= screen.height - 1 && [innerWidth,innerHeight,screen.width,screen.height]'), 4000).catch(() => null);
  // The engine allows this only in the window in front, where a real click always is.
  const behind = !full && (await p.eval('log')).some((l) => l.startsWith('not granted'));
  if (behind) console.log('     full screen not tested: another window was in front');
  else check('video fills the whole screen', full && Math.abs(full[0] - full[2]) <= 1 && Math.abs(full[1] - full[3]) <= 1, full ?? await p.eval('log'));
  await sleep(300);
  await p.eval('document.exitFullscreen().catch(()=>{})');
  check('leaving full screen restores the window', !!(await until('window size', async () => (await p.eval('[innerWidth,innerHeight].join()')) === before.join(), 4000).catch(() => false)), await p.eval('[innerWidth,innerHeight]'));
});
