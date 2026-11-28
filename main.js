'use strict';

const { app, BrowserWindow, ipcMain, shell, dialog, clipboard, nativeImage, nativeTheme, Notification } = require('electron');
const { autoUpdater } = require('electron-updater');
const path = require('node:path');
const fs = require('node:fs');
const fsp = require('node:fs/promises');
const os = require('node:os');
const https = require('node:https');
const { spawn, spawnSync } = require('node:child_process');
const { randomUUID } = require('node:crypto');

const VERBOSE = !!process.env.AIRFETCH_DEV;

const APP_ICON_PATH = path.join(__dirname, 'icons', 'dock-icon.png');

// ───────────────────────────────────────────────────────────── logging ─────
function log(level, msg) {
  if (level === 'debug' && !VERBOSE) return;
  // eslint-disable-next-line no-console
  console.log(`[${level.toUpperCase()}] ${msg}`);
}

// ─────────────────────────────────────────────────────────── constants ─────
const USER_DATA = () => app.getPath('userData');
const BIN_DIR = () => path.join(USER_DATA(), 'bin');
const BIN_NAME = process.platform === 'win32' ? 'yt-dlp.exe' : 'yt-dlp';
const BIN_PATH = () => path.join(BIN_DIR(), BIN_NAME);
// Sibling file written by the background updater. Swapped over BIN_PATH on the
// next launch so we never replace the binary while it's in use.
const BIN_UPGRADE_NAME = process.platform === 'win32' ? 'yt-dlp-upgrade.exe' : 'yt-dlp-upgrade';
const BIN_UPGRADE_PATH = () => path.join(BIN_DIR(), BIN_UPGRADE_NAME);
const LEGACY_HISTORY_PATH = () => path.join(USER_DATA(), 'history.json');
const PREFS_PATH = () => path.join(USER_DATA(), 'prefs.json');

// Default download root (~/Downloads/Airfetch). Per-project folders live
// under here unless the user picks a custom location.
function defaultDownloadRoot() {
  return path.join(app.getPath('downloads'), 'Airfetch');
}

// yt-dlp handles all of these natively via --cookies-from-browser. Each
// entry also carries a representative user-agent so requests look like
// they came from the same browser the cookies were lifted from.
const CHROME_UA =
  'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 ' +
  '(KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36';
const SAFARI_UA =
  'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 ' +
  '(KHTML, like Gecko) Version/17.6 Safari/605.1.15';
const FIREFOX_UA =
  'Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:128.0) ' +
  'Gecko/20100101 Firefox/128.0';
const EDGE_UA =
  'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 ' +
  '(KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36 Edg/143.0.0.0';

const BROWSERS = [
  { id: 'none',         label: 'None',          ytdlp: null,       ua: null },
  { id: 'safari',       label: 'Safari',        ytdlp: 'safari',   ua: SAFARI_UA },
  { id: 'chrome',       label: 'Chrome',        ytdlp: 'chrome',   ua: CHROME_UA },
  { id: 'chromeCanary', label: 'Chrome Canary', ytdlp: 'chrome',   ua: CHROME_UA },
  { id: 'arc',          label: 'Arc',           ytdlp: 'chrome',   ua: CHROME_UA },
  { id: 'dia',          label: 'Dia',           ytdlp: 'chrome',   ua: CHROME_UA },
  { id: 'firefox',      label: 'Firefox',       ytdlp: 'firefox',  ua: FIREFOX_UA },
  { id: 'edge',         label: 'Edge',          ytdlp: 'edge',     ua: EDGE_UA },
  { id: 'brave',        label: 'Brave',         ytdlp: 'brave',    ua: CHROME_UA },
  { id: 'chromium',     label: 'Chromium',      ytdlp: 'chromium', ua: CHROME_UA },
  { id: 'opera',        label: 'Opera',         ytdlp: 'opera',    ua: CHROME_UA },
  { id: 'vivaldi',      label: 'Vivaldi',       ytdlp: 'vivaldi',  ua: CHROME_UA },
];

function userAgentFor(browserId) {
  const b = BROWSERS.find(x => x.id === browserId);
  return b ? b.ua : null;
}

// curl_cffi only ships Chrome/Edge/Safari fingerprints, so every Chromium
// browser (and Firefox, which has no target of its own) maps to "chrome" and
// only Safari gets "safari". The family name lets yt-dlp pick the newest
// build it bundles — see chooseImpersonate / probeImpersonateTargets.
function impersonateTargetFor(browserId) {
  return browserId === 'safari' ? 'safari' : 'chrome';
}

// Decide which --impersonate target to pass for these options. Returns null
// when the user already set their own --impersonate in custom args, or when
// the active binary can't actually do the target (Homebrew yt-dlp usually
// lacks curl_cffi). `supported` is the Set produced by probeImpersonateTargets.
function chooseImpersonate(opts, supported) {
  if (/(^|\s)--impersonate(\s|=|$)/.test(opts.customArgs || '')) return null;
  const target = impersonateTargetFor(opts.cookiesFromBrowser);
  return supported && supported.has(target) ? target : null;
}

const DEFAULT_OPTIONS = () => ({
  mode: 'video',
  videoContainer: 'mp4',
  videoQuality: 'best',
  audioFormat: 'mp3',
  audioQuality: 0,
  outputDirectory: defaultDownloadRoot(),
  outputTemplate: '%(title)s [%(id)s].%(ext)s',
  restrictFilenames: false,
  writeSubtitles: false,
  autoSubtitles: false,
  embedSubtitles: false,
  subtitleLanguages: 'en',
  embedThumbnail: true,
  embedMetadata: true,
  embedChapters: false,
  sponsorBlockRemove: false,
  recodeFormat: 'none',
  splitByChapters: false,
  writeThumbnail: false,
  writeDescription: false,
  writeInfoJSON: false,
  cookiesFromBrowser: 'none',
  cookiesBrowserProfile: '',
  cookiesFile: null,
  downloadPlaylist: false,
  playlistItems: '',
  concurrentFragments: 4,
  rateLimit: '',
  retries: 10,
  proxy: '',
  limitStart: '',
  limitEnd: '',
  minFilesize: '',
  maxFilesize: '',
  dateBefore: '',
  dateAfter: '',
  ageLimit: '',
  customFormat: '',
  customArgs: '',
});

const DEFAULT_PREFS = () => ({
  cookiesBrowser: 'safari',
  cookiesProfile: '',
  onboardingCompleted: false,
  notifyOnComplete: true,
  // Cap parallel downloads so a 100-URL batch doesn't fork 100 yt-dlp
  // processes at once — that thrashes the network (sites rate-limit and
  // start returning 412/429), spikes RAM (each yt-dlp is a ~50-100 MB
  // PyInstaller bundle), and bottlenecks ffmpeg postprocessing on a
  // single CPU. 4 is a safe default; users can override in prefs.json.
  maxConcurrentDownloads: 4,
  defaults: DEFAULT_OPTIONS(),
  projects: [],
  activeProjectId: null,
});

// ────────────────────────────────────────────────────── arg-builder ───────
// Mirrors DownloadOptions.arguments(for:) in DownloadOptions.swift.
function buildArguments(opts, urls) {
  const args = [];
  args.push('--newline', '--no-simulate', '--progress');
  // Use ASCII Unit Separator (U+001F) as the field delimiter. YouTube
  // titles regularly contain a literal "|", which would break a
  // pipe-split parser and shift every following field by one.
  args.push('--progress-template',
    'download:[AFPROG]%(progress.status)s\x1f%(progress._percent_str)s\x1f%(progress._eta_str)s\x1f%(progress._speed_str)s\x1f%(progress._downloaded_bytes_str)s\x1f%(progress._total_bytes_str)s\x1f%(info.id)s\x1f%(info.title)s');
  args.push('--print', 'video:[AFMETA]%(id)s\x1f%(title)s\x1f%(duration)s\x1f%(uploader)s\x1f%(thumbnail)s\x1f%(webpage_url)s\x1f%(playlist_index)s\x1f%(playlist_count)s');
  args.push('--print', 'after_move:[AFFILE]%(id)s\x1f%(filepath)s');

  if (opts.outputDirectory) args.push('-P', opts.outputDirectory);
  args.push('-o', opts.outputTemplate || '%(title)s [%(id)s].%(ext)s');
  if (opts.restrictFilenames) args.push('--restrict-filenames');

  const ua = userAgentFor(opts.cookiesFromBrowser);
  if (ua) args.push('--user-agent', ua);
  // PornHub (and a growing set of sites) reject yt-dlp's default request
  // backend with HTTP 410 Gone — they fingerprint the TLS/HTTP2 handshake and
  // only answer real browsers. --impersonate replays a genuine browser
  // fingerprint via curl_cffi and clears the 410. Set by launchProcess /
  // buildCommandPreview only when the active binary actually supports it.
  if (opts._impersonate) args.push('--impersonate', opts._impersonate);

  const heightLimits = {
    q2160: 2160, q1440: 1440, q1080: 1080,
    q720: 720, q480: 480, q360: 360,
  };
  const customF = (opts.customFormat || '').trim();
  if (opts.mode === 'video') {
    if (customF) {
      args.push('-f', customF);
      args.push('--merge-output-format', opts.videoContainer);
    } else {
      const h = heightLimits[opts.videoQuality];
      const cap = h ? `[height<=${h}]` : '';
      if (opts.videoContainer === 'mp4') {
        args.push('-f',
          `bestvideo${cap}[ext=mp4][vcodec^=avc1]+bestaudio[ext=m4a][acodec^=mp4a]/` +
          `bestvideo${cap}[ext=mp4][vcodec^=avc1]+bestaudio[ext=m4a]/` +
          `bestvideo${cap}[vcodec^=avc1]+bestaudio[acodec^=mp4a]/` +
          `best${cap}[ext=mp4][vcodec^=avc1]/best${cap}[ext=mp4]/best${cap}`);
        args.push('--merge-output-format', 'mp4');
      } else if (opts.videoQuality === 'worst') {
        args.push('-f', 'worst');
        args.push('--merge-output-format', opts.videoContainer);
      } else {
        args.push('-f', `bestvideo${cap}+bestaudio/best${cap}`);
        args.push('--merge-output-format', opts.videoContainer);
      }
    }
    if (opts.recodeFormat && opts.recodeFormat !== 'none') {
      args.push('--recode-video', opts.recodeFormat);
    }
  } else {
    args.push('-x');
    args.push('--audio-format', opts.audioFormat);
    args.push('--audio-quality', String(opts.audioQuality));
    if (customF) args.push('-f', customF);
    else args.push('-f', 'bestaudio[ext=m4a]/bestaudio/best');
  }

  if (opts.writeSubtitles) args.push('--write-subs');
  if (opts.autoSubtitles) args.push('--write-auto-subs');
  if ((opts.writeSubtitles || opts.autoSubtitles) && opts.subtitleLanguages) {
    args.push('--sub-langs', opts.subtitleLanguages);
  }
  if (opts.embedSubtitles) args.push('--embed-subs');

  if (opts.embedThumbnail) {
    args.push('--embed-thumbnail');
    // YouTube serves webp/avif thumbnails which ffmpeg can't reliably
    // mux into mp4/m4a — postprocessing dies with
    //   "Postprocessing: Error opening output files: Invalid argument"
    // even though the video itself downloaded fine. Forcing the
    // thumbnail to jpg before the embed step keeps it inside the set
    // every container actually supports.
    args.push('--convert-thumbnails', 'jpg');
  }
  if (opts.embedMetadata) args.push('--embed-metadata');
  if (opts.embedChapters) args.push('--embed-chapters');
  if (opts.sponsorBlockRemove) args.push('--sponsorblock-remove', 'sponsor,selfpromo,interaction');
  if (opts.splitByChapters) args.push('--split-chapters');
  if (opts.writeThumbnail) args.push('--write-thumbnail');
  if (opts.writeDescription) args.push('--write-description');
  if (opts.writeInfoJSON) args.push('--write-info-json');

  const browser = BROWSERS.find(b => b.id === opts.cookiesFromBrowser);
  // Arc and Dia on macOS encrypt cookies with their own Keychain entries,
  // while yt-dlp's Chrome reader only looks up "Chrome Safe Storage". Their
  // jars are decrypted ahead of time and supplied as Netscape cookie files.
  if (opts.cookiesFromBrowser === 'arc' && opts._arcCookiesFile) {
    args.push('--cookies', opts._arcCookiesFile);
  } else if (opts.cookiesFromBrowser === 'dia' && opts._diaCookiesFile) {
    args.push('--cookies', opts._diaCookiesFile);
  } else if (browser && browser.ytdlp && !opts._skipBrowserCookies) {
    let spec = browser.ytdlp;
    let skip = false;
    const profile = (opts.cookiesBrowserProfile || '').trim();
    if (opts.cookiesFromBrowser === 'arc' || opts.cookiesFromBrowser === 'dia') {
      // Chromium-based browsers with non-standard user-data dirs need a
      // profile hint joined to that browser's root, not handed verbatim to yt-dlp
      // (which would resolve it against Chrome's standard path). On macOS
      // this fallback only fires when our own decryption couldn't run; on
      // Windows it's the primary path because Chromium's master key is a
      // DPAPI blob inside `Local State` next to the profile and yt-dlp
      // can decrypt it natively without any per-app keyring lookup.
      const userData = opts.cookiesFromBrowser === 'arc' ? ARC_USER_DATA() : DIA_USER_DATA();
      const profileDir = (opts.cookiesFromBrowser === 'arc' ? pickArcProfileDir(profile) : pickDiaProfileDir(profile))
        || (userData ? path.join(userData, 'Default') : null);
      // Linux: Arc doesn't ship there, so leave cookies off rather than
      // emitting a bogus path that would clutter logs with errors.
      if (!profileDir) skip = true;
      else spec += `:${profileDir}`;
    } else if (profile) {
      spec += `:${profile}`;
    } else if (opts.cookiesFromBrowser === 'chromeCanary') {
      spec += `:${path.join(os.homedir(), 'Library/Application Support/Google/Chrome Canary/Default')}`;
    }
    if (!skip) args.push('--cookies-from-browser', spec);
  }
  if (opts.cookiesFile) args.push('--cookies', opts.cookiesFile);

  if (!opts.downloadPlaylist) args.push('--no-playlist');
  else {
    args.push('--yes-playlist');
    const items = (opts.playlistItems || '').trim();
    if (items) args.push('-I', items);
  }

  if (opts.concurrentFragments > 1) args.push('-N', String(opts.concurrentFragments));
  const rl = (opts.rateLimit || '').trim();
  if (rl) args.push('-r', rl);
  if (opts.retries !== 10) args.push('-R', String(opts.retries));
  const px = (opts.proxy || '').trim();
  if (px) args.push('--proxy', px);

  const s = (opts.limitStart || '').trim();
  const e = (opts.limitEnd || '').trim();
  if (s || e) args.push('--download-sections', `*${s || '0'}-${e || 'inf'}`);

  if (opts.minFilesize) args.push('--min-filesize', opts.minFilesize);
  if (opts.maxFilesize) args.push('--max-filesize', opts.maxFilesize);
  if (opts.dateBefore) args.push('--datebefore', opts.dateBefore);
  if (opts.dateAfter) args.push('--dateafter', opts.dateAfter);
  if (opts.ageLimit) args.push('--age-limit', opts.ageLimit);

  const custom = (opts.customArgs || '').trim();
  if (custom) args.push(...tokenise(custom));

  args.push(...urls);
  return args;
}

