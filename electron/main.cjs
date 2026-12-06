const { app, BrowserWindow, ipcMain, dialog, clipboard, shell, Notification, Menu, screen } = require('electron');
const path = require('path');
const fs = require('fs');
const os = require('os');
const http = require('http');
const crypto = require('crypto');
const { spawn } = require('child_process');

const APP_NAME = 'Clankers';
const BACKEND_PORT = Number(process.env.CLANKERS_PORT || 47821);
const BACKEND_URL = `http://127.0.0.1:${BACKEND_PORT}`;
const IS_DEV = process.env.CLANKERS_DEV === '1';
const DEV_SERVER_ORIGIN = 'http://127.0.0.1:5173';
const AUTH_TOKEN = process.env.CLANKERS_AUTH_TOKEN || crypto.randomBytes(32).toString('hex');
const MAX_PICK_FILE_BYTES = 25 * 1024 * 1024; // 25MB
const MAX_BACKEND_RESTARTS = 3;

app.setName(APP_NAME);

// Respect hardware_acceleration setting before app.whenReady()
function shouldDisableHardwareAcceleration() {
  try {
    const userData = app.getPath('userData');
    const candidates = [
      path.join(userData, 'settings.json'),
      path.join(userData, 'preferences.json')
    ];
    for (const filePath of candidates) {
      if (!fs.existsSync(filePath)) continue;
      const raw = fs.readFileSync(filePath, 'utf8');
      const parsed = JSON.parse(raw);
      if (parsed && (parsed.hardware_acceleration === false || parsed.hardwareAcceleration === false)) {
        return true;
      }
    }
  } catch {
    // ignore malformed or unreadable preference files
  }
  return false;
}

if (shouldDisableHardwareAcceleration()) {
  app.disableHardwareAcceleration();
}

const gotSingleInstanceLock = app.requestSingleInstanceLock();
if (!gotSingleInstanceLock) {
  app.quit();
}

let backendProc = null;
let backendRestartCount = 0;
let isQuitting = false;
let isShuttingDownBackend = false;

function buildBackendEnv() {
  const home = os.homedir();
  const extraPaths = [
    '/opt/homebrew/bin',
    '/usr/local/bin',
    path.join(home, '.local', 'bin'),
    path.join(home, '.antigravity', 'bin'),
    path.join(home, '.gemini', 'antigravity', 'bin')
  ];
  const currentPath = process.env.PATH || '';
  const mergedPath = [...extraPaths, currentPath].filter(Boolean).join(path.delimiter);
  return {
    ...process.env,
    PATH: mergedPath,
    CLANKERS_PORT: String(BACKEND_PORT),
    CLANKERS_AUTH_TOKEN: AUTH_TOKEN
  };
}

function findBackendBinary() {
  const root = path.resolve(__dirname, '..');
  const debugBin = path.join(root, 'backend', 'target', 'debug', 'clankers-backend');
  const releaseBin = path.join(root, 'backend', 'target', 'release', 'clankers-backend');
  const candidates = IS_DEV
    ? [debugBin, releaseBin]
    : [
        process.resourcesPath ? path.join(process.resourcesPath, 'bin', 'clankers-backend') : null,
        releaseBin,
        debugBin
      ].filter(Boolean);
  for (const c of candidates) {
    if (fs.existsSync(c)) return c;
  }
  return null;
}

function checkHealth() {
  return new Promise((resolve) => {
    const req = http.get(`${BACKEND_URL}/api/health`, (res) => {
      resolve(res.statusCode === 200);
      res.resume();
    });
    req.on('error', () => resolve(false));
    req.setTimeout(250, () => {
      req.destroy();
      resolve(false);
    });
  });
}

