const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const { pathToFileURL } = require('node:url');
const { EventEmitter } = require('node:events');

const source = fs.readFileSync(path.join(__dirname, '../main.js'), 'utf8');
function mainContext({ files = {}, packaged = true } = {}) {
  const opened = [];
  const children = [];
  const error = code => Object.assign(new Error(code), { code });
  const fsp = {
    async stat(p) {
      const value = files[p];
      if (!value) throw error('ENOENT');
      if (value === 'EPERM') throw error(value);
      return { isDirectory: () => value === 'directory' };
    },
    async open(p) {
      if (files[p] !== 'file') throw error(files[p] || 'ENOENT');
      opened.push(p);
      return { async close() { opened.pop(); } };
    },
  };
  const app = { isPackaged: packaged, getPath: () => '/data', getVersion: () => '0.0.0-test', whenReady: () => ({ then() {} }), on() {} };
  const sandbox = {
    require(id) {
      if (id === 'electron') return { app, ipcMain: { handle() {} } };
      if (id === 'electron-updater') return { autoUpdater: {} };
      if (id === 'node:fs/promises') return fsp;
      if (id === 'node:os') return { homedir: () => '/home/test' };
      if (id === 'node:fs') return { ...fs, existsSync: p => p === '/data/bin/yt-dlp' };
      if (id === 'node:child_process') return {
        spawn() {
          const child = new EventEmitter();
          child.stdout = new EventEmitter();
          children.push(child);
          return child;
        },
      };
      return require(id);
    },
    process: { platform: 'darwin', env: {}, arch: 'arm64' },
    Buffer, console: { log() {} }, __dirname: path.join(__dirname, '..'), setTimeout, clearTimeout,
  };
  vm.runInNewContext(source + '\nthis.subject = { safariCookieAccess, Manager, buildArguments, DEFAULT_OPTIONS, isBenignYtDlpNoise };', sandbox);
  return { ...sandbox.subject, opened, children };
}

const safariPath = '/home/test/Library/Containers/com.apple.Safari/Data/Library/Cookies/Cookies.binarycookies';
test('Safari privacy denial is actionable, not misreported as missing', async () => {
  const { safariCookieAccess } = mainContext({ files: { [safariPath]: 'EPERM' } });
  const result = await safariCookieAccess();
  assert.equal(result.status, 'denied');
  assert.match(result.message, /Allow Airfetch.*Full Disk Access/);
});
test('Safari development permission prompt names Electron', async () => {
  const { safariCookieAccess } = mainContext({ files: { [safariPath]: 'EPERM' }, packaged: false });
  assert.match((await safariCookieAccess()).message, /Allow Electron/);
});
test('Safari default and legacy directory selections resolve to a file and close handles', async () => {
  const ctx = mainContext({ files: { [safariPath]: 'file', '/custom': 'directory', '/custom/Cookies.binarycookies': 'file' } });
  assert.equal((await ctx.safariCookieAccess()).path, safariPath);
  assert.equal((await ctx.safariCookieAccess('/custom')).path, '/custom/Cookies.binarycookies');
  assert.equal(ctx.opened.length, 0);
});
test('Safari expands home paths and reports missing custom files', async () => {
  const ctx = mainContext({ files: { '/home/test/test.binarycookies': 'file' } });
  assert.equal((await ctx.safariCookieAccess('~/test.binarycookies')).status, 'ready');
  assert.equal((await ctx.safariCookieAccess('/missing')).status, 'missing');
});
test('public fallback omits browser cookies while preserving an exported cookie file', () => {
  const { buildArguments, DEFAULT_OPTIONS } = mainContext();
  const opts = { ...DEFAULT_OPTIONS(), cookiesFromBrowser: 'safari', _skipBrowserCookies: true, cookiesFile: '/export.txt' };
  let args = buildArguments(opts, ['https://example.com/video']);
  assert.ok(!args.includes('--cookies-from-browser'));
  assert.equal(args[args.indexOf('--cookies') + 1], '/export.txt');
  opts._skipBrowserCookies = false;
  args = buildArguments(opts, ['https://example.com/video']);
  assert.equal(args[args.indexOf('--cookies-from-browser') + 1], 'safari');
});
test('engine readiness is broadcast before slow probes finish', async () => {
  const { Manager, children } = mainContext();
  const subject = Object.create(Manager.prototype);
  const broadcasts = [];
  subject.broadcast = () => broadcasts.push(subject.ytdlpPath);
  const resolving = subject.resolveYtdlp();
  assert.deepEqual(broadcasts, ['/data/bin/yt-dlp']);
  assert.equal(children.length, 2);
  children[0].stdout.emit('data', '2026.09.01');
  children[0].emit('close', 0);
  children[1].stdout.emit('data', 'Safari-17.0');
  children[1].emit('close', 0);
  await resolving;
  assert.equal(subject.ytdlpVersion, '2026.09.01');
});
test('fatal missing-cookie errors are not suppressed', () => {
  const { isBenignYtDlpNoise } = mainContext();
  assert.equal(isBenignYtDlpNoise('ERROR: could not find safari cookies database'), false);
});
test('renderer keeps readiness updates arriving during the initial snapshot request', async () => {
  let listener;
  let deliverInitial;
  global.window = { airfetch: {
    onState(cb) { listener = cb; },
    getState() { return new Promise(resolve => { deliverInitial = resolve; }); },
  } };
  let store = fs.readFileSync(path.join(__dirname, '../renderer/src/store.js'), 'utf8');
  store = store.replace("from 'vue'", `from '${pathToFileURL(require.resolve('vue/dist/vue.runtime.esm-bundler.js')).href}'`);
  const { bootstrap, state } = await import(`data:text/javascript;base64,${Buffer.from(store).toString('base64')}`);
  const loading = bootstrap();
  assert.equal(typeof listener, 'function');
  listener({ ytdlpPath: '/ready/yt-dlp' });
  deliverInitial({ ytdlpPath: null });
  await loading;
  assert.equal(state.ytdlpPath, '/ready/yt-dlp');
  delete global.window;
});
test('fresh launch migrates legacy history and folder into a Default project', () => {
  const { Manager } = mainContext();
  const m = new Manager();
  m.broadcast = () => {};
  assert.equal(m.prefs.projects.length, 1);
  assert.equal(m.prefs.projects[0].name, 'Default');
  assert.equal(m.prefs.activeProjectId, m.prefs.projects[0].id);
  assert.equal(m.prefs.defaults.outputDirectory, undefined);
});

