const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('clankers', {
  isElectron: true,
  getBackendUrl: () => ipcRenderer.invoke('get-backend-url'),
  getAuthToken: () => ipcRenderer.invoke('get-auth-token'),
  openExternal: (url) => ipcRenderer.invoke('open-external', url),
  openRexApp: () => ipcRenderer.invoke('open-rex-app'),
  openNewWindow: (target) => ipcRenderer.invoke('open-new-window', target),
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
  onViewerOpenUrl: (callback) => {
    const handler = (_event, url) => callback(url);
    ipcRenderer.on('viewer-open-url', handler);
    return () => ipcRenderer.removeListener('viewer-open-url', handler);
  },
  platform: process.platform
});