async function ensureBackend() {
  if (await checkHealth()) return;
  const bin = findBackendBinary();
  if (!bin) {
    throw new Error('Rust backend binary not found. Run `npm run build:rust` first.');
  }
  try {
    fs.chmodSync(bin, 0o755);
  } catch {
    // ignore chmod errors on read-only mounts
  }
  const proc = spawn(bin, [], {
    env: buildBackendEnv(),
    stdio: ['ignore', 'pipe', 'pipe']
  });
  backendProc = proc;
  proc.stdout.on('data', (d) => process.stdout.write(`[rust] ${d}`));
  proc.stderr.on('data', (d) => process.stderr.write(`[rust] ${d}`));

  proc.on('exit', (code, signal) => {
    if (backendProc === proc) {
      backendProc = null;
    }
    if (isQuitting) return;

    console.error(`[rust] backend exited unexpectedly (code=${code}, signal=${signal})`);
    if (backendRestartCount < MAX_BACKEND_RESTARTS) {
      backendRestartCount += 1;
      console.warn(`[rust] restarting backend (attempt ${backendRestartCount}/${MAX_BACKEND_RESTARTS})...`);
      setTimeout(() => {
        if (isQuitting) return;
        ensureBackend().catch((err) => {
          console.error('[rust] backend auto-restart failed:', err);
        });
      }, 500);
    } else {
      console.error(`[rust] backend exceeded max restarts (${MAX_BACKEND_RESTARTS}); not restarting.`);
    }
  });

  const pollDelays = [20, 30, 40, 50, 75, 100];
  const deadline = Date.now() + 9000;
  for (let i = 0; Date.now() < deadline; i++) {
    if (proc.exitCode !== null || proc.signalCode !== null) {
      throw new Error(`Rust backend exited prematurely (code=${proc.exitCode}, signal=${proc.signalCode})`);
    }
    if (await checkHealth()) return;
    const delay = pollDelays[Math.min(i, pollDelays.length - 1)];
    await new Promise((r) => setTimeout(r, delay));
  }
  throw new Error('Timed out waiting for Rust backend to start');
}

function getWindowStatePath() {
  return path.join(app.getPath('userData'), 'window-state.json');
}

function loadWindowState() {
  const defaults = { width: 1040, height: 760 };
  try {
    const raw = fs.readFileSync(getWindowStatePath(), 'utf8');
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object') return defaults;

    const width = Number.isFinite(parsed.width) && parsed.width >= 780 ? Math.round(parsed.width) : defaults.width;
    const height = Number.isFinite(parsed.height) && parsed.height >= 540 ? Math.round(parsed.height) : defaults.height;
    const state = { width, height, isMaximized: Boolean(parsed.isMaximized) };

    if (Number.isFinite(parsed.x) && Number.isFinite(parsed.y)) {
      const x = Math.round(parsed.x);
      const y = Math.round(parsed.y);
      const displays = screen.getAllDisplays();
      const visible = displays.some((display) => {
        const wa = display.workArea;
        return (
          x < wa.x + wa.width - 50 &&
          x + width > wa.x + 50 &&
          y < wa.y + wa.height - 50 &&
          y + height > wa.y + 50
        );
      });
      if (visible) {
        state.x = x;
        state.y = y;
      }
    }
    return state;
  } catch {
    return defaults;
  }
}

function buildWindowStatePayload(win) {
  const isMaximized = win.isMaximized();
  const bounds = isMaximized ? win.getNormalBounds() : win.getBounds();
  return JSON.stringify(
    { width: bounds.width, height: bounds.height, x: bounds.x, y: bounds.y, isMaximized },
    null,
    2
  );
}

function saveWindowState(win, sync = false) {
  if (!win || win.isDestroyed()) return;
  try {
    const filePath = getWindowStatePath();
    const json = buildWindowStatePayload(win);
    if (sync) {
      fs.mkdirSync(path.dirname(filePath), { recursive: true });
      fs.writeFileSync(filePath, json, 'utf8');
    } else {
      fs.promises
        .mkdir(path.dirname(filePath), { recursive: true })
        .then(() => fs.promises.writeFile(filePath, json, 'utf8'))
        .catch(() => {});
    }
  } catch {
    // ignore persistence errors
  }
}

