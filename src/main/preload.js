const { contextBridge, ipcRenderer, webUtils } = require('electron');

contextBridge.exposeInMainWorld('trayDock', {
  // Initial state & config
  getState: () => ipcRenderer.invoke('app:get-state'),
  updateConfig: (partial) => ipcRenderer.invoke('config:update', partial),
  pickRootFolder: () => ipcRenderer.invoke('dialog:pick-root-folder'),
  pinFolderDialog: () => ipcRenderer.invoke('dialog:pin-folder'),
  pinFolderPath: (folderPath) => ipcRenderer.invoke('folder:pin-path', folderPath),
  unpinFolder: (folderPath) => ipcRenderer.invoke('folder:unpin', folderPath),
  toggleHideFolder: (folderPath) => ipcRenderer.invoke('folder:toggle-hide', folderPath),
  reorderFolders: (orderedPaths) => ipcRenderer.invoke('folder:reorder', orderedPaths),
  updateFolderMeta: (folderPath, meta) => ipcRenderer.invoke('folder:update-meta', folderPath, meta),
  pickCustomIcon: (folderPath) => ipcRenderer.invoke('dialog:pick-custom-icon', folderPath),
  refreshAll: () => ipcRenderer.invoke('app:refresh'),

  // Dock interactions
  hoverFolder: (payload) => ipcRenderer.send('dock:hover-folder', payload),
  pressFolder: (folderPath) => ipcRenderer.send('dock:press-folder', folderPath),
  clickFolder: (payload) => ipcRenderer.send('dock:click-folder', payload),
  dockMouseEnter: () => ipcRenderer.send('dock:mouse-enter'),
  dockMouseLeave: () => ipcRenderer.send('dock:mouse-leave'),
  resizeDock: (size) => ipcRenderer.send('dock:resize', size),
  dragDockDelta: (delta) => ipcRenderer.send('dock:drag-delta', delta),
  dragDockEnd: () => ipcRenderer.send('dock:drag-end'),
  openSettings: () => ipcRenderer.send('app:open-settings'),
  openDockContextMenu: (folder) => ipcRenderer.send('dock:context-menu', folder),

  // Flyout interactions
  flyoutMouseEnter: () => ipcRenderer.send('flyout:mouse-enter'),
  flyoutMouseLeave: () => ipcRenderer.send('flyout:mouse-leave'),
  flyoutResize: (size) => ipcRenderer.send('flyout:resize', size),
  flyoutClose: () => ipcRenderer.send('flyout:close'),
  flyoutSetPinned: (pinned) => ipcRenderer.send('flyout:set-pinned', pinned),
  flyoutSetIgnoreMouse: (ignore) => ipcRenderer.send('flyout:set-ignore-mouse', ignore),
  flyoutCapsuleRect: (rect) => ipcRenderer.send('flyout:capsule-rect', rect),
  flyoutActivity: () => ipcRenderer.send('flyout:activity'),
  listFolder: (folderPath) => ipcRenderer.invoke('fs:list-folder', folderPath),
  getIcons: (items) => ipcRenderer.invoke('fs:get-icons', items),
  openItem: (itemPath) => ipcRenderer.invoke('item:open', itemPath),
  openInExplorer: (itemPath) => ipcRenderer.invoke('item:open-explorer', itemPath),
  showItemContextMenu: (item) => ipcRenderer.send('item:context-menu', item),
  createShortcutInFolder: (targetFolder, sourcePaths) =>
    ipcRenderer.invoke('fs:add-to-folder', targetFolder, sourcePaths),

  // Drag & drop path helper for Electron 32+
  getPathForFile: (file) => {
    try {
      return webUtils.getPathForFile(file);
    } catch {
      return file.path || '';
    }
  },

  // Events from main process
  onStateUpdated: (cb) => {
    const listener = (_, data) => cb(data);
    ipcRenderer.on('app:state-updated', listener);
    return () => ipcRenderer.removeListener('app:state-updated', listener);
  },
  onFlyoutShow: (cb) => {
    const listener = (_, data) => cb(data);
    ipcRenderer.on('flyout:show', listener);
    return () => ipcRenderer.removeListener('flyout:show', listener);
  },
  onFlyoutHide: (cb) => {
    const listener = () => cb();
    ipcRenderer.on('flyout:hide', listener);
    return () => ipcRenderer.removeListener('flyout:hide', listener);
  },
  onFlyoutPinChanged: (cb) => {
    const listener = (_, pinned) => cb(pinned);
    ipcRenderer.on('flyout:pin-changed', listener);
    return () => ipcRenderer.removeListener('flyout:pin-changed', listener);
  },
  onFlyoutLayoutUpdate: (cb) => {
    const listener = (_, layout) => cb(layout);
    ipcRenderer.on('flyout:layout-update', listener);
    return () => ipcRenderer.removeListener('flyout:layout-update', listener);
  },
  onActiveFolderChanged: (cb) => {
    const listener = (_, folderPath) => cb(folderPath);
    ipcRenderer.on('dock:active-folder', listener);
    return () => ipcRenderer.removeListener('dock:active-folder', listener);
  },
  onFocusFolderIcon: (cb) => {
    const listener = (_, folderPath) => cb(folderPath);
    ipcRenderer.on('settings:focus-folder-icon', listener);
    return () => ipcRenderer.removeListener('settings:focus-folder-icon', listener);
  }
});
