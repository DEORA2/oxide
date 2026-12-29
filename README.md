<img src="assets/oxide-256.png" width="96" alt="">

# Oxide

A Windows web browser written in Rust, with ad and tracker blocking built in, Chrome extensions and 4K video.

**[Download Oxide-Setup.exe](https://github.com/DEORA2/oxide/releases/latest)** and run it. It installs Oxide for one user, without administrator rights. It needs nothing else on Windows 11. Some Windows 10 computers lack WebView2, Microsoft's free engine; the installer notices that, gets Microsoft's own installer from Microsoft (2 MB, which then fetches the rest), checks Microsoft's signature on it, and runs it. Without internet it installs Oxide and offers to try again. The file has no certificate that Windows knows, so Windows warns about it: "More info", then "Run anyway". Versions before 0.4.0 do not update themselves: run a newer setup file once, which keeps everything. From then on Oxide does it alone.

Pages are drawn by Chromium, through the WebView2 engine that comes with Windows and that Microsoft keeps updated. The rest is Rust: windows, tabs, blocking, extensions, history, bookmarks, downloads, sessions and settings.

## What it does

- **Blocking**: EasyList and EasyPrivacy (about 142,000 rules), checked before a request leaves the computer. Hides leftover ad boxes, removes tracking codes such as `utm_source` from links, stops unasked pop-ups. The shield button shows what was blocked and turns blocking off for one site. Lists refresh every four days; you can add your own rules in Settings.
- **Ads that open a tab when you click**: blocked too. The address bar then says "Tab blocked"; click it to see what it was, open it anyway, or always allow it on that site. Settings has a stricter mode.
- **Cookie notices**: Oxide presses the button that refuses, or hides the notice. It leaves "pay or agree" walls to you, and Settings can turn it off for one site or all.
- **Hide this element**: right-click anything on a page to hide it for good on that site. The shield button brings it back.
- **Extensions**: press the Chrome Web Store's own "Add" button, or load an unpacked folder from the Extensions page. Oxide checks the signatures of the package, the store's included, then lists its permissions before anything is installed. Updates come once a day; one that wants more access waits for you. Pages an extension opens by itself appear as tabs. Themes from the store work too: Oxide uses their colors.
- **Video**: up to 4K at 60 frames per second in H.264, VP9 and AV1, plus HEVC where the graphics card supports it. The graphics card does the decoding when it can. On the page of a YouTube video, Oxide leaves out the moving glow and the round corners around it, which cost about as much graphics work as the video itself; Settings can bring them back.
- **Spaces**: separate sets of tabs, such as "School" and "Gaming", each with a name, a color and its own sign-ins, so you can use two accounts of one site at once. The mark before the tabs, or "Spaces" in the menu, switches between them; tabs can be moved over. Each space has its own cookies, site storage, saved passwords, site permissions and extension data. Bookmarks, history, extensions and settings are the same in all.
- **Many tabs**: groups with names and colors that fold up, tabs on top or in a strip at the side, and two pages side by side with a divider you can drag.
- **Reading view** (F9): the article alone, with your choice of size, width, typeface and paper.
- **Volume per tab**: in the menu of a tab, next to Mute.
- **Your own shortcuts**: Settings, "Keyboard shortcuts". Press Add, then the keys.
- **Your own look**: eight color themes or your own, accent color, tab shape and width, spacing, toolbar size, animation speed, which buttons the toolbar has and in what order, and a new tab page with your picture, colors, clock, greeting and shortcuts. Every section of Settings can be reset and undone, and settings can be saved to a file.
- **Page tools**: screenshots of the screen or the whole page, videos in a small window on top, dark versions of websites that have none, saving pages, permissions and data per site. Downloads go on when you close the tab they came from, and continue after a lost connection.
- **Updates**: Oxide looks for a new version every four hours, fetches it in the background, and starts with it the next time, or when you press Restart. If the new version does not come up, the one before it is put back and opens with your tabs. Settings has the switch and the list of what is new.
- **Tabs and pages**: tabs you can drag, also into a window of their own on another screen, pin, mute and put to sleep; a search over all open tabs; recently closed tabs and windows; lists behind Back and Forward; session restore; private windows; a zoom per site; recovery after a crash.
- **Sign-ins from another browser**: Settings, "From another browser". Oxide reads Firefox's cookies directly. Chrome, Edge, Brave, Vivaldi and Opera lock theirs, so Oxide gives you a small extension to load there: press "Send to Oxide" and the cookies come straight over, without leaving the computer. The extension then removes itself. It can also bring the local storage of the sites you have open.
- **Finding things**: addresses finish as you type; words such as `@w` search one site directly; bookmarks and history can be copied from Chrome, Edge, Brave and Vivaldi. Ideas from the search engine are off until you turn them on, because they send what you type.

## Safety

- Every finished download is checked by Microsoft Defender, or by whichever antivirus program Windows has in its place, before it can be opened from Oxide. A file with a virus is removed. If no scanner answers, the list says "Not checked for viruses". No scanner knows every virus.
- Downloaded files are marked as coming from the internet, so Windows and Office treat them with care. Oxide asks before it opens a kind of file that can run programs.
- Oxide's own pages accept commands only from themselves, run no code from outside, and take text from websites as text. Websites cannot give the browser commands. The one exception is the Chrome Web Store's page: it can see which extensions are installed, turn one off (Oxide tells you), and ask you to add, turn on or remove one, and nothing more.
- Websites cannot reach your router, printer or programs on this PC without a question, cannot open local files or files on other computers, and cannot start the parts of Windows that have been used for attacks.
- The program loads its libraries from Windows' own folder only, and is built with the usual protections against memory errors.
- Updates come from Oxide's page on GitHub and are used only if they carry the signature of the maker's key, whose public half is built into the program. A changed, incomplete or older file is refused. This cannot protect the very first download: get the setup file from the page itself or from someone you trust. GitHub sees your address and the time when Oxide asks, as with any visit.
- The engine, where most holes in browsers are found, is updated by Microsoft. Oxide offers to restart when a new version is there. No browser is safe from everything: do not run files you do not trust.

## Limits

- WebView2 has no toolbar support for extensions, so Oxide shows their pop-ups itself. Extensions that change only page content or network requests work best. Ones that need the side panel, toolbar badges, keyboard shortcuts, or access granted by clicking their button may work partly or not at all.
- Extensions do not run in private windows.
- Spaces keep sign-ins apart, not people: everyone who can use your Windows account can open all of them. Websites may still notice that two accounts share one computer and one connection.
- Clearing browsing data covers all spaces. Deleting a space deletes its sign-ins and site data for good.
- A copy started with `--data-dir` does not update itself.
- If Oxide is where your Windows account may not write, it says in Settings that there is a new version, and you run the setup file yourself.
- An extension could read a local file that is open in a tab. Oxide asks before an extension opens one.
- Some cookie notices are missed: those built into the page instead of lying over it, and those in closed parts of a page.
- Telling an ad tab from a real one is a judgment. A site that opens another site through a script may be stopped by mistake, and a new ad network behind a normal-looking button may get through once.
- Ad boxes inside embedded frames are blocked but not hidden. Video ads that a site mixes into its own stream can get through.
- Copied sign-ins do not work everywhere. Some sites, often Google and banks, tie them to one browser, and some keep them in places that cannot be copied. Those ask you to sign in again.
- "Clear data" for a limited time range can miss site storage written in the last five seconds.
- Programs that draw over other windows can crash the engine. RivaTuner Statistics Server (part of MSI Afterburner) did so twice in testing. Oxide restarts with your tabs; to prevent it, add `msedgewebview2.exe` to RivaTuner with "Application detection level" set to None.

## Shortcuts

| Keys | Action |
| --- | --- |
| Ctrl+T, Ctrl+W, Ctrl+Shift+T | New tab, close tab, reopen tab |
| Ctrl+Tab, Ctrl+1 to 9, Ctrl+Shift+A | Switch tabs, find an open tab |
| Ctrl+L | Address bar |
| Ctrl+Shift+N | Private window |
| Ctrl+Shift+Page Up, Ctrl+Shift+Page Down | Previous space, next space |
| Ctrl+D, Ctrl+Shift+B, Ctrl+H, Ctrl+J | Bookmark, bookmarks bar, history, downloads |
| Ctrl+Shift+S, Shift+Esc | Screenshot, task manager |
| Ctrl+Shift+E, Ctrl+Shift+, | Split view, tabs at the side |
| F9 | Reading view |
| Ctrl+F, Ctrl+P, F11, F12 | Find, print, full screen, developer tools |

All of them can be changed in Settings.

## Building

Needs a current Rust (built with 1.101) and the Visual Studio C++ build tools.

```powershell
cargo build --release
```

A program built this way updates itself from this page too, so the next release would replace your own build. To prevent that, turn off "Keep Oxide up to date" in Settings, or empty both `assets/*-key.der` before you build.

If the project sits in a deeply nested folder, linking can fail with `LNK1104` because paths pass 260 characters. Move it somewhere shorter or set `CARGO_TARGET_DIR` to a short path.

`tools/build-setup.ps1` builds the browser and the installer and puts both into `dist`. The installer is a program of its own in `installer`; `pack` puts the finished browser behind it. After changing the dependencies, run `node tools/licenses.mjs` to renew the list of licenses.

## Tests

`cargo test` runs the unit tests. The browser tests start the real program with throwaway profiles and need Node 22.13 or later. Windows open on screen while they run; leave them alone. After a small change the suites for that part are enough: name them after the program, as in `node tests/e2e/run.mjs dist/oxide-browser.exe carry boxes`.

```powershell
node tests/e2e/run.mjs dist/oxide-browser.exe
node tests/pages/run.mjs
node tests/setup.mjs "dist/Oxide Setup.exe"
node tests/update.mjs "dist/Oxide Setup.exe"
node tests/check-exe.mjs dist/oxide-browser.exe "dist/Oxide Setup.exe"
```

## Releasing

`tools/publish-key.ps1` makes the signing key, once. Windows locks its secret half, which stays in a folder outside the project, so that only one Windows account on one computer can use it, without a password. `tools/update-key.ps1` makes a spare one under a password that can be copied to a safe place, for the day that computer is lost. The public halves, `assets/*-key.der`, belong to the program, which accepts either. As long as both files are empty, updates are off.

For a new version, raise the number in `Cargo.toml`, write what is new into `CHANGES.md`, commit, push, and run

```powershell
powershell -ExecutionPolicy Bypass -File tools\release.ps1
```

It builds, signs, and publishes `Oxide-Setup.exe` and `update.txt` without asking, and checks the finished files. With `-Test` it also runs the unit tests and the tests of the installer and of updates, which is wise after changes to those; with `-Rehearse` it stops before publishing; with `-Spare` it signs with the spare key.

- `update.txt` has the signatures (ECDSA P-256, base64) in its first line. The rest is what they sign: version, size and SHA-256 of the setup file, SHA-256 of the program, and the notes.
- To change to another key, add the new public half to `KEYS` in `src/update.rs`, publish a version signed with an old one, and sign with the new one after that. If all keys are lost, everyone has to install the next version by hand.
- After an update that failed, the old version opens a profile that the new one has already used. So stored data may gain fields, entries and tables, but nothing that is there may change its meaning or be removed.

## Data and options

Your profile is in `%LOCALAPPDATA%\OxideBrowser`. Options: `--private`, `--data-dir=<folder>`, `--load-extension=<folder>`, and any address or file to open.

The filter lists are by the EasyList authors and are licensed GPL-3.0-or-later and CC BY-SA 3.0-or-later. See `filters/README.md`. The licenses of everything Oxide is made of are in `assets/licenses.txt`, in Settings under "About", and beside the installed program.