test('jobs and history stay scoped to the project that owns them', () => {
  const { Manager } = mainContext();
  const m = new Manager();
  m.broadcast = () => {};
  m.ytdlpPath = '/data/bin/yt-dlp';
  const first = m.prefs.projects[0].id;
  m.start('https://example.com/a');
  const second = m.createProject('Second');
  assert.equal(m.prefs.activeProjectId, second);
  // The first project's job keeps running but is hidden from the snapshot.
  assert.equal(m.jobs.length, 1);
  assert.equal(m.snapshot().jobs.length, 0);
  m.start('https://example.com/b');
  assert.equal(m.snapshot().jobs.length, 1);
  assert.equal(m.snapshot().jobs[0].projectId, second);
  // Finishing files history into the owning project, not the active one.
  const jobB = m.jobs.find(j => j.projectId === second);
  jobB.filePath = '/tmp/b.mp4';
  jobB.status = 'finished';
  jobB.finishedAt = new Date().toISOString();
  m.moveToHistory(jobB.id);
  assert.equal(m.snapshot().history.length, 1);
  assert.equal(m.switchProject(first), true);
  assert.equal(m.snapshot().history.length, 0);
  assert.equal(m.snapshot().jobs.length, 1);
  assert.equal(m.snapshot().jobs[0].projectId, first);
});

test('project rename sanitizes and delete guards live downloads', () => {
  const { Manager } = mainContext();
  const m = new Manager();
  m.broadcast = () => {};
  m.ytdlpPath = '/data/bin/yt-dlp';
  const first = m.prefs.projects[0].id;
  const second = m.createProject('Second');
  assert.equal(m.renameProject(second, '  a/b\\c  '), true);
  assert.equal(m.prefs.projects.find(p => p.id === second).name, 'abc');
  assert.equal(m.renameProject(second, '   '), false);
  m.switchProject(first);
  m.start('https://example.com/a');
  // Sole remaining project and one with a live job both refuse deletion.
  assert.equal(m.deleteProject(first), false);
  m.switchProject(second);
  assert.equal(m.deleteProject(first), false);
  const job = m.jobs.find(j => j.projectId === first);
  job.status = 'cancelled';
  job.finishedAt = new Date().toISOString();
  m.moveToHistory(job.id);
  assert.equal(m.deleteProject(first), true);
  assert.equal(m.prefs.projects.length, 1);
  assert.equal(m.prefs.activeProjectId, second);
});
