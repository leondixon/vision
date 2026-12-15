const { app, BrowserWindow, ipcMain, dialog, clipboard, shell, Notification, Menu, screen, nativeImage, nativeTheme } = require('electron');
const path = require('path');
const fs = require('fs');
const os = require('os');
const http = require('http');
const crypto = require('crypto');
const { spawn } = require('child_process');

const APP_NAME = 'Roger';
const BACKEND_PORT = Number(process.env.CLANKERS_PORT || 47821);
const BACKEND_URL = `http://127.0.0.1:${BACKEND_PORT}`;
const BACKEND_ORIGIN = new URL(BACKEND_URL).origin;
const IS_DEV = process.env.CLANKERS_DEV === '1';
const DEV_SERVER_ORIGIN = 'http://127.0.0.1:4000';
const AUTH_TOKEN = process.env.CLANKERS_AUTH_TOKEN || crypto.randomBytes(32).toString('hex');
const MAX_PICK_FILE_BYTES = 25 * 1024 * 1024; // 25MB
const MAX_BACKEND_RESTARTS = 3;

app.setName(APP_NAME);
// Preserve existing Clankers userData directory (settings.json, window-state.json, localStorage)
app.setPath('userData', path.join(app.getPath('appData'), 'Clankers'));

let cachedAppIcon;
function getAppIcon() {
  if (cachedAppIcon !== undefined) return cachedAppIcon;
  const icon = nativeImage.createFromPath(path.join(__dirname, 'icon.png'));
  cachedAppIcon = icon && !icon.isEmpty() ? icon : null;
  return cachedAppIcon;
}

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

function sendMenuCommand(cmd) {
  const win = BrowserWindow.getFocusedWindow() || BrowserWindow.getAllWindows()[0];
  if (win && !win.isDestroyed()) {
    if (win.isMinimized()) win.restore();
    if (!win.isFocused()) win.focus();
    win.webContents.send('menu-command', cmd);
  } else if (cmd === 'new-chat') {
    createWindow();
  }
}

function showKeyboardShortcutsDialog() {
  const mod = process.platform === 'darwin' ? '⌘' : 'Ctrl+';
  const win = BrowserWindow.getFocusedWindow() || undefined;
  const detail = [
    `${mod}N — New Chat`,
    `${mod}Shift+N — New Window`,
    `${mod}K — Search`,
    `${mod}, — Settings`,
    `${mod}B — Toggle Sidebar`,
    `${mod}\\ — Toggle Right Panel`,
    `${mod}. — Stop Generation`
  ].join('\n');
  const opts = {
    type: 'info',
    title: `${APP_NAME} Keyboard Shortcuts`,
    message: 'Keyboard Shortcuts',
    detail,
    buttons: ['OK']
  };
  if (win) dialog.showMessageBox(win, opts);
  else dialog.showMessageBox(opts);
}

