const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('clankers', {
  getBackendUrl: () => ipcRenderer.invoke('get-backend-url'),
  getAuthToken: () => ipcRenderer.invoke('get-auth-token'),
  openNewWindow: (botId) => ipcRenderer.invoke('open-new-window', botId),
  pickFiles: () => ipcRenderer.invoke('pick-files'),
  pickDirectory: () => ipcRenderer.invoke('pick-directory'),
  copyText: (text) => ipcRenderer.invoke('copy-text', text),
  notify: (title, body) => ipcRenderer.invoke('notify', { title, body }),
  getAppVersion: () => ipcRenderer.invoke('get-app-version'),
  getDeviceInfo: () => ipcRenderer.invoke('get-device-info'),
  onNavCommand: (callback) => {
    const handler = (_event, dir) => callback(dir);
    ipcRenderer.on('nav-command', handler);
    return () => ipcRenderer.removeListener('nav-command', handler);
  },
  platform: process.platform
});