function tokenise(input) {
  const out = [];
  let cur = '';
  let quote = null;
  for (const ch of input) {
    if (quote) {
      if (ch === quote) quote = null;
      else cur += ch;
    } else if (ch === '"' || ch === "'") quote = ch;
    else if (/\s/.test(ch)) { if (cur) { out.push(cur); cur = ''; } }
    else cur += ch;
  }
  if (cur) out.push(cur);
  return out;
}

// ───────────────────────────────────────────────────────── persistence ────
function loadJSON(file, fallback) {
  try {
    const text = fs.readFileSync(file, 'utf8');
    return JSON.parse(text);
  } catch { return fallback; }
}
function saveJSON(file, value) {
  try {
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, JSON.stringify(value, null, 2));
  } catch (err) { log('error', `saveJSON ${file}: ${err.message}`); }
}

// ─────────────────────────────────────────────────────── yt-dlp locate ────
function locateYtdlp() {
  const managed = BIN_PATH();
  if (fs.existsSync(managed)) return managed;

  const candidates = process.platform === 'win32'
    ? ['yt-dlp.exe']
    : ['/opt/homebrew/bin/yt-dlp', '/usr/local/bin/yt-dlp', '/usr/bin/yt-dlp', '/opt/local/bin/yt-dlp'];
  for (const p of candidates) {
    try { if (fs.existsSync(p)) return p; } catch { /* ignore */ }
  }
  const which = process.platform === 'win32' ? 'where' : 'which';
  try {
    const res = spawnSync(which, ['yt-dlp'], { encoding: 'utf8' });
    if (res.status === 0) {
      const hit = res.stdout.split(/\r?\n/).map(s => s.trim()).filter(Boolean)[0];
      if (hit && fs.existsSync(hit)) return hit;
    }
  } catch { /* ignore */ }
  return null;
}

// Async — spawnSync blocks the Node event loop, which means IPC stalls and
// the renderer's window freezes for the duration of a `yt-dlp --version`
// call (1–3 s for the macOS PyInstaller bundle).
function probeVersion(binPath) {
  return new Promise((resolve) => {
    try {
      const child = spawn(binPath, ['--version'], { stdio: ['ignore', 'pipe', 'ignore'], timeout: 15000 });
      let out = '';
      child.stdout.on('data', d => { out += d.toString(); });
      child.on('error', () => resolve(''));
      child.on('close', code => resolve(code === 0 ? out.trim() : ''));
    } catch {
      resolve('');
    }
  });
}

// Which browser-impersonation families the binary can actually do. The macOS
// and Windows PyInstaller bundles ship curl_cffi (Chrome/Edge/Safari/Firefox
// targets); a Homebrew/system yt-dlp usually doesn't, in which case passing
// --impersonate aborts every download. The answer never changes for a given
// binary, so we cache it per path. resolveYtdlp warms the cache asynchronously
// at startup; launchProcess falls back to a one-time synchronous probe so a
// download fired during that warm-up window still gets the flag right (the Arc
// cookie export already runs synchronously on the same path).
const impersonateSupportCache = new Map(); // binPath → Set<family>

// Parse `yt-dlp --list-impersonate-targets` into a Set of lowercased families,
// e.g. {'chrome','edge','safari','firefox'}. Empty when none are available.
function parseImpersonateTargets(out) {
  const set = new Set();
  for (const line of (out || '').split('\n')) {
    if (/\(unavailable\)/i.test(line)) continue;   // listed but no backend
    const m = line.match(/^\s*([A-Za-z]+)[-\s]/);   // "Chrome-136 …" → chrome
    if (m) set.add(m[1].toLowerCase());
  }
  set.delete('client');                             // strip the table header
  return set;
}

// Async warm-up. Caches only on a clean exit so a transiently missing binary
// isn't pinned to an empty result.
function probeImpersonateTargets(binPath) {
  return new Promise((resolve) => {
    if (!binPath) return resolve(new Set());
    if (impersonateSupportCache.has(binPath)) return resolve(impersonateSupportCache.get(binPath));
    let done = false;
    const finish = (set, cache) => {
      if (done) return; done = true;
      if (cache) impersonateSupportCache.set(binPath, set);
      resolve(set);
    };
    try {
      const child = spawn(binPath, ['--list-impersonate-targets'],
        { stdio: ['ignore', 'pipe', 'ignore'], timeout: 15000 });
      let out = '';
      child.stdout.on('data', d => { out += d.toString(); });
      child.on('error', () => finish(new Set(), false));
      child.on('close', code => finish(parseImpersonateTargets(out), code === 0));
    } catch { finish(new Set(), false); }
  });
}

// Synchronous, cached counterpart used at spawn time when the async warm-up
// hasn't landed yet. Blocks once (~1–3 s for the PyInstaller bundle) per
// binary, then every later call is an instant cache hit.
function impersonateTargetsSync(binPath) {
  if (!binPath) return new Set();
  if (impersonateSupportCache.has(binPath)) return impersonateSupportCache.get(binPath);
  try {
    const res = spawnSync(binPath, ['--list-impersonate-targets'], { encoding: 'utf8' });
    if (!res.error && res.status === 0) {
      const set = parseImpersonateTargets(res.stdout || '');
      impersonateSupportCache.set(binPath, set);
      return set;
    }
  } catch { /* fall through to empty, uncached */ }
  return new Set();
}

// ────────────────────────────────────────────────── yt-dlp installer ──────
function pickAssetName() {
  if (process.platform === 'darwin') return 'yt-dlp_macos';
  if (process.platform === 'win32') return 'yt-dlp.exe';
  // linux
  if (process.arch === 'arm64') return 'yt-dlp_linux_aarch64';
  if (process.arch === 'arm') return 'yt-dlp_linux_armv7l';
  return 'yt-dlp_linux';
}

function httpsRequest(url, opts = {}) {
  return new Promise((resolve, reject) => {
    const headers = { 'User-Agent': 'Airfetch', ...(opts.headers || {}) };
    const req = https.get(url, { headers }, res => {
      // Follow redirects
      if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
        res.resume();
        httpsRequest(res.headers.location, opts).then(resolve, reject);
        return;
      }
      resolve(res);
    });
    req.on('error', reject);
  });
}

async function fetchJSON(url) {
  const res = await httpsRequest(url, { headers: { Accept: 'application/vnd.github+json' } });
  if (res.statusCode !== 200) throw new Error(`GitHub returned HTTP ${res.statusCode}`);
  const chunks = [];
  for await (const c of res) chunks.push(c);
  return JSON.parse(Buffer.concat(chunks).toString('utf8'));
}

async function downloadTo(url, dest, onProgress) {
  const res = await httpsRequest(url);
  if (res.statusCode !== 200) throw new Error(`Download failed: HTTP ${res.statusCode}`);
  const total = parseInt(res.headers['content-length'] || '0', 10);
  let written = 0;
  await fsp.mkdir(path.dirname(dest), { recursive: true });
  await new Promise((resolve, reject) => {
    const out = fs.createWriteStream(dest);
    res.on('data', chunk => {
      written += chunk.length;
      if (total > 0) onProgress?.(Math.min(1, written / total));
    });
    res.pipe(out);
    res.on('error', reject);
    out.on('error', reject);
    out.on('finish', resolve);
  });
}

async function installYtdlp(onProgress) {
  const release = await fetchJSON('https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest');
  const asset = (release.assets || []).find(a => a.name === pickAssetName());
  if (!asset) throw new Error(`Latest release has no asset named ${pickAssetName()}`);
  const tag = release.tag_name;

  const tmp = path.join(os.tmpdir(), `airfetch-ytdlp-${randomUUID()}`);
  await downloadTo(asset.browser_download_url, tmp, onProgress);

  await fsp.mkdir(BIN_DIR(), { recursive: true });
  const dest = BIN_PATH();
  try { await fsp.unlink(dest); } catch { /* ok */ }
  await fsp.rename(tmp, dest);
  if (process.platform !== 'win32') {
    await fsp.chmod(dest, 0o755);
    // Strip macOS quarantine so the binary runs without a Gatekeeper prompt.
    if (process.platform === 'darwin') {
      try { spawnSync('/usr/bin/xattr', ['-c', dest]); } catch { /* ignore */ }
    }
  }
  // A successful manual install supersedes any background-staged upgrade.
  try { await fsp.unlink(BIN_UPGRADE_PATH()); } catch { /* ok */ }
  return { path: dest, tag };
}

// yt-dlp uses calendar versioning ("YYYY.MM.DD" or "YYYY.MM.DD.PATCH"), so
// numeric-component compare works across formats.
function compareVersions(a, b) {
  const pa = String(a || '').split('.').map(n => parseInt(n, 10) || 0);
  const pb = String(b || '').split('.').map(n => parseInt(n, 10) || 0);
  const len = Math.max(pa.length, pb.length);
  for (let i = 0; i < len; i++) {
    const da = pa[i] || 0, db = pb[i] || 0;
    if (da !== db) return da < db ? -1 : 1;
  }
  return 0;
}

// ───────────────────────────────────────────────── app self-update ─────────
const APP_REPO = 'genericmilk/airfetch';
const APP_RELEASES_PAGE = `https://github.com/${APP_REPO}/releases/latest`;

// "v0.1.2" → "0.1.2"; everything else passes through. Strips the "v" prefix
// and any pre-release suffix so compareVersions can handle git tags vs the
// bare semver carried in package.json's "version".
function normalizeAppVersion(s) {
  return String(s || '').trim().replace(/^v/i, '').split('-')[0];
}