function buildApplicationMenu() {
  const isMac = process.platform === 'darwin';
  const template = [
    ...(isMac
      ? [
          {
            label: APP_NAME,
            submenu: [
              { role: 'about' },
              { type: 'separator' },
              { role: 'services' },
              { type: 'separator' },
              { role: 'hide' },
              { role: 'hideOthers' },
              { role: 'unhide' },
              { type: 'separator' },
              { role: 'quit' }
            ]
          }
        ]
      : []),
    {
      label: 'File',
      submenu: [
        {
          label: 'New Window',
          accelerator: 'CmdOrCtrl+N',
          click: () => createWindow()
        },
        { type: 'separator' },
        isMac ? { role: 'close' } : { role: 'quit' }
      ]
    },
    {
      label: 'Edit',
      submenu: [
        { role: 'undo' },
        { role: 'redo' },
        { type: 'separator' },
        { role: 'cut' },
        { role: 'copy' },
        { role: 'paste' },
        ...(isMac
          ? [
              { role: 'pasteAndMatchStyle' },
              { role: 'delete' },
              { role: 'selectAll' }
            ]
          : [{ role: 'delete' }, { type: 'separator' }, { role: 'selectAll' }])
      ]
    },
    {
      label: 'View',
      submenu: [
        { role: 'reload' },
        { role: 'forceReload' },
        { role: 'toggleDevTools' },
        { type: 'separator' },
        { role: 'resetZoom' },
        { role: 'zoomIn' },
        { role: 'zoomOut' },
        { type: 'separator' },
        { role: 'togglefullscreen' }
      ]
    },
    {
      label: 'Window',
      submenu: [
        { role: 'minimize' },
        { role: 'zoom' },
        ...(isMac
          ? [{ type: 'separator' }, { role: 'front' }, { type: 'separator' }, { role: 'window' }]
          : [{ role: 'close' }])
      ]
    }
  ];
  const menu = Menu.buildFromTemplate(template);
  Menu.setApplicationMenu(menu);
}

function isAllowedExternalUrl(rawUrl) {
  try {
    const parsed = new URL(rawUrl);
    return parsed.protocol === 'http:' || parsed.protocol === 'https:';
  } catch {
    return false;
  }
}

function isAllowedNavigationUrl(rawUrl) {
  try {
    const parsed = new URL(rawUrl);
    if (parsed.protocol === 'file:') return true;
    if (IS_DEV && parsed.origin === DEV_SERVER_ORIGIN) return true;
    return false;
  } catch {
    return false;
  }
}

