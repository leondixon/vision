const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('clankers', {
  getBackendUrl: () => ipcRenderer.invoke('get-backend-url'),
  openNewWindow: (botId) => ipcRenderer.invoke('open-new-window', botId),
  pickFiles: () => ipcRenderer.invoke('pick-files'),
  copyText: (text) => ipcRenderer.invoke('copy-text', text),
  platform: process.platform
});