// Run on every launch (after a managed install exists). If a previous session
// staged a newer binary at BIN_UPGRADE_PATH, atomically replace BIN_PATH with
// it; otherwise discard a stale or older stage.
async function applyStagedUpgrade() {
  const staged = BIN_UPGRADE_PATH();
  if (!fs.existsSync(staged)) {
    log('info', 'yt-dlp updater: no staged upgrade waiting');
    return;
  }
  const dest = BIN_PATH();
  try {
    if (fs.existsSync(dest)) {
      const current = await probeVersion(dest);
      const next = await probeVersion(staged);
      if (next && current && compareVersions(next, current) <= 0) {
        log('info', `yt-dlp updater: discarding stale stage (staged=${next} ≤ current=${current})`);
        fs.unlinkSync(staged);
        return;
      }
      log('info', `yt-dlp updater: applying staged upgrade ${current || '?'} → ${next || '?'}`);
    } else {
      log('info', 'yt-dlp updater: applying staged binary (no live binary present)');
    }
    // Replace the live binary. rename() across the same directory is atomic
    // on POSIX; Windows can't replace an open file, but the staged-on-startup
    // ordering means nothing is using it yet.
    try { fs.unlinkSync(dest); } catch { /* ok */ }
    fs.renameSync(staged, dest);
    if (process.platform !== 'win32') {
      try { fs.chmodSync(dest, 0o755); } catch { /* ignore */ }
      if (process.platform === 'darwin') {
        try { spawnSync('/usr/bin/xattr', ['-c', dest]); } catch { /* ignore */ }
      }
    }
    log('info', `yt-dlp updater: swap complete → ${dest}`);
  } catch (err) {
    log('error', `yt-dlp updater: applyStagedUpgrade failed: ${err.message}`);
    try { fs.unlinkSync(staged); } catch { /* ignore */ }
  }
}

// Quietly download the latest release into BIN_UPGRADE_PATH if newer than the
// running binary. Never throws; failures are swallowed (no network, GH rate
// limit, etc.). The actual swap happens on the *next* launch via
// applyStagedUpgrade().
async function stageBackgroundUpgrade(currentVersion) {
  log('info', `yt-dlp updater: querying GitHub for latest release (current=${currentVersion || 'unknown'})`);
  const release = await fetchJSON('https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest');
  const tag = release.tag_name;
  if (!tag) {
    log('info', 'yt-dlp updater: GitHub returned no tag_name');
    return null;
  }
  if (currentVersion && compareVersions(tag, currentVersion) <= 0) {
    log('info', `yt-dlp updater: already up to date (current=${currentVersion}, latest=${tag})`);
    return null;
  }
  const asset = (release.assets || []).find(a => a.name === pickAssetName());
  if (!asset) {
    log('info', `yt-dlp updater: release ${tag} has no asset for ${pickAssetName()}`);
    return null;
  }

  log('info', `yt-dlp updater: downloading ${tag} (${asset.name}) for next-launch swap`);
  await fsp.mkdir(BIN_DIR(), { recursive: true });
  const tmp = path.join(os.tmpdir(), `airfetch-ytdlp-${randomUUID()}`);
  await downloadTo(asset.browser_download_url, tmp);
  const staged = BIN_UPGRADE_PATH();
  try { await fsp.unlink(staged); } catch { /* ok */ }
  await fsp.rename(tmp, staged);
  if (process.platform !== 'win32') {
    try { await fsp.chmod(staged, 0o755); } catch { /* ignore */ }
    if (process.platform === 'darwin') {
      try { spawnSync('/usr/bin/xattr', ['-c', staged]); } catch { /* ignore */ }
    }
  }
  log('info', `yt-dlp updater: staged ${tag} at ${staged}`);
  return tag;
}

// Check by opening the file: existsSync hides macOS privacy denials as a
// missing file. Never read or expose cookie contents in this status check.
async function safariCookieAccess(profile = '') {
  if (process.platform !== 'darwin') {
    return { status: 'unsupported', message: 'Safari cookies are available on macOS.' };
  }
  const custom = profile.trim();
  const candidates = custom
    ? [custom.replace(/^~(?=\/)/, os.homedir())]
    : [
      path.join(os.homedir(), 'Library/Cookies/Cookies.binarycookies'),
      path.join(os.homedir(), 'Library/Containers/com.apple.Safari/Data/Library/Cookies/Cookies.binarycookies'),
    ];
  let denied = false;
  for (let candidate of candidates) {
    let handle;
    try {
      // Accept previously saved directory selections as well as files.
      if ((await fsp.stat(candidate)).isDirectory()) candidate = path.join(candidate, 'Cookies.binarycookies');
      handle = await fsp.open(candidate, 'r');
      return { status: 'ready', path: candidate, message: 'Safari is connected.' };
    } catch (err) {
      if (err.code === 'EPERM' || err.code === 'EACCES') denied = true;
      else if (err.code !== 'ENOENT' && err.code !== 'ENOTDIR') {
        return { status: 'error', message: 'Safari cookies could not be opened. Choose another cookies file or browser.' };
      }
    } finally {
      if (handle) await handle.close();
    }
  }
  if (denied) {
    const host = app.isPackaged ? 'Airfetch' : 'Electron (the Airfetch development app)';
    return { status: 'denied', message: `Allow ${host} in System Settings → Privacy & Security → Full Disk Access, then quit and reopen Airfetch to use Safari sign-ins.` };
  }
  return { status: 'missing', message: custom
    ? 'Safari cookies were not found at this path. Choose a Cookies.binarycookies file or clear the path to use the default.'
    : 'No Safari cookies were found. Open Safari and sign in to the video site first.' };
}

// ─────────────────────────────────────────────────────── arc cookies ──────
// yt-dlp doesn't natively support Arc and treats `--cookies-from-browser arc:…`
// as Chrome. On macOS that means it queries the wrong Keychain entry
// ("Chrome Safe Storage" instead of "Arc Safe Storage"), the AES-CBC decrypt
// fails, and the request goes out logged-out — so we read Arc's jar
// ourselves and feed yt-dlp a Netscape cookies.txt via --cookies. Windows
// is different: Chromium stores its master key DPAPI-encrypted inside
// `Local State` next to the profile, with no per-app service-name lookup,
// so pointing yt-dlp at Arc's profile dir is enough. Linux has no Arc.
function ARC_USER_DATA() {
  if (process.platform === 'darwin') {
    return path.join(os.homedir(), 'Library/Application Support/Arc/User Data');
  }
  if (process.platform === 'win32') {
    // Arc on Windows ships as an MSIX package. The publisher hash
    // ("ttt1ap7aakyb4") comes from The Browser Company's signing cert and
    // is stable, but glob the Packages dir anyway in case it ever rolls.
    const local = process.env.LOCALAPPDATA || path.join(os.homedir(), 'AppData', 'Local');
    const packagesDir = path.join(local, 'Packages');
    try {
      for (const name of fs.readdirSync(packagesDir)) {
        if (/^TheBrowserCompany\.Arc_/.test(name)) {
          return path.join(packagesDir, name, 'LocalCache', 'Local', 'Arc', 'User Data');
        }
      }
    } catch { /* no Packages dir = Arc not installed */ }
    // Fall through to the canonical name so callers still get a useful
    // path to surface in error messages instead of null.
    return path.join(local, 'Packages', 'TheBrowserCompany.Arc_ttt1ap7aakyb4',
      'LocalCache', 'Local', 'Arc', 'User Data');
  }
  return null;
}
const ARC_KEYCHAIN_SERVICE = 'Arc Safe Storage';
function DIA_USER_DATA() {
  return process.platform === 'darwin'
    ? path.join(os.homedir(), 'Library/Application Support/Dia/User Data')
    : null;
}
const DIA_KEYCHAIN_SERVICE = 'Dia Safe Storage';
const PBKDF2_SALT = 'saltysalt';
const PBKDF2_ITER = 1003;
const AES_KEY_LEN = 16;
// Chromium uses an IV of 16 spaces for cookie encryption on macOS/Linux.
const CHROMIUM_IV = Buffer.alloc(16, 0x20);

// Picks the Arc profile directory to read cookies from. Honors a user-
// supplied profile name (or absolute path) and otherwise auto-selects the
// profile whose Cookies file was most recently written — that's the one the
// user most recently used. Arc's "Spaces" feature creates additional
// profiles ("Profile 1", "Profile 2", …) alongside the original "Default";
// without auto-detection we'd silently pull from an empty Default for
// anyone who's used Spaces.
function pickArcProfileDir(profileHint) {
  const base = ARC_USER_DATA();
  if (!base) return null;
  const trimmed = (profileHint || '').trim();
  if (trimmed) return path.isAbsolute(trimmed) ? trimmed : path.join(base, trimmed);
  let entries;
  try { entries = fs.readdirSync(base, { withFileTypes: true }); } catch { return null; }
  let best = null;
  let bestMtime = 0;
  for (const e of entries) {
    if (!e.isDirectory()) continue;
    if (e.name !== 'Default' && !/^Profile \d+$/.test(e.name)) continue;
    const cookiesPath = path.join(base, e.name, 'Cookies');
    let st;
    try { st = fs.statSync(cookiesPath); } catch { continue; }
    if (st.mtimeMs > bestMtime) { best = path.join(base, e.name); bestMtime = st.mtimeMs; }
  }
  return best;
}

function pickDiaProfileDir(profileHint) {
  const base = DIA_USER_DATA();
  if (!base) return null;
  const trimmed = (profileHint || '').trim();
  if (trimmed) return path.isAbsolute(trimmed) ? trimmed : path.join(base, trimmed);
  let entries;
  try { entries = fs.readdirSync(base, { withFileTypes: true }); } catch { return null; }
  let best = null;
  let bestMtime = 0;
  for (const e of entries) {
    if (!e.isDirectory()) continue;
    if (e.name !== 'Default' && !/^Profile \d+$/.test(e.name)) continue;
    const cookiesPath = path.join(base, e.name, 'Cookies');
    let st;
    try { st = fs.statSync(cookiesPath); } catch { continue; }
    if (st.mtimeMs > bestMtime) { best = path.join(base, e.name); bestMtime = st.mtimeMs; }
  }
  return best;
}

// Promise wrapper around spawn that collects stdout/stderr and mirrors the
// spawnSync result shape ({ status, stdout, stderr }). Unlike spawnSync it
// never blocks the event loop — essential on the cookie-export path, which
// feeds the download spawn and used to freeze every IPC frame (and the UI)
// for the ~300-500 ms the synchronous sqlite3 work took.
function spawnAsync(cmd, args) {
  return new Promise((resolve) => {
    let child;
    try { child = spawn(cmd, args, { stdio: ['ignore', 'pipe', 'pipe'] }); }
    catch (err) { return resolve({ status: -1, stdout: '', stderr: String(err && err.message || err) }); }
    const out = [], errb = [];
    child.stdout.on('data', d => out.push(d));
    child.stderr.on('data', d => errb.push(d));
    child.on('error', err => resolve({ status: -1, stdout: '', stderr: String(err && err.message || err) }));
    child.on('close', code => resolve({
      status: code,
      stdout: Buffer.concat(out).toString('utf8'),
      stderr: Buffer.concat(errb).toString('utf8'),
    }));
  });
}

async function getArcAesKey() {
  return getChromiumAesKey(ARC_KEYCHAIN_SERVICE, 'Arc');
}

async function getDiaAesKey() {
  return getChromiumAesKey(DIA_KEYCHAIN_SERVICE, 'Dia');
}

async function getChromiumAesKey(keychainService, browserName) {
  const res = await spawnAsync(
    '/usr/bin/security',
    ['find-generic-password', '-w', '-s', keychainService],
  );
  if (res.status !== 0 || !res.stdout) {
    throw new Error(`${browserName} Safe Storage password not found in macOS Keychain`);
  }
  const password = res.stdout.replace(/[\r\n]+$/, '');
  return require('node:crypto').pbkdf2Sync(
    password, PBKDF2_SALT, PBKDF2_ITER, AES_KEY_LEN, 'sha1',
  );
}

function decryptArcCookieValue(key, hex) {
  if (!hex) return '';
  const buf = Buffer.from(hex, 'hex');
  if (buf.length === 0) return '';
  const version = buf.slice(0, 3).toString('latin1');
  if (version !== 'v10' && version !== 'v11') return buf.toString('utf8');
  const ct = buf.slice(3);
  if (ct.length === 0 || ct.length % 16 !== 0) return null;
  const decipher = require('node:crypto').createDecipheriv('aes-128-cbc', key, CHROMIUM_IV);
  let pt;
  try { pt = Buffer.concat([decipher.update(ct), decipher.final()]); }
  catch { return null; }
  // Chromium 130+ on macOS prefixes the plaintext with a 32-byte SHA-256 of
  // (host || name) before the cookie value. There's no version marker for
  // it — Chromium just bumped the format under the same `v10`/`v11` prefix.
  // Detect by inspection: a binary head followed by a printable tail means
  // strip the head.
  if (pt.length > 32) {
    let headBinary = false;
    for (let i = 0; i < 32; i++) {
      const b = pt[i];
      if (b < 0x20 || b > 0x7e) { headBinary = true; break; }
    }
    if (headBinary) {
      let tailPrintable = true;
      for (let i = 32; i < pt.length; i++) {
        const b = pt[i];
        if (b < 0x09 || (b > 0x0d && b < 0x20) || b > 0x7e) { tailPrintable = false; break; }
      }
      if (tailPrintable) return pt.slice(32).toString('utf8');
    }
  }
  return pt.toString('utf8');
}