function createWindow(target = null) {
  const botId = typeof target === 'string' ? target : target?.botId || null;
  const threadId = typeof target === 'object' && target ? target.threadId || null : null;
  const existingCount = BrowserWindow.getAllWindows().length;
  const saved = loadWindowState();
  const offset = existingCount > 0 ? Math.min(existingCount * 24, 120) : 0;

  const win = new BrowserWindow({
    width: saved.width,
    height: saved.height,
    x: Number.isFinite(saved.x) ? saved.x + offset : undefined,
    y: Number.isFinite(saved.y) ? saved.y + offset : undefined,
    minWidth: 780,
    minHeight: 540,
    title: APP_NAME,
    backgroundColor: '#0e0e0e',
    titleBarStyle: process.platform === 'darwin' ? 'hiddenInset' : 'default',
    trafficLightPosition: process.platform === 'darwin' ? { x: 16, y: 18 } : undefined,
    webPreferences: {
      preload: path.join(__dirname, 'preload.cjs'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
      webviewTag: true
    }
  });

  if (saved.isMaximized && existingCount === 0) {
    win.maximize();
  }

  let saveTimer = null;
  const scheduleSave = () => {
    if (saveTimer) clearTimeout(saveTimer);
    saveTimer = setTimeout(() => {
      saveTimer = null;
      saveWindowState(win, true);
    }, 250);
  };
  win.on('resize', scheduleSave);
  win.on('move', scheduleSave);
  win.on('close', () => {
    if (saveTimer) {
      clearTimeout(saveTimer);
      saveTimer = null;
    }
    saveWindowState(win, true);
  });

  win.on('app-command', (_event, cmd) => {
    if (win.isDestroyed()) return;
    if (cmd === 'browser-backward') {
      win.webContents.send('nav-command', 'back');
    } else if (cmd === 'browser-forward') {
      win.webContents.send('nav-command', 'forward');
    }
  });

  win.on('swipe', (_event, direction) => {
    if (win.isDestroyed()) return;
    if (direction === 'left') {
      win.webContents.send('nav-command', 'back');
    } else if (direction === 'right') {
      win.webContents.send('nav-command', 'forward');
    }
  });

  const queryObj = {};
  if (threadId) queryObj.threadId = threadId;
  else if (botId) queryObj.botId = botId;
  const hasQuery = Object.keys(queryObj).length > 0;

  if (IS_DEV) {
    const q = hasQuery ? `?${new URLSearchParams(queryObj).toString()}` : '';
    win.loadURL(`${DEV_SERVER_ORIGIN}/${q}`);
  } else {
    win.loadFile(path.join(__dirname, '..', 'dist', 'index.html'), {
      query: hasQuery ? queryObj : undefined
    });
  }

  win.webContents.on('will-attach-webview', (event, webPreferences, params) => {
    delete webPreferences.preload;
    delete webPreferences.preloadURL;
    webPreferences.nodeIntegration = false;
    webPreferences.contextIsolation = true;
    webPreferences.sandbox = true;
    webPreferences.webSecurity = true;

    const src = typeof params.src === 'string' ? params.src.trim() : '';
    if (src && src !== 'about:blank' && !isAllowedExternalUrl(src)) {
      event.preventDefault();
    }
  });

  win.webContents.setWindowOpenHandler(({ url }) => {
    if (isAllowedExternalUrl(url)) {
      shell.openExternal(url);
    }
    return { action: 'deny' };
  });

  win.webContents.on('will-navigate', (event, url) => {
    if (!isAllowedNavigationUrl(url)) {
      event.preventDefault();
      if (isAllowedExternalUrl(url)) {
        shell.openExternal(url);
      }
    }
  });

  return win;
}

ipcMain.handle('get-backend-url', () => BACKEND_URL);

ipcMain.handle('get-auth-token', () => AUTH_TOKEN);

ipcMain.handle('open-external', (_event, url) => {
  const raw = String(url || '').trim();
  if (!isAllowedExternalUrl(raw)) return false;
  shell.openExternal(raw);
  return true;
});

ipcMain.handle('open-rex-app', async () => {
  try {
    if (process.platform === 'darwin') {
      const rexAppPath = '/Applications/Rex.app';
      if (fs.existsSync(rexAppPath)) {
        const errMsg = await shell.openPath(rexAppPath);
        if (!errMsg) return true;
      }
      return await new Promise((resolve) => {
        const child = spawn('open', ['-a', 'Rex'], { stdio: 'ignore' });
        child.on('error', () => resolve(false));
        child.on('exit', (code) => resolve(code === 0));
      });
    }
    return false;
  } catch {
    return false;
  }
});

ipcMain.handle('open-new-window', (_event, target) => {
  createWindow(target || null);
  return true;
});

ipcMain.handle('copy-text', (_event, text) => {
  clipboard.writeText(String(text || ''));
  return true;
});

ipcMain.handle('notify', (_event, { title, body }) => {
  if (Notification.isSupported()) {
    new Notification({
      title: String(title || APP_NAME),
      body: String(body || '')
    }).show();
    return true;
  }
  return false;
});

ipcMain.handle('pick-files', async () => {
  const res = await dialog.showOpenDialog({
    properties: ['openFile', 'multiSelections'],
    filters: [
      { name: 'All Supported', extensions: ['png', 'jpg', 'jpeg', 'gif', 'webp', 'svg', 'pdf', 'txt', 'md', 'json', 'csv', 'ts', 'js', 'rs'] },
      { name: 'All Files', extensions: ['*'] }
    ]
  });
  if (res.canceled || !res.filePaths.length) return [];
  const mimeMap = {
    png: 'image/png',
    jpg: 'image/jpeg',
    jpeg: 'image/jpeg',
    gif: 'image/gif',
    webp: 'image/webp',
    svg: 'image/svg+xml',
    pdf: 'application/pdf',
    txt: 'text/plain',
    md: 'text/markdown',
    json: 'application/json',
    csv: 'text/csv',
    ts: 'text/typescript',
    js: 'text/javascript',
    rs: 'text/x-rust'
  };
  const results = [];
  for (const fp of res.filePaths) {
    const stat = await fs.promises.stat(fp);
    if (stat.size > MAX_PICK_FILE_BYTES) {
      throw new Error(`File "${path.basename(fp)}" exceeds the 25MB size limit.`);
    }
    const buf = await fs.promises.readFile(fp);
    const ext = path.extname(fp).slice(1).toLowerCase();
    results.push({
      name: path.basename(fp),
      mime: mimeMap[ext] || 'application/octet-stream',
      size: buf.length,
      base64: buf.toString('base64')
    });
  }
  return results;
});

ipcMain.handle('pick-directory', async () => {
  const res = await dialog.showOpenDialog({
    properties: ['openDirectory', 'createDirectory']
  });
  if (res.canceled || !res.filePaths.length) return null;
  return res.filePaths[0];
});

ipcMain.handle('get-app-version', () => app.getVersion());

ipcMain.handle('get-device-info', () => ({
  hostname: os.hostname(),
  platform: process.platform,
  arch: process.arch,
  osVersion: os.release()
}));

if (gotSingleInstanceLock) {
  app.on('second-instance', () => {
    const windows = BrowserWindow.getAllWindows();
    if (windows.length > 0) {
      const win = windows[0];
      if (win.isMinimized()) win.restore();
      win.focus();
    } else {
      createWindow();
    }
  });

  app.on('web-contents-created', (_event, contents) => {
    if (contents.getType() !== 'webview') return;
    contents.setWindowOpenHandler(({ url }) => {
      if (isAllowedExternalUrl(url)) {
        const host = contents.hostWebContents;
        if (host && !host.isDestroyed()) {
          host.send('viewer-open-url', url);
        } else {
          shell.openExternal(url);
        }
      }
      return { action: 'deny' };
    });
  });

  app.whenReady().then(async () => {
    buildApplicationMenu();
    try {
      await ensureBackend();
      createWindow();
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      console.error('Failed to start Clankers:', err);
      dialog.showErrorBox('Clankers Startup Error', `Failed to start the Clankers backend:\n\n${message}`);
      app.quit();
    }

    app.on('activate', () => {
      if (BrowserWindow.getAllWindows().length === 0) createWindow();
    });
  });
}

app.on('before-quit', (event) => {
  isQuitting = true;
  if (!backendProc || backendProc.exitCode !== null || backendProc.signalCode !== null) {
    backendProc = null;
    return;
  }
  if (isShuttingDownBackend) {
    event.preventDefault();
    return;
  }

  event.preventDefault();
  isShuttingDownBackend = true;
  const proc = backendProc;
  backendProc = null;

  let finished = false;
  const finishQuit = () => {
    if (finished) return;
    finished = true;
    clearTimeout(killTimer);
    app.quit();
  };

  proc.once('exit', finishQuit);

  const killTimer = setTimeout(() => {
    if (proc.exitCode === null && proc.signalCode === null) {
      try {
        proc.kill('SIGKILL');
      } catch {
        // ignore if already exited
      }
    }
    finishQuit();
  }, 2000);

  try {
    proc.kill('SIGTERM');
  } catch {
    finishQuit();
  }
});

app.on('window-all-closed', () => {
  if (process.platform !== 'darwin') {
    app.quit();
  }
});