function buildApplicationMenu() {
  const isMac = process.platform === 'darwin';
  const showDevItems = IS_DEV && !app.isPackaged;
  const template = [
    ...(isMac
      ? [
          {
            label: APP_NAME,
            submenu: [
              { role: 'about' },
              { type: 'separator' },
              {
                label: 'Settings…',
                accelerator: 'CmdOrCtrl+,',
                click: () => sendMenuCommand('settings')
              },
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
          label: 'New Chat',
          accelerator: 'CmdOrCtrl+N',
          click: () => sendMenuCommand('new-chat')
        },
        {
          label: 'New Window',
          accelerator: 'CmdOrCtrl+Shift+N',
          click: () => createWindow()
        },
        ...(!isMac
          ? [
              { type: 'separator' },
              {
                label: 'Settings…',
                accelerator: 'CmdOrCtrl+,',
                click: () => sendMenuCommand('settings')
              }
            ]
          : []),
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
          : [{ role: 'delete' }, { type: 'separator' }, { role: 'selectAll' }]),
        { type: 'separator' },
        {
          label: 'Search…',
          accelerator: 'CmdOrCtrl+K',
          click: () => sendMenuCommand('search')
        }
      ]
    },
    {
      label: 'View',
      submenu: [
        {
          label: 'Toggle Sidebar',
          accelerator: 'CmdOrCtrl+B',
          click: () => sendMenuCommand('toggle-sidebar')
        },
        {
          label: 'Toggle Right Panel',
          accelerator: 'CmdOrCtrl+\\',
          click: () => sendMenuCommand('toggle-panel')
        },
        {
          label: 'Stop Generation',
          accelerator: 'CmdOrCtrl+.',
          click: () => sendMenuCommand('stop-generation')
        },
        { type: 'separator' },
        ...(showDevItems
          ? [
              { role: 'reload' },
              { role: 'forceReload' },
              { role: 'toggleDevTools' },
              { type: 'separator' }
            ]
          : []),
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
    },
    {
      role: 'help',
      submenu: [
        {
          label: 'Keyboard Shortcuts',
          click: () => showKeyboardShortcutsDialog()
        },
        ...(!isMac
          ? [
              { type: 'separator' },
              {
                label: `About ${APP_NAME}`,
                click: () => {
                  const win = BrowserWindow.getFocusedWindow() || undefined;
                  const opts = {
                    type: 'info',
                    title: `About ${APP_NAME}`,
                    message: APP_NAME,
                    detail: `Version ${app.getVersion()}`,
                    buttons: ['OK']
                  };
                  if (win) dialog.showMessageBox(win, opts);
                  else dialog.showMessageBox(opts);
                }
              }
            ]
          : [])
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

  const appIcon = getAppIcon();
  const isDark = nativeTheme.shouldUseDarkColors;
  const bgColor = isDark ? '#08090a' : '#f4f5f7';
  const isMac = process.platform === 'darwin';
  const isWin = process.platform === 'win32';

  const win = new BrowserWindow({
    width: saved.width,
    height: saved.height,
    x: Number.isFinite(saved.x) ? saved.x + offset : undefined,
    y: Number.isFinite(saved.y) ? saved.y + offset : undefined,
    minWidth: 780,
    minHeight: 540,
    title: APP_NAME,
    ...(appIcon ? { icon: appIcon } : {}),
    backgroundColor: bgColor,
    titleBarStyle: isMac ? 'hiddenInset' : isWin ? 'hidden' : 'default',
    ...(isMac ? { trafficLightPosition: { x: 16, y: 16 } } : {}),
    ...(isWin
      ? {
          titleBarOverlay: {
            color: bgColor,
            symbolColor: isDark ? '#eef0f2' : '#17181c',
            height: 44
          }
        }
      : {}),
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

ipcMain.handle('open-new-window', (_event, target) => {
  createWindow(target || null);
  return true;
});

ipcMain.handle('copy-text', (_event, text) => {
  clipboard.writeText(String(text || ''));
  return true;
});

function resolveLocalAttachmentUrl(rawUrl) {
  if (typeof rawUrl !== 'string') return null;
  const trimmed = rawUrl.trim();
  if (!trimmed || trimmed.includes('\\') || trimmed.startsWith('//')) return null;

  let parsed;
  try {
    if (trimmed.startsWith('/')) {
      parsed = new URL(trimmed, BACKEND_URL);
    } else {
      parsed = new URL(trimmed);
    }
  } catch {
    return null;
  }

  if (parsed.origin !== BACKEND_ORIGIN) return null;

  const chatFileMatch = parsed.pathname.match(/^\/api\/chats\/([^/]+)\/files\/raw$/);
  if (chatFileMatch) {
    const chatId = chatFileMatch[1];
    const filePath = parsed.searchParams.get('path');
    if (!chatId || !filePath || filePath.includes('\0')) return null;
    const cleanUrl = new URL(`/api/chats/${encodeURIComponent(chatId)}/files/raw`, BACKEND_URL);
    cleanUrl.searchParams.set('path', filePath);
    return cleanUrl;
  }

  if (!parsed.pathname.startsWith('/api/attachments/')) return null;
  const relName = parsed.pathname.slice('/api/attachments/'.length);
  if (!relName || relName.includes('/')) return null;
  let decodedName;
  try {
    decodedName = decodeURIComponent(relName);
  } catch {
    return null;
  }
  if (
    !decodedName ||
    decodedName.length > 200 ||
    decodedName.startsWith('.') ||
    decodedName.includes('..') ||
    decodedName.includes('/') ||
    decodedName.includes('\\')
  ) {
    return null;
  }

  return new URL(`/api/attachments/${encodeURIComponent(decodedName)}`, BACKEND_URL);
}

function sanitizeSaveFilename(filename, fallback = 'attachment') {
  const raw = typeof filename === 'string' ? filename : '';
  const base = path.basename(raw.replace(/\\/g, '/'));
  const cleaned = base.replace(/[\x00-\x1f\x7f]/g, '').replace(/^\.+/, '').trim();
  return cleaned || fallback;
}

function fetchLocalBackendBuffer(targetUrl) {
  return new Promise((resolve, reject) => {
    let settled = false;
    const finish = (err, val) => {
      if (settled) return;
      settled = true;
      if (err) reject(err);
      else resolve(val);
    };

    const headers = {};
    if (AUTH_TOKEN) {
      headers['Authorization'] = `Bearer ${AUTH_TOKEN}`;
    }

    const req = http.request(
      {
        hostname: targetUrl.hostname,
        port: targetUrl.port,
        path: `${targetUrl.pathname}${targetUrl.search}`,
        method: 'GET',
        headers
      },
      (res) => {
        if (!res.statusCode || res.statusCode < 200 || res.statusCode >= 300) {
          res.resume();
          finish(new Error(`Failed to fetch attachment (HTTP ${res.statusCode || 500})`));
          return;
        }
        const chunks = [];
        let totalBytes = 0;
        res.on('data', (chunk) => {
          totalBytes += chunk.length;
          if (totalBytes > MAX_PICK_FILE_BYTES) {
            req.destroy();
            finish(new Error('Attachment exceeds maximum allowed size'));
            return;
          }
          chunks.push(chunk);
        });
        res.on('error', (err) => finish(err));
        res.on('end', () => finish(null, Buffer.concat(chunks)));
      }
    );

    req.setTimeout(15000, () => {
      req.destroy();
      finish(new Error('Timed out fetching attachment from local backend'));
    });
    req.on('error', (err) => finish(err));
    req.end();
  });
}

ipcMain.handle('save-attachment', async (event, opts) => {
  try {
    const url = opts && typeof opts === 'object' ? opts.url : undefined;
    const filename = opts && typeof opts === 'object' ? opts.filename : undefined;
    const targetUrl = resolveLocalAttachmentUrl(url);
    if (!targetUrl) {
      return { saved: false, error: 'Invalid or disallowed attachment URL' };
    }

    const buffer = await fetchLocalBackendBuffer(targetUrl);
    const fallbackName = path.basename(targetUrl.pathname) || 'attachment';
    const safeName = sanitizeSaveFilename(filename, fallbackName);
    const defaultPath = path.join(app.getPath('downloads'), safeName);

    const win = BrowserWindow.fromWebContents(event.sender) || BrowserWindow.getFocusedWindow() || undefined;
    const dialogOpts = { defaultPath };
    const res = win
      ? await dialog.showSaveDialog(win, dialogOpts)
      : await dialog.showSaveDialog(dialogOpts);
    if (res.canceled || !res.filePath) {
      return { saved: false, canceled: true };
    }

    await fs.promises.writeFile(res.filePath, buffer);
    return { saved: true, path: res.filePath };
  } catch (err) {
    return {
      saved: false,
      error: err instanceof Error ? err.message : String(err)
    };
  }
});

ipcMain.handle('show-item-in-folder', (_event, filePath) => {
  if (typeof filePath === 'string' && filePath.trim()) {
    shell.showItemInFolder(filePath);
  }
});

ipcMain.handle('open-path', async (_event, filePath) => {
  if (typeof filePath !== 'string' || !filePath.trim()) {
    return { opened: false, error: 'Missing file path' };
  }
  const err = await shell.openPath(filePath);
  return err ? { opened: false, error: err } : { opened: true };
});

ipcMain.handle('copy-image-from-url', async (_event, url) => {
  try {
    const targetUrl = resolveLocalAttachmentUrl(url);
    if (!targetUrl) {
      return { copied: false, error: 'Invalid or disallowed image URL' };
    }

    const buffer = await fetchLocalBackendBuffer(targetUrl);
    const img = nativeImage.createFromBuffer(buffer);
    if (img.isEmpty()) {
      return { copied: false, error: 'Unsupported or invalid image data' };
    }
    clipboard.writeImage(img);
    return { copied: true };
  } catch (err) {
    return {
      copied: false,
      error: err instanceof Error ? err.message : String(err)
    };
  }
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

const MIME_BY_EXT = {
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
  rs: 'text/x-rust',
  py: 'text/x-python',
  go: 'text/x-go',
  html: 'text/html',
  css: 'text/css',
  yaml: 'text/yaml',
  yml: 'text/yaml',
  toml: 'text/toml',
  xml: 'application/xml',
  log: 'text/plain',
  sh: 'text/x-shellscript',
  zip: 'application/zip'
};

const PICKED_FILE_TTL_MS = 5 * 60 * 1000;
const pickedFileAllowlist = new Map();

function prunePickedFileAllowlist() {
  const now = Date.now();
  for (const [token, entry] of pickedFileAllowlist.entries()) {
    if (entry.expiresAt <= now) {
      pickedFileAllowlist.delete(token);
    }
  }
}

function resolveMimeForPath(fp) {
  const ext = path.extname(fp).slice(1).toLowerCase();
  return MIME_BY_EXT[ext] || 'application/octet-stream';
}

function uploadLocalFileToBackend(filePath, name, mime, size) {
  return new Promise((resolve, reject) => {
    let settled = false;
    const finish = (err, val) => {
      if (settled) return;
      settled = true;
      if (err) reject(err);
      else resolve(val);
    };

    const target = new URL(
      `/api/attachments/raw?name=${encodeURIComponent(name)}&mime=${encodeURIComponent(mime)}`,
      BACKEND_URL
    );

    const headers = {
      'Content-Type': 'application/octet-stream',
      'Content-Length': String(size)
    };
    if (AUTH_TOKEN) {
      headers['Authorization'] = `Bearer ${AUTH_TOKEN}`;
    }

    const req = http.request(
      {
        hostname: target.hostname,
        port: target.port,
        path: `${target.pathname}${target.search}`,
        method: 'POST',
        headers
      },
      (res) => {
        const chunks = [];
        res.on('data', (chunk) => chunks.push(chunk));
        res.on('error', (err) => finish(err));
        res.on('end', () => {
          const rawBody = Buffer.concat(chunks).toString('utf8');
          if (res.statusCode && res.statusCode >= 200 && res.statusCode < 300) {
            try {
              finish(null, JSON.parse(rawBody));
            } catch (err) {
              finish(new Error(`Invalid upload response: ${err.message}`));
            }
          } else {
            let msg = `Upload failed (${res.statusCode || 500})`;
            try {
              const parsed = JSON.parse(rawBody);
              if (parsed?.error) msg = parsed.error;
            } catch {
              // ignore non-JSON error body
            }
            finish(new Error(msg));
          }
        });
      }
    );

    req.on('error', (err) => finish(err));

    const stream = fs.createReadStream(filePath);
    stream.on('error', (err) => {
      req.destroy();
      finish(err);
    });
    stream.pipe(req);
  });
}

ipcMain.handle('pick-file-refs', async () => {
  prunePickedFileAllowlist();
  const res = await dialog.showOpenDialog({
    properties: ['openFile', 'multiSelections']
  });
  if (res.canceled || !res.filePaths.length) return [];

  const refs = await Promise.all(
    res.filePaths.map(async (fp) => {
      const stat = await fs.promises.stat(fp);
      const name = path.basename(fp);
      if (stat.size > MAX_PICK_FILE_BYTES) {
        throw new Error(`File "${name}" exceeds the 25MB size limit.`);
      }
      const mime = resolveMimeForPath(fp);
      const token = crypto.randomUUID();
      pickedFileAllowlist.set(token, {
        filePath: fp,
        name,
        mime,
        size: stat.size,
        expiresAt: Date.now() + PICKED_FILE_TTL_MS
      });
      return {
        token,
        name,
        mime,
        size: stat.size,
        isImage: mime.startsWith('image/')
      };
    })
  );
  return refs;
});

ipcMain.handle('upload-picked-file', async (_event, token) => {
  const key = String(token || '');
  const entry = pickedFileAllowlist.get(key);
  pickedFileAllowlist.delete(key);
  if (!entry || entry.expiresAt <= Date.now()) {
    throw new Error('Selected file reference expired or invalid.');
  }
  return uploadLocalFileToBackend(entry.filePath, entry.name, entry.mime, entry.size);
});

ipcMain.handle('pick-files', async () => {
  const res = await dialog.showOpenDialog({
    properties: ['openFile', 'multiSelections']
  });
  if (res.canceled || !res.filePaths.length) return [];
  return Promise.all(
    res.filePaths.map(async (fp) => {
      const stat = await fs.promises.stat(fp);
      if (stat.size > MAX_PICK_FILE_BYTES) {
        throw new Error(`File "${path.basename(fp)}" exceeds the 25MB size limit.`);
      }
      const buf = await fs.promises.readFile(fp);
      return {
        name: path.basename(fp),
        mime: resolveMimeForPath(fp),
        size: buf.length,
        base64: buf.toString('base64')
      };
    })
  );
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
    if (process.platform === 'darwin' && app.dock) {
      const appIcon = getAppIcon();
      if (appIcon) {
        app.dock.setIcon(appIcon);
      }
    }
    buildApplicationMenu();
    nativeTheme.on('updated', () => {
      const dark = nativeTheme.shouldUseDarkColors;
      const nextBg = dark ? '#08090a' : '#f4f5f7';
      for (const win of BrowserWindow.getAllWindows()) {
        if (win.isDestroyed()) continue;
        win.setBackgroundColor(nextBg);
        if (process.platform === 'win32' && typeof win.setTitleBarOverlay === 'function') {
          win.setTitleBarOverlay({
            color: nextBg,
            symbolColor: dark ? '#eef0f2' : '#17181c',
            height: 44
          });
        }
      }
    });
    try {
      await ensureBackend();
      createWindow();
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      console.error('Failed to start Roger:', err);
      dialog.showErrorBox('Roger Startup Error', `Failed to start the Roger backend:\n\n${message}`);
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