// Decrypts every cookie in the chosen Arc profile and writes a Netscape
// cookies.txt to the system tmpdir. Returns the absolute path. Caller owns
// cleanup via cleanupArcCookieFile().
async function exportArcCookies(profileHint) {
  const profileDir = pickArcProfileDir(profileHint);
  if (!profileDir) throw new Error('No Arc profile directory found');
  const cookiesDb = path.join(profileDir, 'Cookies');
  if (!fs.existsSync(cookiesDb)) throw new Error(`Arc cookies database missing: ${cookiesDb}`);
  const key = await getArcAesKey();

  // VACUUM INTO produces a consistent snapshot even when Arc has the live DB
  // open with WAL pages outstanding. A plain copy can miss recent writes.
  const tmpDb = path.join(os.tmpdir(), `airfetch-arc-${randomUUID()}.db`);
  const vac = await spawnAsync(
    '/usr/bin/sqlite3',
    [cookiesDb, `VACUUM INTO '${tmpDb.replace(/'/g, "''")}'`],
  );
  if (vac.status !== 0) {
    // Fallback: best-effort copy. Less correct but better than failing.
    try { fs.copyFileSync(cookiesDb, tmpDb); }
    catch (err) { throw new Error(`Cannot snapshot Arc cookies DB: ${vac.stderr || err.message}`); }
  }

  const sql = 'SELECT host_key, path, is_secure, expires_utc, name, hex(encrypted_value), is_httponly FROM cookies;';
  const sq = await spawnAsync(
    '/usr/bin/sqlite3', ['-separator', '\t', tmpDb, sql],
  );
  try { fs.unlinkSync(tmpDb); } catch { /* ok */ }
  if (sq.status !== 0) throw new Error(`sqlite3 read failed: ${sq.stderr || 'unknown'}`);

  const lines = ['# Netscape HTTP Cookie File', '# Generated by Airfetch', ''];
  let total = 0, ok = 0;
  for (const row of sq.stdout.split('\n')) {
    if (!row) continue;
    total++;
    const parts = row.split('\t');
    if (parts.length < 7) continue;
    const [host, ckPath, isSec, expires, name, hex, httponly] = parts;
    if (!host || !name) continue;
    const value = decryptArcCookieValue(key, hex);
    // null = decrypt failed; skip silently. Empty string is a legitimate
    // cookie value (e.g. session-clear) so we keep it.
    if (value === null) continue;
    if (/[\t\r\n]/.test(value)) continue;
    ok++;
    // Chromium stores expires_utc as microseconds since 1601-01-01;
    // Netscape wants seconds since 1970. 11644473600 = seconds between.
    const exp = expires === '0'
      ? '0'
      : Math.max(0, Math.floor(Number(expires) / 1_000_000 - 11644473600));
    const flag = host.startsWith('.') ? 'TRUE' : 'FALSE';
    const secure = isSec === '1' ? 'TRUE' : 'FALSE';
    const prefix = httponly === '1' ? '#HttpOnly_' : '';
    lines.push([prefix + host, flag, ckPath || '/', secure, exp, name, value].join('\t'));
  }
  log('info', `Arc cookies export: ${ok}/${total} from ${path.basename(profileDir)}`);
  const outPath = path.join(os.tmpdir(), `airfetch-arc-cookies-${randomUUID()}.txt`);
  fs.writeFileSync(outPath, lines.join('\n') + '\n', { mode: 0o600 });
  return outPath;
}

async function exportDiaCookies(profileHint) {
  const profileDir = pickDiaProfileDir(profileHint);
  if (!profileDir) throw new Error('No Dia profile directory found');
  const cookiesDb = path.join(profileDir, 'Cookies');
  if (!fs.existsSync(cookiesDb)) throw new Error(`Dia cookies database missing: ${cookiesDb}`);
  const key = await getDiaAesKey();
  const tmpDb = path.join(os.tmpdir(), `airfetch-dia-${randomUUID()}.db`);
  const vac = await spawnAsync('/usr/bin/sqlite3', [cookiesDb, `VACUUM INTO '${tmpDb.replace(/'/g, "''")}'`]);
  if (vac.status !== 0) {
    try { fs.copyFileSync(cookiesDb, tmpDb); }
    catch (err) { throw new Error(`Cannot snapshot Dia cookies DB: ${vac.stderr || err.message}`); }
  }
  const sql = 'SELECT host_key, path, is_secure, expires_utc, name, hex(encrypted_value), is_httponly FROM cookies;';
  const sq = await spawnAsync('/usr/bin/sqlite3', ['-separator', '\t', tmpDb, sql]);
  try { fs.unlinkSync(tmpDb); } catch { /* ok */ }
  if (sq.status !== 0) throw new Error(`sqlite3 read failed: ${sq.stderr || 'unknown'}`);

  const lines = ['# Netscape HTTP Cookie File', '# Generated by Airfetch', ''];
  let total = 0, ok = 0;
  for (const row of sq.stdout.split('\n')) {
    if (!row) continue;
    total++;
    const parts = row.split('\t');
    if (parts.length < 7) continue;
    const [host, ckPath, isSec, expires, name, hex, httponly] = parts;
    if (!host || !name) continue;
    const value = decryptArcCookieValue(key, hex);
    if (value === null || /[\t\r\n]/.test(value)) continue;
    ok++;
    const exp = expires === '0' ? '0' : Math.max(0, Math.floor(Number(expires) / 1_000_000 - 11644473600));
    const flag = host.startsWith('.') ? 'TRUE' : 'FALSE';
    const secure = isSec === '1' ? 'TRUE' : 'FALSE';
    const prefix = httponly === '1' ? '#HttpOnly_' : '';
    lines.push([prefix + host, flag, ckPath || '/', secure, exp, name, value].join('\t'));
  }
  log('info', `Dia cookies export: ${ok}/${total} from ${path.basename(profileDir)}`);
  const outPath = path.join(os.tmpdir(), `airfetch-dia-cookies-${randomUUID()}.txt`);
  fs.writeFileSync(outPath, lines.join('\n') + '\n', { mode: 0o600 });
  return outPath;
}

function cleanupArcCookieFile(p) {
  if (!p) return;
  try { fs.unlinkSync(p); } catch { /* ok */ }
}

// Cached Arc cookie export. The export itself is expensive — VACUUM INTO,
// 4k+ row read, AES-CBC decrypt per row, ~300-500 ms total — and runs
// synchronously on the main thread. Doing it once per spawn made batch
// downloads (e.g. queueing 100 URLs at once) freeze the UI for tens of
// seconds while jobs serialised through the cookie export.
//
// Reuse the same exported file as long as Arc's underlying cookie DB
// hasn't been touched. Invalidate by stat mtime so the next download
// after a fresh login picks up the new session jar.
let arcCookieCache = null; // { profileDir, mtime, path }
let arcCookieInFlight = null; // { key, promise } — coalesce concurrent exports

async function getArcCookiesFile(profileHint) {
  const profileDir = pickArcProfileDir(profileHint);
  if (!profileDir) throw new Error('No Arc profile directory found');
  const cookiesDb = path.join(profileDir, 'Cookies');
  let mtime;
  try { mtime = fs.statSync(cookiesDb).mtimeMs; }
  catch { throw new Error(`Arc cookies database missing: ${cookiesDb}`); }

  if (arcCookieCache
      && arcCookieCache.profileDir === profileDir
      && arcCookieCache.mtime === mtime
      && fs.existsSync(arcCookieCache.path)) {
    return arcCookieCache.path;
  }

  // Pasting a batch of URLs launches several jobs in the same tick; without
  // this guard each would start its own ~300-500 ms export of the identical
  // DB. Share a single in-flight export keyed by (profile, mtime).
  const key = `${profileDir}@${mtime}`;
  if (arcCookieInFlight && arcCookieInFlight.key === key) return arcCookieInFlight.promise;

  const promise = (async () => {
    const fresh = await exportArcCookies(profileHint);
    // Replace the prior cache only after the new export succeeds, so a thrown
    // error doesn't leave us with no cookies at all. yt-dlp reads the file at
    // process start, so deleting the old one here doesn't disturb downloads
    // already in flight.
    if (arcCookieCache) cleanupArcCookieFile(arcCookieCache.path);
    arcCookieCache = { profileDir, mtime, path: fresh };
    return fresh;
  })();
  arcCookieInFlight = { key, promise };
  try { return await promise; }
  finally { if (arcCookieInFlight && arcCookieInFlight.key === key) arcCookieInFlight = null; }
}

function invalidateArcCookieCache() {
  if (arcCookieCache) cleanupArcCookieFile(arcCookieCache.path);
  arcCookieCache = null;
}

// Sweep stale Arc-cookie temp files left behind by prior crashes. Runs once
// at startup so /tmp doesn't accumulate decrypted cookie jars across runs.
function cleanupOrphanedArcCookieFiles() {
  let entries;
  try { entries = fs.readdirSync(os.tmpdir()); } catch { return; }
  for (const name of entries) {
    if (!/^airfetch-(arc|dia)-(cookies-.*\.txt|.*\.db)$/.test(name)) continue;
    try { fs.unlinkSync(path.join(os.tmpdir(), name)); } catch { /* ok */ }
  }
}

// ────────────────────────────────────────────────────────────── projects ────
// Sanitize a project name for display and for use as a folder name.
function sanitizeProjectName(name) {
  return (name || '').trim().replace(/[\\/]/g, '').slice(0, 60);
}

// Normalize stored projects after loading prefs: fill missing fields, drop
// malformed entries, and guarantee at least one project exists.
function normalizeProjects(rawProjects, fallbackDir) {
  const list = [];
  for (const p of (Array.isArray(rawProjects) ? rawProjects : [])) {
    if (!p || typeof p !== 'object') continue;
    list.push({
      id: p.id || randomUUID(),
      name: sanitizeProjectName(p.name) || 'Untitled',
      outputDirectory: p.outputDirectory || fallbackDir,
      history: Array.isArray(p.history) ? p.history : [],
    });
  }
  if (list.length === 0) {
    list.push({ id: randomUUID(), name: 'Default', outputDirectory: fallbackDir, history: [] });
  }
  return list;
}

// ──────────────────────────────────────────────────── download manager ────
class Manager {
  constructor() {
    const rawPrefs = loadJSON(PREFS_PATH(), {});
    this.prefs = { ...DEFAULT_PREFS(), ...rawPrefs };
    // Merge stored defaults over current defaults so new option keys pick up
    // sensible values when upgrading.
    this.prefs.defaults = { ...DEFAULT_OPTIONS(), ...((rawPrefs.defaults) || {}) };
    // One-time migration from the pre-projects layout: the single global
    // history file and defaults.outputDirectory fold into a "Default" project.
    if (!Array.isArray(rawPrefs.projects) || rawPrefs.projects.length === 0) {
      const legacyHistory = loadJSON(LEGACY_HISTORY_PATH(), []);
      this.prefs.projects = [{
        id: randomUUID(),
        name: 'Default',
        outputDirectory: (rawPrefs.defaults && rawPrefs.defaults.outputDirectory) || this.prefs.defaults.outputDirectory,
        history: Array.isArray(legacyHistory) ? legacyHistory : [],
      }];
      this.prefs.activeProjectId = this.prefs.projects[0].id;
      try { fs.unlinkSync(LEGACY_HISTORY_PATH()); } catch { /* already gone */ }
      this.savePrefs();
    } else {
      this.prefs.projects = normalizeProjects(rawPrefs.projects, this.prefs.defaults.outputDirectory);
      if (!this.prefs.projects.some(p => p.id === this.prefs.activeProjectId)) {
        this.prefs.activeProjectId = this.prefs.projects[0].id;
      }
      // Persist the normalized shape (filled ids, repaired active id) so a
      // malformed prefs.json heals on first launch instead of every launch.
      if (JSON.stringify(this.prefs.projects) !== JSON.stringify(rawPrefs.projects) ||
          this.prefs.activeProjectId !== rawPrefs.activeProjectId) {
        this.savePrefs();
      }
    }
    // The download folder now lives on the project; drop the legacy global.
    delete this.prefs.defaults.outputDirectory;
    this.jobs = [];
    // Monotonic ordering stamp. Bumped on job creation and on every real
    // status change so the renderer can float the most-recently-changed job
    // to the top of the list (see setStatus / activeJobs sort).
    this.jobSeq = 0;
    this.runs = new Map();  // jobId → { child, lastStderr }
    // Probing yt-dlp synchronously here would block the window from painting
    // — `yt-dlp_macos --version` is a PyInstaller bundle that costs 1–3 s to
    // launch. Resolved lazily after the renderer is up via resolveYtdlp().
    this.ytdlpPath = null;
    this.ytdlpVersion = '';
    // Impersonation families the active binary supports (see
    // probeImpersonateTargets). Empty until resolveYtdlp() probes it.
    this.ytdlpImpersonate = new Set();
    this.launchError = null;
    this.upgradeState = { status: 'idle', progress: 0, output: '', lastTag: '' };
    // App-self-update state, driven by electron-updater events.
    // status: idle|checking|up-to-date|available|downloading|downloaded|error.
    this.appUpdate = {
      status: 'idle',
      currentVersion: app.getVersion(),
      latestVersion: '',
      releaseUrl: APP_RELEASES_PAGE,
      releaseNotes: '',
      publishedAt: '',
      error: '',
      checkedAt: '',
      dismissed: false,
      progress: { percent: 0, transferred: 0, total: 0, bytesPerSecond: 0 },
    };
    this.appUpdateNotifiedFor = '';
    this.appUpdateTimer = null;
    this.appUpdaterWired = false;
    this.win = null;
    this.ensureOutputDir();
  }

