const { app, BrowserWindow, ipcMain, dialog, clipboard, shell } = require('electron');
const path = require('path');
const fs = require('fs');
const http = require('http');
const { spawn } = require('child_process');

const BACKEND_PORT = Number(process.env.CLANKERS_PORT || 47821);
const BACKEND_URL = `http://127.0.0.1:${BACKEND_PORT}`;
const IS_DEV = process.env.CLANKERS_DEV === '1';

let backendProc = null;

function findBackendBinary() {
  const root = path.resolve(__dirname, '..');
  const candidates = [
    path.join(root, 'backend', 'target', 'release', 'clankers-backend'),
    path.join(root, 'backend', 'target', 'debug', 'clankers-backend')
  ];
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
    req.setTimeout(500, () => {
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
  backendProc = spawn(bin, [], {
    env: { ...process.env, CLANKERS_PORT: String(BACKEND_PORT) },
    stdio: ['ignore', 'pipe', 'pipe']
  });
  backendProc.stdout.on('data', (d) => process.stdout.write(`[rust] ${d}`));
  backendProc.stderr.on('data', (d) => process.stderr.write(`[rust] ${d}`));

  for (let i = 0; i < 60; i++) {
    if (await checkHealth()) return;
    await new Promise((r) => setTimeout(r, 150));
  }
  throw new Error('Timed out waiting for Rust backend to start');
}

function createWindow(botId = null) {
  const win = new BrowserWindow({
    width: 1040,
    height: 760,
    minWidth: 780,
    minHeight: 540,
    title: 'Grok Bot',
    backgroundColor: '#0e0e0e',
    titleBarStyle: process.platform === 'darwin' ? 'hiddenInset' : 'default',
    trafficLightPosition: process.platform === 'darwin' ? { x: 16, y: 18 } : undefined,
    webPreferences: {
      preload: path.join(__dirname, 'preload.cjs'),
      contextIsolation: true,
      nodeIntegration: false
    }
  });

  if (IS_DEV) {
    const q = botId ? `?botId=${encodeURIComponent(botId)}` : '';
    win.loadURL(`http://127.0.0.1:5173/${q}`);
  } else {
    win.loadFile(path.join(__dirname, '..', 'dist', 'index.html'), {
      query: botId ? { botId } : undefined
    });
  }

  win.webContents.setWindowOpenHandler(({ url }) => {
    shell.openExternal(url);
    return { action: 'deny' };
  });

  return win;
}

ipcMain.handle('get-backend-url', () => BACKEND_URL);

ipcMain.handle('open-new-window', (_event, botId) => {
  createWindow(botId || null);
  return true;
});

ipcMain.handle('copy-text', (_event, text) => {
  clipboard.writeText(String(text || ''));
  return true;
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
    csv: 'text/csv'
  };
  return res.filePaths.map((fp) => {
    const buf = fs.readFileSync(fp);
    const ext = path.extname(fp).slice(1).toLowerCase();
    return {
      name: path.basename(fp),
      mime: mimeMap[ext] || 'application/octet-stream',
      size: buf.length,
      base64: buf.toString('base64')
    };
  });
});

app.whenReady().then(async () => {
  app.setName('Grok Bot');
  try {
    await ensureBackend();
    createWindow();
  } catch (err) {
    console.error('Failed to start Clankers:', err);
    app.quit();
  }

  app.on('activate', () => {
    if (BrowserWindow.getAllWindows().length === 0) createWindow();
  });
});

app.on('before-quit', () => {
  if (backendProc && !backendProc.killed) {
    backendProc.kill('SIGTERM');
    backendProc = null;
  }
});

app.on('window-all-closed', () => {
  if (process.platform !== 'darwin') {
    app.quit();
  }
});