  attach(win) { this.win = win; }

  async resolveYtdlp() {
    this.ytdlpPath = locateYtdlp();
    // Downloads can start as soon as the executable is found. Optional
    // version/impersonation probes must not keep the paste button disabled.
    this.broadcast();
    if (!this.ytdlpPath) {
      this.ytdlpVersion = '';
      this.ytdlpImpersonate = new Set();
      return;
    }
    // Probe in parallel — both spawn the slow PyInstaller bundle — and warm the
    // impersonation cache so the download path normally hits it synchronously.
    const [version, impersonate] = await Promise.all([
      probeVersion(this.ytdlpPath),
      probeImpersonateTargets(this.ytdlpPath),
    ]);
    this.ytdlpVersion = version;
    this.ytdlpImpersonate = impersonate;
    log('info', `yt-dlp impersonate targets: ${[...impersonate].join(',') || 'none'} (bin=${this.ytdlpPath})`);
  }

  ensureOutputDir() {
    for (const p of this.prefs.projects || []) {
      if (p.outputDirectory) { try { fs.mkdirSync(p.outputDirectory, { recursive: true }); } catch { /* ignore */ } }
    }
  }

  // Pre-export Arc's cookie jar in the background so the first download spawns
  // instantly instead of paying the one-time ~300-500 ms export on the paste
  // path. Safe to call repeatedly — getArcCookiesFile is cache- and mtime-aware
  // and coalesces concurrent calls. No-op unless Arc is the chosen browser.
  warmArcCookies() {
    if (this.prefs.cookiesBrowser !== 'arc' || process.platform !== 'darwin') return;
    getArcCookiesFile(this.prefs.cookiesProfile)
      .then(() => log('info', 'Arc cookies pre-warmed'))
      .catch(err => log('info', `Arc cookie warm skipped: ${err.message}`));
  }

  snapshot() {
    // Only the active project's jobs/history cross the bridge — other
    // projects' downloads keep running, but their rows aren't visible.
    const active = this.activeProject();
    const activeId = active ? active.id : null;
    const liveCounts = new Map();
    for (const j of this.jobs) {
      if (!isTerminal(j.status)) liveCounts.set(j.projectId, (liveCounts.get(j.projectId) || 0) + 1);
    }
    // prefs.projects would duplicate every history on each tick — the
    // top-level projects array carries the lightweight metadata instead.
    const prefsRest = { ...this.prefs };
    delete prefsRest.projects;
    return {
      jobs: this.jobs.filter(j => j.projectId === activeId),
      history: active ? (active.history || []) : [],
      projects: (this.prefs.projects || []).map(p => ({
        id: p.id,
        name: p.name,
        outputDirectory: p.outputDirectory,
        jobCount: liveCounts.get(p.id) || 0,
        historyCount: (p.history || []).length,
      })),
      activeProjectId: activeId,
      prefs: prefsRest,
      ytdlpPath: this.ytdlpPath,
      ytdlpVersion: this.ytdlpVersion,
      // Mirrors Swift's YTDLPInstaller.isInstalled — true only when our own
      // managed copy is on disk. Onboarding gates the auto-install on this
      // so a Homebrew yt-dlp doesn't short-circuit the first-launch install.
      ytdlpManagedInstalled: fs.existsSync(BIN_PATH()),
      launchError: this.launchError,
      upgradeState: this.upgradeState,
      appUpdate: this.appUpdate,
      platform: process.platform,
      browsers: BROWSERS,
    };
  }

  // Coalesce bursts of state changes into ~20 IPC frames per second.
  // Progress ticks fire 5-10 Hz per job and stderr/stdout lines arrive in
  // bunches, so an unthrottled broadcast costs the renderer one full
  // structured-clone of (jobs + history + prefs + ...) for every parsed
  // line. Leading-edge fires immediately so the first event in a quiet
  // window (job started, finished, status flip) lands instantly; trailing
  // edge guarantees the final state of a burst always makes it through.
  broadcast() {
    if (!this.win || this.win.isDestroyed()) return;
    const now = Date.now();
    const elapsed = now - (this._lastBroadcast || 0);
    const MIN_INTERVAL = 50;
    if (elapsed >= MIN_INTERVAL) {
      this._lastBroadcast = now;
      if (this._broadcastTimer) {
        clearTimeout(this._broadcastTimer);
        this._broadcastTimer = null;
      }
      this.win.webContents.send('state', this.snapshot());
      return;
    }
    if (this._broadcastTimer) return;
    this._broadcastTimer = setTimeout(() => {
      this._broadcastTimer = null;
      this._lastBroadcast = Date.now();
      if (this.win && !this.win.isDestroyed()) {
        this.win.webContents.send('state', this.snapshot());
      }
    }, MIN_INTERVAL - elapsed);
  }

  savePrefs() { saveJSON(PREFS_PATH(), this.prefs); }

  updatePrefs(patch) {
    this.prefs = { ...this.prefs, ...patch };
    if (patch.defaults) {
      this.prefs.defaults = { ...this.prefs.defaults, ...patch.defaults };
      // outputDirectory moved to the project — a stale renderer must not
      // resurrect the global key.
      delete this.prefs.defaults.outputDirectory;
    }
    this.savePrefs();
    this.ensureOutputDir();
    // If the cap was raised, drain the queue into the new slots immediately.
    if ('maxConcurrentDownloads' in patch) this.dispatchQueue();
    // Re-warm the Arc cookie cache when the browser/profile selection changes
    // so the next download still spawns without the export delay.
    if ('cookiesBrowser' in patch || 'cookiesProfile' in patch) this.warmArcCookies();
    this.broadcast();
  }

  // ── projects ──────────────────────────────────────────────────────────
  // Each project owns a download folder and its own history list. Jobs are
  // tagged with projectId at start() and keep downloading after a switch;
  // snapshot() only exposes the active project's slice to the renderer.
  activeProject() {
    const list = this.prefs.projects || [];
    return list.find(p => p.id === this.prefs.activeProjectId) || list[0] || null;
  }

  switchProject(id) {
    if (!(this.prefs.projects || []).some(p => p.id === id)) return false;
    this.prefs.activeProjectId = id;
    this.savePrefs();
    this.broadcast();
    return true;
  }

  createProject(name) {
    const clean = sanitizeProjectName(name) || 'Untitled';
    const project = {
      id: randomUUID(),
      name: clean,
      outputDirectory: path.join(defaultDownloadRoot(), clean),
      history: [],
    };
    this.prefs.projects.push(project);
    this.prefs.activeProjectId = project.id;
    this.savePrefs();
    this.ensureOutputDir();
    this.broadcast();
    return project.id;
  }

  renameProject(id, name) {
    const p = (this.prefs.projects || []).find(x => x.id === id);
    const clean = sanitizeProjectName(name);
    if (!p || !clean) return false;
    p.name = clean;
    this.savePrefs();
    this.broadcast();
    return true;
  }

  deleteProject(id) {
    const list = this.prefs.projects || [];
    if (list.length <= 1) return false;
    // A project with live downloads can't go — its jobs would be orphaned
    // from every list. Finished jobs for the deleted project are dropped too
    // (only active-project terminal jobs are visible), and its history goes
    // with the project.
    if (this.jobs.some(j => j.projectId === id && !isTerminal(j.status))) return false;
    this.jobs = this.jobs.filter(j => j.projectId !== id);
    this.prefs.projects = list.filter(p => p.id !== id);
    if (this.prefs.activeProjectId === id) this.prefs.activeProjectId = this.prefs.projects[0].id;
    this.savePrefs();
    this.broadcast();
    return true;
  }

  setProjectFolder(id, dir) {
    const p = (this.prefs.projects || []).find(x => x.id === id);
    if (!p || !dir) return false;
    p.outputDirectory = dir;
    this.savePrefs();
    this.ensureOutputDir();
    this.broadcast();
    return true;
  }

  setLaunchError(err) {
    this.launchError = err;
    this.broadcast();
  }

  // Update a job's status and, when it actually changes, stamp it with a
  // fresh sequence number so the renderer floats it to the top of the list.
  // No-op on same-status writes (e.g. the AFPROG progress stream re-asserts
  // 'running' on every tick) so steady downloads don't churn the order.
  setStatus(job, status) {
    if (job.status === status) return;
    job.status = status;
    job._seq = ++this.jobSeq;
  }

  // ── jobs ────────────────────────────────────────────────────────────────
  // Active downloads — anything with a live yt-dlp child process. Drives the
  // concurrency cap. Playlist jobs count once even though they download
  // many videos, since they're a single child process.
  runningCount() {
    return this.jobs.filter(j => j.status === 'running' || j.status === 'merging').length;
  }

  concurrencyLimit() {
    const n = this.prefs.maxConcurrentDownloads;
    return Number.isFinite(n) && n > 0 ? n : 4;
  }

  // Promote queued jobs into running ones until either the cap is hit or the
  // queue drains. FIFO order — `this.jobs.unshift()` puts new jobs at the
  // head, so the oldest queued job sits at the tail.
  dispatchQueue() {
    let slots = this.concurrencyLimit() - this.runningCount();
    if (slots <= 0) return;
    for (let i = this.jobs.length - 1; i >= 0 && slots > 0; i--) {
      const j = this.jobs[i];
      if (j.status !== 'queued') continue;
      this.setStatus(j, 'running');
      j.lastLog = '';
      this.launchProcess(j, j.options).catch(err => log('error', `launch failed: ${err.message}`));
      slots--;
    }
  }

  start(url, overrideOptions) {
    const cleaned = (url || '').trim();
    if (!cleaned) return null;
    if (!this.ytdlpPath) {
      this.setLaunchError('Downloader Engine is not installed. Install it from the toolbar.');
      return null;
    }
    const active = this.activeProject();
    const opts = {
      ...this.prefs.defaults,
      ...(overrideOptions || {}),
      // The download folder belongs to the project the download starts in.
      outputDirectory: active ? active.outputDirectory : undefined,
      cookiesFromBrowser: this.prefs.cookiesBrowser,
      cookiesBrowserProfile: this.prefs.cookiesProfile,
    };
    // Decide before constructing the job so we don't spawn-then-kill if the
    // cap is full. Queued jobs render with their normal row but show
    // "Queued" in the subline until a slot opens.
    const willQueue = this.runningCount() >= this.concurrencyLimit();
    const job = {
      id: randomUUID(),
      projectId: active ? active.id : null,
      url: cleaned,
      options: opts,
      status: willQueue ? 'queued' : 'running',
      // Ordering stamp — see Manager.setStatus / the activeJobs sort. New
      // jobs get the highest seq so a fresh paste lands at the top.
      _seq: ++this.jobSeq,
      percent: 0,
      eta: '—',
      speed: '—',
      downloaded: '—',
      total: '—',
      title: defaultTitle(cleaned),
      videoID: '',
      uploader: '',
      thumbnailURL: null,
      filePath: null,
      startedAt: new Date().toISOString(),
      finishedAt: null,
      lastLog: willQueue ? 'Queued' : '',
      logLines: [],
      errorMessage: null,
      // Playlist mode: yt-dlp emits one [AFMETA]/[AFPROG]/[AFFILE] cycle per
      // entry. We record each completed entry so the row can show "N of M"
      // and each finished video lands as its own history item.
      isPlaylist: false,
      playlistIndex: 0,
      playlistCount: 0,
      completedEntries: [],
    };
    this.jobs.unshift(job);
    // Fire-and-forget: launchProcess is async (cookie export, impersonate
    // probe) but the job is already marked 'running' and broadcast below, so
    // the UI updates instantly while the child spawns on the next tick.
    if (!willQueue) this.launchProcess(job, opts).catch(err => log('error', `launch failed: ${err.message}`));
    this.broadcast();
    return job.id;
  }

  async launchProcess(job, opts) {
    if (opts.cookiesFromBrowser === 'safari') {
      const access = await safariCookieAccess(opts.cookiesBrowserProfile);
      if (job.status !== 'running' || !this.jobs.includes(job)) return;
      opts._skipBrowserCookies = access.status !== 'ready';
      if (access.path) opts.cookiesBrowserProfile = access.path;
      if (opts._skipBrowserCookies) {
        this.setLaunchError(`${access.message} Public videos can still download.`);
      }
    }
    // Resolve Arc cookies via the module-level cache. The export runs fully
    // async now (see getArcCookiesFile), so neither the export nor the await
    // blocks the main thread — pasting a batch of URLs no longer freezes the
    // UI. The cache is warmed at startup and on pref changes, so the common
    // case resolves on the first tick; the cache invalidates when Arc's cookie
    // DB mtime changes, so resumes and post-login refreshes see fresh cookies.
    if (opts.cookiesFromBrowser === 'arc' && process.platform === 'darwin') {
      try {
        opts._arcCookiesFile = await getArcCookiesFile(opts.cookiesBrowserProfile);
      } catch (err) {
        opts._arcCookiesFile = null;
        log('error', `Arc cookies export failed: ${err.message}`);
        job.lastLog = `Arc cookies unavailable: ${err.message}`;
        this.broadcast();
      }
    }
    if (opts.cookiesFromBrowser === 'dia' && process.platform === 'darwin') {
      try {
        if (opts._diaCookiesFile) cleanupArcCookieFile(opts._diaCookiesFile);
        opts._diaCookiesFile = await exportDiaCookies(opts.cookiesBrowserProfile);
      } catch (err) {
        opts._diaCookiesFile = null;
        log('error', `Dia cookies export failed: ${err.message}`);
        job.lastLog = `Dia cookies unavailable: ${err.message}`;
        this.broadcast();
      }
    }
    // The awaits above (and below) yield to the event loop, so the job may
    // have been cancelled or paused before its child ever spawned. Bail rather
    // than spawn an orphan yt-dlp that cancel()/pause() can't see.
    if (job.status !== 'running' || !this.jobs.includes(job)) return;
    // Match the impersonation target to the chosen browser, but only when this
    // binary actually bundles curl_cffi for it — otherwise yt-dlp aborts. The
    // async probe is cache-backed (warmed by resolveYtdlp), so it normally
    // resolves on the first tick without spawning anything.
    const impSupport = await probeImpersonateTargets(this.ytdlpPath);
    if (job.status !== 'running' || !this.jobs.includes(job)) return;
    opts._impersonate = chooseImpersonate(opts, impSupport);
    const args = ['--color', 'never', ...buildArguments(opts, [job.url])];
    log('info', `spawn job=${job.id.slice(0, 8)} args=${args.length} impersonate=${opts._impersonate || 'off'} support=[${[...impSupport].join(',')}]`);
    const env = { ...process.env };
    if (process.platform !== 'win32') {
      const extra = ['/opt/homebrew/bin', '/usr/local/bin'];
      env.PATH = [...extra, ...(env.PATH || '').split(':').filter(Boolean)].join(':');
    }
    // yt-dlp is a PyInstaller bundle; under a pipe (not a TTY) Python
    // block-buffers stdout, so the early "[youtube] Extracting URL /
    // Downloading webpage" lines don't surface until a buffer fills — the row
    // sits on a static "Preparing…" while the CLI (a TTY) shows them live.
    // Force unbuffered I/O so that pre-download activity streams immediately.
    env.PYTHONUNBUFFERED = '1';
    const child = spawn(this.ytdlpPath, args, { env });
    this.runs.set(job.id, { child, lastStderr: '' });

    bufferLines(child.stdout, line => this.onStdout(job.id, line));
    bufferLines(child.stderr, line => this.onStderr(job.id, line));
    child.on('error', err => this.onStderr(job.id, `spawn error: ${err.message}`));
    child.on('close', code => this.onExit(job.id, code ?? -1));
  }

  cancel(jobId) {
    const job = this.jobs.find(j => j.id === jobId);
    // Cancelling a queued job doesn't free a slot (it never had one) — just
    // drop it. No child to kill, no dispatchQueue needed.
    if (job && job.status === 'queued') {
      job.status = 'cancelled';
      job.finishedAt = new Date().toISOString();
      job.errorMessage = 'Cancelled by user';
      this.moveToHistory(jobId);
      this.broadcast();
      return;
    }
    const run = this.runs.get(jobId);
    if (run && run.child && !run.child.killed) {
      try { run.child.kill(); } catch { /* ignore */ }
      setTimeout(() => {
        const r = this.runs.get(jobId);
        if (r && r.child && !r.child.killed) {
          try { r.child.kill('SIGKILL'); } catch { /* ignore */ }
        }
      }, 3000);
    }
    if (job) {
      if (job.options._diaCookiesFile) {
        cleanupArcCookieFile(job.options._diaCookiesFile);
        job.options._diaCookiesFile = null;
      }
      job.status = 'cancelled';
      job.finishedAt = new Date().toISOString();
      job.errorMessage = 'Cancelled by user';
      this.moveToHistory(jobId);
    }
    // Cancelling a running job frees a slot; promote a queued job into it.
    this.dispatchQueue();
    this.broadcast();
  }

  pause(jobId) {
    const job = this.jobs.find(j => j.id === jobId);
    if (!job || job.status === 'paused' || job.status === 'queued' || isTerminal(job.status)) return;
    // Flip status before killing so onExit doesn't mark the job failed.
    this.setStatus(job, 'paused');
    job.eta = '—';
    job.speed = '—';
    const run = this.runs.get(jobId);
    if (run && run.child && !run.child.killed) {
      try { run.child.kill(); } catch { /* ignore */ }
      setTimeout(() => {
        const r = this.runs.get(jobId);
        if (r && r.child && !r.child.killed) {
          try { r.child.kill('SIGKILL'); } catch { /* ignore */ }
        }
      }, 3000);
    }
    log('info', `job=${jobId.slice(0, 8)} paused at ${job.percent}%`);
    // Pause frees a slot — let the next queued job kick off.
    this.dispatchQueue();
    this.broadcast();
  }

  resume(jobId) {
    const job = this.jobs.find(j => j.id === jobId);
    if (!job || job.status !== 'paused') return;
    if (!this.ytdlpPath) {
      this.setLaunchError('Downloader Engine is not installed. Install it from the toolbar.');
      return;
    }
    job.errorMessage = null;
    job.finishedAt = null;
    if (this.runningCount() >= this.concurrencyLimit()) {
      // No free slot — re-queue and let the dispatcher pick it up when
      // another job exits. Otherwise we'd exceed the cap on resume.
      this.setStatus(job, 'queued');
      job.eta = '—';
      job.speed = '—';
      job.lastLog = 'Queued';
      log('info', `job=${jobId.slice(0, 8)} resume queued (cap reached)`);
    } else {
      this.setStatus(job, 'running');
      log('info', `job=${jobId.slice(0, 8)} resuming from ${job.percent}%`);
      this.launchProcess(job, job.options).catch(err => log('error', `launch failed: ${err.message}`));
    }
    this.broadcast();
  }

  retry(historyId) {
    const active = this.activeProject();
    if (!active) return;
    const item = (active.history || []).find(h => h.id === historyId);
    if (!item) return;
    active.history = active.history.filter(h => h.id !== historyId);
    this.savePrefs();
    this.start(item.url);
  }

  removeHistory(id) {
    const active = this.activeProject();
    if (!active) return;
    active.history = (active.history || []).filter(h => h.id !== id);
    this.savePrefs();
    this.broadcast();
  }

  clearHistory() {
    const active = this.activeProject();
    if (!active) return;
    active.history = [];
    this.savePrefs();
    this.broadcast();
  }

  clearFinishedJobs() {
    const active = this.activeProject();
    const activeId = active ? active.id : null;
    this.jobs = this.jobs.filter(j => !isTerminal(j.status) || j.projectId !== activeId);
    this.broadcast();
  }

  moveToHistory(jobId) {
    const idx = this.jobs.findIndex(j => j.id === jobId);
    if (idx < 0) return;
    const job = this.jobs[idx];
    if (!isTerminal(job.status)) return;
    this.jobs.splice(idx, 1);
    // File into the project the job started in — it may not be the active
    // one if the user switched while the download was running.
    const owner = (this.prefs.projects || []).find(p => p.id === job.projectId) || this.activeProject();
    if (!owner) return;
    // The current entry (which hasn't been archived yet) becomes the final
    // history item. For non-playlist jobs this is just the single download;
    // for playlists, archivePlaylistEntry has already filed the earlier
    // entries — this one rounds out the set.
    if (job.filePath || !job.isPlaylist || job.completedEntries.length === 0) {
      const item = historyItemFrom(job);
      owner.history = (owner.history || []).filter(h => h.id !== item.id);
      owner.history.unshift(item);
    }
    this.savePrefs();
  }

  onStdout(jobId, raw) {
    const line = raw.trim();
    if (!line) return;
    const job = this.jobs.find(j => j.id === jobId);
    if (!job) return;

    if (line.startsWith('[AFPROG]')) {
      const p = line.slice('[AFPROG]'.length).split('\x1f');
      if (p.length >= 8) {
        job.percent = parsePercent(p[1]);
        job.eta = p[2] || '—';
        job.speed = p[3] || '—';
        job.downloaded = p[4];
        job.total = p[5];
        if (p[7] && p[7] !== 'NA') job.title = p[7];
        if (p[0] === 'finished') this.setStatus(job, 'merging');
        else if (p[0] === 'error') this.setStatus(job, 'failed');
        else this.setStatus(job, 'running');
      }
    } else if (line.startsWith('[AFMETA]')) {
      const p = line.slice('[AFMETA]'.length).split('\x1f');
      if (p.length >= 6) {
        const id = (p[0] && p[0] !== 'NA') ? p[0] : '';
        // A new id while we already have one means yt-dlp moved on to the
        // next playlist entry — snapshot the prior entry into history so
        // each video shows up as its own row.
        if (id && job.videoID && id !== job.videoID && job.filePath) {
          this.archivePlaylistEntry(job);
        }
        if (p[1] && p[1] !== 'NA') job.title = p[1];
        if (p[3] && p[3] !== 'NA') job.uploader = p[3];
        if (id) job.videoID = id;
        if (p[4] && p[4] !== 'NA') job.thumbnailURL = p[4];
        const idx = parseInt(p[6], 10);
        const total = parseInt(p[7], 10);
        if (Number.isFinite(idx) && idx >= 1) {
          job.isPlaylist = true;
          job.playlistIndex = idx;
          if (Number.isFinite(total) && total > 0) job.playlistCount = total;
        }
        // Reset per-entry progress so the row doesn't briefly show the
        // previous video's completed state while the next one is still
        // being resolved.
        job.percent = 0;
        job.filePath = null;
      }
    } else if (line.startsWith('[AFFILE]')) {
      const rest = line.slice('[AFFILE]'.length);
      const sep = rest.indexOf('\x1f');
      const filePath = sep >= 0 ? rest.slice(sep + 1).trim() : rest.trim();
      if (filePath) job.filePath = filePath;
    } else {
      job.lastLog = line;
      appendLogLine(job, line);
    }
    this.broadcast();
  }

  // Capture a finished playlist entry as a history item *before* yt-dlp
  // overwrites the job fields with the next entry's metadata.
  archivePlaylistEntry(job) {
    const entry = {
      id: randomUUID(),
      url: job.url,
      title: job.title,
      uploader: job.uploader,
      videoID: job.videoID,
      thumbnailURL: job.thumbnailURL,
      filePath: job.filePath,
      completedAt: new Date().toISOString(),
      mode: job.options.mode,
      status: 'finished',
      errorMessage: null,
      fileSizeBytes: filePathSize(job.filePath),
    };
    job.completedEntries.push(entry);
    const owner = (this.prefs.projects || []).find(p => p.id === job.projectId) || this.activeProject();
    if (owner) {
      owner.history = (owner.history || []).filter(h => h.id !== entry.id);
      owner.history.unshift(entry);
    }
    this.savePrefs();
    this.notifyJobFinished(entry);
  }

  onStderr(jobId, raw) {
    const line = raw.trim();
    if (!line) return;
    const run = this.runs.get(jobId);
    if (run) {
      if (run.lastStderr === line) return;
      run.lastStderr = line;
    }
    const job = this.jobs.find(j => j.id === jobId);
    if (!job) return;
    log('info', `job=${jobId.slice(0, 8)} stderr ${line}`);
    appendLogLine(job, line);
    // yt-dlp emits a steady stream of non-fatal cookie/extractor warnings
    // even on perfectly successful downloads (e.g. "failed to decrypt
    // cookie (AES-CBC)" when a browser jar contains entries we can't
    // read). They aren't actionable for the user and shouldn't bleed
    // into the row subline or the error banner.
    if (isBenignYtDlpNoise(line)) {
      this.broadcast();
      return;
    }
    const clean = sanitizeEngineMessage(line);
    if (!clean) {
      this.broadcast();
      return;
    }
    job.lastLog = clean;
    if (clean.toLowerCase().includes('error') && !job.errorMessage) {
      job.errorMessage = clean;
    }
    this.broadcast();
  }

  onExit(jobId, code) {
    const job = this.jobs.find(j => j.id === jobId);
    this.runs.delete(jobId);
    if (!job) return;
    // A pause kills the child to free the network/disk; the job is not
    // finished and must stay in the active list so the user can resume.
    if (job.status === 'paused') {
      log('info', `job=${jobId.slice(0, 8)} exit=${code} (paused)`);
      this.broadcast();
      return;
    }
    if (job.options._diaCookiesFile) {
      cleanupArcCookieFile(job.options._diaCookiesFile);
      job.options._diaCookiesFile = null;
    }
    job.finishedAt = new Date().toISOString();
    if (code === 0) {
      job.status = 'finished';
      job.percent = 100;
    } else if (job.status !== 'cancelled') {
      // A non-zero exit from a postprocessor (embed thumbnail, embed
      // metadata, sponsor block, …) often leaves the actual video on
      // disk — yt-dlp printed the after-move filepath before bailing,
      // or the downloaded file is still sitting in the output dir.
      // In that case we don't want the row to read as "failed" when
      // the user already has a working file.
      const recovered = recoverFinishedFile(job);
      if (recovered) {
        job.filePath = recovered;
        job.status = 'finished';
        job.percent = 100;
        if (!job.lastLog) job.lastLog = 'Finished with postprocessing warning';
        job.errorMessage = null;
      } else {
        job.status = 'failed';
        if (!job.errorMessage) job.errorMessage = `Downloader Engine exited with code ${code}`;
      }
    }
    log('info', `job=${jobId.slice(0, 8)} exit=${code} status=${job.status}`);
    // Skip when the playlist path already fired per-entry notifications;
    // those handle the success cases. The container exit only matters
    // here for failure notifications.
    const playlistAlreadyNotified = job.isPlaylist && job.completedEntries.length > 0 && job.status === 'finished';
    if (!playlistAlreadyNotified) this.notifyJobFinished(job);
    this.moveToHistory(jobId);
    // A slot just freed up — start the next queued job (if any).
    this.dispatchQueue();
    this.broadcast();
  }

  notifyJobFinished(job) {
    if (!this.prefs.notifyOnComplete) return;
    if (!Notification.isSupported()) return;
    const isFailure = job.status === 'failed' || job.status === 'cancelled';
    const title = isFailure
      ? (job.status === 'cancelled' ? 'Download cancelled' : 'Download failed')
      : 'Download complete';
    const body = job.title || job.url || '';
    const note = new Notification({
      title,
      body,
      silent: false,
      icon: nativeImage.createFromPath(APP_ICON_PATH),
    });
    if (job.filePath) {
      // Click reveals the finished file in Finder/Explorer/Files. Failure
      // notifications just focus the app so the user can see the row.
      note.on('click', () => {
        if (isFailure) {
          if (this.win && !this.win.isDestroyed()) this.win.focus();
        } else {
          shell.showItemInFolder(job.filePath);
        }
      });
    } else {
      note.on('click', () => {
        if (this.win && !this.win.isDestroyed()) this.win.focus();
      });
    }
    note.show();
  }

  // ── yt-dlp install ──────────────────────────────────────────────────────
  async installOrUpgrade() {
    if (this.upgradeState.status === 'running') return false;
    this.upgradeState = { status: 'running', progress: 0, output: 'Fetching latest release…', lastTag: '' };
    this.broadcast();
    try {
      const { path: p, tag } = await installYtdlp(frac => {
        this.upgradeState.progress = frac;
        this.upgradeState.output = `Downloading ${Math.round(frac * 100)}%`;
        this.broadcast();
      });
      this.ytdlpPath = p;
      this.ytdlpVersion = await probeVersion(p);
      // The new binary sits at the same path as the old one, so drop the stale
      // cache entry before re-probing its impersonation support.
      impersonateSupportCache.delete(p);
      this.ytdlpImpersonate = await probeImpersonateTargets(p);
      this.upgradeState = { status: 'success', progress: 1, output: `Installed ${tag}`, lastTag: tag };
      log('info', `yt-dlp install OK tag=${tag} path=${p}`);
      this.broadcast();
      return true;
    } catch (err) {
      this.upgradeState = { status: 'failed', progress: 0, output: err.message || String(err), lastTag: '' };
      log('error', `yt-dlp install failed: ${err.message}`);
      this.broadcast();
      return false;
    }
  }

  resetUpgradeState() {
    this.upgradeState = { status: 'idle', progress: 0, output: '', lastTag: '' };
    this.broadcast();
  }

  // ── app self-update ─────────────────────────────────────────────────────
  // Driven by electron-updater. Listening to its events updates this.appUpdate;
  // checkAppUpdate kicks the check, and installAppUpdate quits + applies the
  // staged installer. macOS auto-update REQUIRES the build to be code-signed:
  // Squirrel.Mac verifies the new bundle's signature against the running one.
  // On unsigned macOS builds the download succeeds but quitAndInstall surfaces
  // "Could not get code signature" via the 'error' event, which we propagate
  // to the renderer rather than silently failing.
  wireAutoUpdater() {
    if (this.appUpdaterWired) return;
    this.appUpdaterWired = true;
    if (!app.isPackaged) {
      log('info', 'app updater: skipping wire-up (running unpackaged / dev)');
      return;
    }
    autoUpdater.autoDownload = true;
    autoUpdater.autoInstallOnAppQuit = true;
    autoUpdater.logger = {
      info:  (m) => log('info',  `app updater: ${m}`),
      warn:  (m) => log('info',  `app updater warn: ${m}`),
      error: (m) => log('error', `app updater: ${m}`),
      debug: () => {},
    };
    autoUpdater.on('checking-for-update', () => {
      this.appUpdate = { ...this.appUpdate, status: 'checking', error: '' };
      this.broadcast();
    });
    autoUpdater.on('update-available', (info) => {
      const latest = normalizeAppVersion(info?.version || '');
      this.appUpdate = {
        ...this.appUpdate,
        status: 'downloading',
        latestVersion: latest,
        releaseNotes: typeof info?.releaseNotes === 'string' ? info.releaseNotes : '',
        publishedAt: info?.releaseDate || '',
        error: '',
        checkedAt: new Date().toISOString(),
        progress: { percent: 0, transferred: 0, total: 0, bytesPerSecond: 0 },
      };
      if (this.appUpdateNotifiedFor !== latest) {
        this.notifyAppUpdateAvailable();
        this.appUpdateNotifiedFor = latest;
      }
      this.broadcast();
    });
    autoUpdater.on('update-not-available', (info) => {
      this.appUpdate = {
        ...this.appUpdate,
        status: 'up-to-date',
        latestVersion: normalizeAppVersion(info?.version || this.appUpdate.currentVersion),
        error: '',
        checkedAt: new Date().toISOString(),
      };
      this.broadcast();
    });
    autoUpdater.on('download-progress', (p) => {
      this.appUpdate = {
        ...this.appUpdate,
        status: 'downloading',
        progress: {
          percent: p?.percent || 0,
          transferred: p?.transferred || 0,
          total: p?.total || 0,
          bytesPerSecond: p?.bytesPerSecond || 0,
        },
      };
      this.broadcast();
    });
    autoUpdater.on('update-downloaded', (info) => {
      this.appUpdate = {
        ...this.appUpdate,
        status: 'downloaded',
        latestVersion: normalizeAppVersion(info?.version || this.appUpdate.latestVersion),
        progress: { percent: 100, transferred: 0, total: 0, bytesPerSecond: 0 },
      };
      this.notifyAppUpdateReady();
      this.broadcast();
    });
    autoUpdater.on('error', (err) => {
      this.appUpdate = {
        ...this.appUpdate,
        status: 'error',
        error: err?.message || String(err),
        checkedAt: new Date().toISOString(),
      };
      this.broadcast();
    });
  }

  async checkAppUpdate() {
    this.wireAutoUpdater();
    if (!app.isPackaged) {
      this.appUpdate = {
        ...this.appUpdate,
        status: 'up-to-date',
        error: '',
        checkedAt: new Date().toISOString(),
      };
      this.broadcast();
      return this.appUpdate;
    }
    if (this.appUpdate.status === 'checking' || this.appUpdate.status === 'downloading') {
      return this.appUpdate;
    }
    try {
      await autoUpdater.checkForUpdates();
    } catch (err) {
      this.appUpdate = {
        ...this.appUpdate,
        status: 'error',
        error: err?.message || String(err),
        checkedAt: new Date().toISOString(),
      };
      this.broadcast();
    }
    return this.appUpdate;
  }

  // Called when the user clicks "Restart now" after an update has been
  // downloaded. Quits, runs the platform installer, relaunches. If the user
  // never clicks it, autoInstallOnAppQuit applies the update on next quit.
  installAppUpdate() {
    if (!app.isPackaged) return;
    if (this.appUpdate.status !== 'downloaded') return;
    try {
      autoUpdater.quitAndInstall();
    } catch (err) {
      this.appUpdate = {
        ...this.appUpdate,
        status: 'error',
        error: err?.message || String(err),
      };
      this.broadcast();
    }
  }

  notifyAppUpdateAvailable() {
    if (!Notification.isSupported()) return;
    const note = new Notification({
      title: `Airfetch ${this.appUpdate.latestVersion} is downloading`,
      body: 'It will install the next time you quit Airfetch.',
      silent: false,
      icon: nativeImage.createFromPath(APP_ICON_PATH),
    });
    note.show();
  }

  notifyAppUpdateReady() {
    if (!Notification.isSupported()) return;
    const note = new Notification({
      title: `Airfetch ${this.appUpdate.latestVersion} is ready to install`,
      body: 'Click to restart Airfetch and apply the update.',
      silent: false,
      icon: nativeImage.createFromPath(APP_ICON_PATH),
    });
    note.on('click', () => this.installAppUpdate());
    note.show();
  }

  openReleasePage() {
    return shell.openExternal(this.appUpdate.releaseUrl || APP_RELEASES_PAGE);
  }

  dismissAppUpdate() {
    this.appUpdate = { ...this.appUpdate, dismissed: true };
    this.broadcast();
  }

  // Re-check every 6 hours while the app is open. autoUpdater no-ops the
  // call once an update is already downloaded for the running session, so
  // this just keeps the renderer's state honest if the app stays open for
  // days.
  startAppUpdateTimer() {
    if (this.appUpdateTimer) return;
    const SIX_HOURS = 6 * 60 * 60 * 1000;
    this.appUpdateTimer = setInterval(() => {
      this.checkAppUpdate().catch(() => { /* logged inside */ });
    }, SIX_HOURS);
    if (this.appUpdateTimer.unref) this.appUpdateTimer.unref();
  }

  // Best-effort: ask GitHub for the newest yt-dlp and stage it next to the
  // live binary so the *next* launch swaps it in. No-op when the user is
  // already running a manual install, no managed binary exists yet (first
  // run — the onboarding install will handle it), or the network call fails.
  async backgroundUpdateCheck() {
    if (this.upgradeState.status === 'running') {
      log('info', 'yt-dlp updater: skipping background check (manual install in progress)');
      return;
    }
    if (!this.ytdlpPath || !fs.existsSync(BIN_PATH())) {
      log('info', 'yt-dlp updater: skipping background check (no managed binary — first run)');
      return;
    }
    try {
      const tag = await stageBackgroundUpgrade(this.ytdlpVersion);
      if (tag) log('info', `yt-dlp updater: ${tag} staged for next launch`);
    } catch (err) {
      log('error', `yt-dlp updater: background check failed: ${err.message}`);
    }
  }
}

// ─────────────────────────────────────────────────────────── helpers ──────
function defaultTitle(url) {
  try {
    const u = new URL(url);
    const last = u.pathname.split('/').filter(Boolean).pop() || '';
    return `${u.host}${last ? ' – ' + last : ''}`;
  } catch { return url; }
}
function parsePercent(s) {
  const n = parseFloat((s || '').replace('%', '').trim());
  return Number.isFinite(n) ? n : 0;
}
function isTerminal(status) {
  return status === 'finished' || status === 'failed' || status === 'cancelled';
}
function filePathSize(filePath) {
  if (!filePath) return null;
  try { return fs.statSync(filePath).size; } catch { return null; }
}

// Look for the actual downloaded file when yt-dlp exited non-zero. If
// after_move printed a filepath we trust it; otherwise scan the output
// directory for a recent file matching the video id (yt-dlp embeds
// "[<id>]" in the default template) and treat that as the final file.
function recoverFinishedFile(job) {
  if (job.filePath && fs.existsSync(job.filePath)) return job.filePath;
  const dir = job.options?.outputDirectory;
  const id = job.videoID;
  if (!dir || !id) return null;
  let entries;
  try { entries = fs.readdirSync(dir); } catch { return null; }
  // Skip yt-dlp's intermediate scratch files.
  const SKIP = /\.(part|ytdl|temp|frag\d*|webp|jpg|jpeg|png|description|info\.json|en\.vtt|live_chat\.json)$/i;
  let best = null;
  let bestMtime = 0;
  for (const name of entries) {
    if (!name.includes(`[${id}]`)) continue;
    if (SKIP.test(name)) continue;
    const full = path.join(dir, name);
    let st;
    try { st = fs.statSync(full); } catch { continue; }
    if (!st.isFile() || st.size === 0) continue;
    if (st.mtimeMs > bestMtime) { best = full; bestMtime = st.mtimeMs; }
  }
  return best;
}

// stderr lines we suppress from the UI. The download still continues and
// finishes cleanly when these appear, so surfacing them as "lastLog" or
// "errorMessage" makes a successful job look broken.
const BENIGN_NOISE_PATTERNS = [
  /failed to decrypt cookie/i,
  /UTF-8 decoding failed/i,
  /Possibly the key is wrong/i,
  /Deleting existing file/i,
];
function isBenignYtDlpNoise(line) {
  return BENIGN_NOISE_PATTERNS.some(re => re.test(line));
}
// Strip user-facing yt-dlp branding from log/error lines before they hit
// the renderer. The "please report this issue on …/yt-dlp/issues" hint is
// also misdirection (we maintain Airfetch, not yt-dlp), so we drop it
// rather than rewrite it.
function sanitizeEngineMessage(line) {
  if (!line) return line;
  return line
    .replace(/\s*;?\s*please report this issue on\s+https?:\/\/github\.com\/yt-dlp\/yt-dlp\/issues\S*[^.]*\.?/gi, '')
    .replace(/\s*Confirm you are on the latest version using\s+yt-dlp\s+-U\.?/gi, '')
    .replace(/\byt-dlp\b/g, 'the engine')
    .replace(/\s{2,}/g, ' ')
    .trim();
}
function historyItemFrom(job) {
  const size = filePathSize(job.filePath);
  return {
    id: job.id,
    url: job.url,
    title: job.title,
    uploader: job.uploader,
    videoID: job.videoID,
    thumbnailURL: job.thumbnailURL,
    filePath: job.filePath,
    completedAt: job.finishedAt || new Date().toISOString(),
    mode: job.options.mode,
    status: job.status,
    errorMessage: job.errorMessage,
    consoleLog: (job.logLines || []).join('\n'),
    fileSizeBytes: size,
  };
}

// Cap the per-job log buffer so a runaway process can't pin unbounded memory.
// 2000 lines is comfortably above what a normal failed download produces.
const MAX_LOG_LINES = 2000;
function appendLogLine(job, line) {
  if (!job) return;
  if (!Array.isArray(job.logLines)) job.logLines = [];
  job.logLines.push(line);
  if (job.logLines.length > MAX_LOG_LINES) {
    job.logLines.splice(0, job.logLines.length - MAX_LOG_LINES);
  }
}

// Buffer child stdout/stderr into complete lines before dispatch.
function bufferLines(stream, onLine) {
  let buf = '';
  stream.setEncoding('utf8');
  stream.on('data', chunk => {
    buf += chunk;
    let idx;
    while ((idx = buf.search(/\r?\n/)) >= 0) {
      const line = buf.slice(0, idx);
      buf = buf.slice(idx + (buf[idx] === '\r' && buf[idx + 1] === '\n' ? 2 : 1));
      if (line) onLine(line);
    }
  });
  stream.on('end', () => { if (buf) onLine(buf); });
}

// ─────────────────────────────────────────────────────────── app wiring ───
let manager;

function createWindow() {
  const isMac = process.platform === 'darwin';
  // Traffic-light cluster top-left. macOS draws the three buttons inside a
  // ~14 px tall area; with the toolbar height defined in styles.css, this
  // y-offset centres the cluster on the toolbar-button baseline. x=22 lines
  // the cluster up with the first toolbar button's left padding.
  const trafficLight = { x: 22, y: 21 };
  const win = new BrowserWindow({
    width: 1000,
    height: 680,
    minWidth: 820,
    minHeight: 520,
    title: 'Airfetch',
    icon: !isMac && fs.existsSync(APP_ICON_PATH) ? APP_ICON_PATH : undefined,
    titleBarStyle: isMac ? 'hidden' : 'default',
    trafficLightPosition: isMac ? trafficLight : undefined,
    // On macOS, use a translucent window material so whatever is behind
    // Airfetch bleeds through with the standard system blur. Elsewhere,
    // fall back to a flat dark chrome.
    backgroundColor: isMac ? '#00000000' : (nativeTheme.shouldUseDarkColors ? '#18181b' : '#f5f5f7'),
    vibrancy: isMac ? 'under-window' : undefined,
    visualEffectState: isMac ? 'active' : undefined,
    webPreferences: {
      preload: path.join(__dirname, 'preload.js'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
      scrollBounce: true,
    },
  });
  const updateAppearance = () => {
    if (!isMac && !win.isDestroyed()) {
      win.setBackgroundColor(nativeTheme.shouldUseDarkColors ? '#18181b' : '#f5f5f7');
    }
  };
  nativeTheme.on('updated', updateAppearance);
  win.on('closed', () => nativeTheme.removeListener('updated', updateAppearance));
  // `trafficLightPosition` is only applied at construction; re-apply on load
  // so window reloads and macOS theme changes don't knock it back to default.
  if (isMac && typeof win.setWindowButtonPosition === 'function') {
    const apply = () => { try { win.setWindowButtonPosition(trafficLight); } catch { /* ignore */ } };
    apply();
    win.webContents.on('did-finish-load', apply);
  }
  // Renderer is built by Vite to renderer/dist; npm run start handles the
  // build before electron launches.
  win.loadFile(path.join(__dirname, 'renderer', 'dist', 'index.html'));
  if (VERBOSE) {
    win.webContents.openDevTools({ mode: 'detach' });
    win.webContents.on('console-message', (_e, level, message, line, source) => {
      const levels = ['debug', 'info', 'warn', 'error'];
      const prefix = levels[level] || 'log';
      log('info', `renderer[${prefix}] ${source}:${line} ${message}`);
    });
  }
  return win;
}

// Windows uses the AppUserModelID to title notifications and to group
// shortcuts in the taskbar. Without this, toasts read "electron.app" on
// Win 10/11. Must be set before any Notification is shown.
if (process.platform === 'win32') app.setAppUserModelId('com.peterday.airfetch');

app.whenReady().then(() => {
  if (process.platform === 'darwin' && app.dock && fs.existsSync(APP_ICON_PATH)) {
    try { app.dock.setIcon(nativeImage.createFromPath(APP_ICON_PATH)); } catch { /* ignore */ }
  }
  // Drop any decrypted-cookie temp files left behind by a previous crash
  // before we start writing fresh ones. Cheap and bounded — only inspects
  // names matching the airfetch-arc-* pattern.
  if (process.platform === 'darwin') cleanupOrphanedArcCookieFiles();
  manager = new Manager();
  const win = createWindow();
  manager.attach(win);
  // Paint the window first, then do the slow yt-dlp work. applyStagedUpgrade
  // and probeVersion both spawn the yt-dlp binary synchronously (~1–3 s on
  // macOS PyInstaller bundles), which used to stall first paint by 10 s+.
  win.webContents.on('did-finish-load', async () => {
    manager.broadcast();
    await applyStagedUpgrade();
    await manager.resolveYtdlp();
    manager.broadcast();
    manager.warmArcCookies();
    manager.backgroundUpdateCheck();
    // Cold-start check is non-silent so a friend who launches a stale build
    // gets the system toast immediately. Subsequent periodic checks rely on
    // appUpdateNotifiedFor to avoid re-toasting the same version.
    manager.wireAutoUpdater();
    manager.checkAppUpdate();
    manager.startAppUpdateTimer();
  });

  app.on('activate', () => {
    if (BrowserWindow.getAllWindows().length === 0) {
      const w = createWindow();
      manager.attach(w);
      w.webContents.on('did-finish-load', () => manager.broadcast());
    }
  });
});

app.on('window-all-closed', () => {
  if (process.platform !== 'darwin') app.quit();
});

// ─────────────────────────────────────────────────────────────── IPC ──────
ipcMain.handle('state', () => manager.snapshot());

ipcMain.handle('start', (_e, { url, options }) => manager.start(url, options));
ipcMain.handle('startMultiple', (_e, { urls, options }) => {
  const ids = [];
  for (const u of urls) { const id = manager.start(u, options); if (id) ids.push(id); }
  return ids;
});
ipcMain.handle('cancel', (_e, { jobId }) => manager.cancel(jobId));
ipcMain.handle('pause', (_e, { jobId }) => manager.pause(jobId));
ipcMain.handle('resume', (_e, { jobId }) => manager.resume(jobId));
ipcMain.handle('retry', (_e, { historyId }) => manager.retry(historyId));
ipcMain.handle('removeHistory', (_e, { id }) => manager.removeHistory(id));
ipcMain.handle('clearHistory', () => manager.clearHistory());
ipcMain.handle('clearFinishedJobs', () => manager.clearFinishedJobs());
ipcMain.handle('switchProject', (_e, { id }) => manager.switchProject(id));
ipcMain.handle('createProject', (_e, { name }) => manager.createProject(name));
ipcMain.handle('renameProject', (_e, { id, name }) => manager.renameProject(id, name));
ipcMain.handle('deleteProject', (_e, { id }) => manager.deleteProject(id));
ipcMain.handle('setProjectFolder', (_e, { id, path: dir }) => manager.setProjectFolder(id, dir));

ipcMain.handle('setPrefs', (_e, { patch }) => manager.updatePrefs(patch));
ipcMain.handle('setDefaults', (_e, { patch }) => manager.updatePrefs({ defaults: { ...manager.prefs.defaults, ...patch } }));
ipcMain.handle('dismissLaunchError', () => manager.setLaunchError(null));

ipcMain.handle('install', () => manager.installOrUpgrade());
ipcMain.handle('resetUpgradeState', () => manager.resetUpgradeState());

ipcMain.handle('checkAppUpdate', () => manager.checkAppUpdate());
ipcMain.handle('installAppUpdate', () => manager.installAppUpdate());
ipcMain.handle('openReleasePage', () => manager.openReleasePage());
ipcMain.handle('dismissAppUpdate', () => manager.dismissAppUpdate());

ipcMain.handle('revealInFinder', (_e, { path: p }) => {
  if (p) shell.showItemInFolder(p);
});
ipcMain.handle('openFile', async (_e, { path: p }) => {
  if (p) { const err = await shell.openPath(p); if (err) return err; }
  return null;
});
ipcMain.handle('openOutputDir', () => {
  const active = manager.activeProject();
  if (active && active.outputDirectory) shell.openPath(active.outputDirectory);
});
ipcMain.handle('chooseFolder', async (_e, { initial } = {}) => {
  const active = manager.activeProject();
  const res = await dialog.showOpenDialog({
    properties: ['openDirectory', 'createDirectory'],
    defaultPath: initial || (active && active.outputDirectory),
  });
  return res.canceled ? null : res.filePaths[0];
});
ipcMain.handle('chooseFile', async (_e, { filters } = {}) => {
  const res = await dialog.showOpenDialog({
    properties: ['openFile'],
    filters: filters || [{ name: 'All', extensions: ['*'] }],
  });
  return res.canceled ? null : res.filePaths[0];
});
ipcMain.handle('readClipboard', () => clipboard.readText() || '');
ipcMain.handle('safariCookieAccess', (_e, { profile } = {}) => safariCookieAccess(profile));
ipcMain.handle('openFullDiskAccess', () => {
  if (process.platform === 'darwin') return shell.openExternal('x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles');
});
ipcMain.handle('writeClipboard', (_e, { text }) => clipboard.writeText(text || ''));
ipcMain.handle('fileExists', (_e, { path: p }) => {
  if (!p) return false;
  try { return fs.existsSync(p); } catch { return false; }
});
ipcMain.handle('buildCommandPreview', (_e, { options }) => {
  const o = { ...(options || manager.prefs.defaults) };
  const active = manager.activeProject();
  if (active && active.outputDirectory) o.outputDirectory = active.outputDirectory;
  o._impersonate = chooseImpersonate(o, impersonateTargetsSync(manager.ytdlpPath));
  const args = buildArguments(o, ['<URL>']);
  return ['yt-dlp', ...args].map(a =>
    /[\s"]/.test(a) ? `"${a.replace(/"/g, '\\"')}"` : a
  ).join(' ');
});
