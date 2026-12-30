const fs = require('fs');
const path = require('path');
const { execFile } = require('child_process');
const {
  app,
  BrowserWindow,
  ipcMain,
  shell,
  dialog,
  Menu,
  Tray,
  screen,
  clipboard,
  nativeImage
} = require('electron');

const { ConfigStore } = require('./config');
const {
  resolveDockEdge,
  detectTaskbarEdge,
  getTaskbarRect,
  computeDockBounds,
  computeFlyoutBounds
} = require('./taskbar');
const {
  getDockFolders,
  listFolderEntries,
  getNativeIcon,
  clearIconCache,
  ensureIconWorker,
  setGlobalMouseDownHandler,
  embedAsTaskbarChild,
  hardenOverlayWindow,
  startDockZOrderHook,
  checkAndRaiseAboveTaskbar,
  getForegroundState,
  prepareDockClick,
  raiseWindowNoActivate,
  shutdownIconWorker,
  normalizePath
} = require('./fsService');

// Windows: avoid stale native captions on transparent overlays when the app loses focus.
// Electron 35 must select software rendering before the ready event.
if (process.platform === 'win32') {
  app.disableHardwareAcceleration();
}

// Prevent multiple instances
const gotLock = app.requestSingleInstanceLock();
if (!gotLock) {
  app.quit();
}

let configStore;
let dockWindow = null;
let flyoutWindow = null;
let settingsWindow = null;
let tray = null;
let rootWatcher = null;

// Runtime state
let currentEdge = 'left';
let dockDesiredSize = { width: 48, height: 300 };
let dockEmbeddedInTray = false;
let dockReady = false;
let dockParentUpdate = Promise.resolve();
let dockScreenBounds = null;
let activeFolder = null; // { path, name, anchorRect }
let lastAnchorY = null;
let flyoutCapsuleLocalRect = null; // { x, y, width, height } relative to flyoutWindow
let flyoutPinned = false;
let hideAnimTimer = null;
let isMouseInDock = false;
let isMouseInFlyout = false;
let isContextMenuOpen = false;
let hoverOpenTimer = null;
let preparedDockClick = null;
let pendingDockClick = null;
let dockAction = 0;
let hoverCloseTimer = null;
let pinnedIdleTimer = null;
let dragStartOffset = null;
const PINNED_IDLE_MS = 15000;

function createTrayIcon() {
  const iconPath = path.join(__dirname, '../assets/tray-icon.png');
  return nativeImage.createFromPath(iconPath);
}

function getFullState() {
  const config = configStore.get();
  currentEdge = resolveDockEdge(config.dockEdge);
  const folders = getDockFolders(config);
  return {
    config,
    edge: currentEdge,
    detectedTaskbarEdge: detectTaskbarEdge(),
    folders
  };
}

function broadcastState() {
  const state = getFullState();
  if (dockWindow && !dockWindow.isDestroyed()) {
    dockWindow.webContents.send('app:state-updated', state);
  }
  if (settingsWindow && !settingsWindow.isDestroyed()) {
    settingsWindow.webContents.send('app:state-updated', state);
  }
  repositionDock();
}

function getDockScreenBounds() {
  if (!dockWindow || dockWindow.isDestroyed()) return { x: 0, y: 0, width: 48, height: 300 };
  // Electron and Win32 may report different coordinate spaces for a child HWND.
  return dockEmbeddedInTray && dockScreenBounds ? dockScreenBounds : dockWindow.getBounds();
}

function repositionDock() {
  if (!dockWindow || dockWindow.isDestroyed()) return;
  const config = configStore.get();
  currentEdge = resolveDockEdge(config.dockEdge);
  const embed = config.embedInTaskbar !== false;
  const bounds = computeDockBounds({
    edge: currentEdge,
    width: dockDesiredSize.width,
    height: dockDesiredSize.height,
    offset: config.dockOffset,
    gap: config.dockGap ?? 6,
    embedInTaskbar: embed
  });
  dockScreenBounds = bounds;
  if (dockEmbeddedInTray) {
    const tb = getTaskbarRect(currentEdge);
    dockWindow.setBounds(
      { x: bounds.x - tb.x, y: bounds.y - tb.y, width: bounds.width, height: bounds.height },
      false
    );
  } else {
    dockWindow.setBounds(bounds, false);
  }
}

function setupRootWatcher() {
  if (rootWatcher) {
    try { rootWatcher.close(); } catch {}
    rootWatcher = null;
  }
  const root = configStore.get().rootFolder;
  if (root && fs.existsSync(root)) {
    try {
      let debounce = null;
      rootWatcher = fs.watch(root, () => {
        clearTimeout(debounce);
        debounce = setTimeout(() => {
          broadcastState();
        }, 300);
      });
    } catch (err) {
      console.error('Failed to watch rootFolder:', err);
    }
  }
}

function getWinHwnd(win) {
  const buf = win.getNativeWindowHandle();
  return buf.length >= 8 ? buf.readBigUInt64LE(0) : BigInt(buf.readUInt32LE(0));
}

// Serialize reparenting across startup, settings changes and taskbar moves.
function syncDockParent() {
  const win = dockWindow;
  dockParentUpdate = dockParentUpdate.then(async () => {
    if (!dockReady || !win || win !== dockWindow || win.isDestroyed()) return;
    const config = configStore.get();
    const edge = resolveDockEdge(config.dockEdge);
    const embed = config.embedInTaskbar !== false && edge === detectTaskbarEdge();
    if (embed === dockEmbeddedInTray) return;
    const changed = await embedAsTaskbarChild(getWinHwnd(win), embed);
    if (win !== dockWindow || win.isDestroyed()) return;
    if (changed) {
      dockEmbeddedInTray = embed;
      if (!embed) {
        win.setAlwaysOnTop(config.alwaysOnTop, config.alwaysOnTop ? 'pop-up-menu' : 'normal');
      }
    } else {
      console.warn('TrayDock: could not change taskbar parent, keeping previous placement');
    }
    repositionDock();
    win.webContents.invalidate();
  }).catch(err => console.error('TrayDock: taskbar attachment failed', err));
  return dockParentUpdate;
}

async function createDockWindow() {
  const config = configStore.get();
  currentEdge = resolveDockEdge(config.dockEdge);
  const initialBounds = computeDockBounds({
    edge: currentEdge,
    width: dockDesiredSize.width,
    height: dockDesiredSize.height,
    offset: config.dockOffset,
    gap: config.dockGap ?? 6,
    embedInTaskbar: config.embedInTaskbar !== false
  });

  dockWindow = new BrowserWindow({
    ...initialBounds,
    minWidth: 1,
    minHeight: 1,
    title: '',
    frame: false,
    thickFrame: false,
    transparent: true,
    resizable: false,
    movable: false,
    minimizable: false,
    maximizable: false,
    fullscreenable: false,
    skipTaskbar: true,
    alwaysOnTop: true,
    hasShadow: false,
    focusable: false,
    show: false,
    webPreferences: {
      preload: path.join(__dirname, 'preload.js'),
      contextIsolation: true,
      nodeIntegration: false
    }
  });

  dockWindow.setAlwaysOnTop(true, 'pop-up-menu');

  // Set the native parent before Chromium paints its first layered frame.
  const win = dockWindow;
  const hwnd = getWinHwnd(win);
  await hardenOverlayWindow(hwnd, true);
  if (win.isDestroyed()) return;
  dockReady = true;
  await syncDockParent();
  if (win.isDestroyed()) return;
  win.once('ready-to-show', () => {
    repositionDock();
    win.showInactive();
    startDockZOrderHook(hwnd);
  });
  win.on('closed', () => {
    dockWindow = null;
    dockReady = false;
    dockEmbeddedInTray = false;
    dockScreenBounds = null;
  });
  await win.loadFile(path.join(__dirname, '../renderer/dock.html'));
}

function createFlyoutWindow() {
  flyoutWindow = new BrowserWindow({
    width: 148,
    height: 700,
    x: -2000,
    y: -2000,
    title: '',
    frame: false,
    transparent: true,
    resizable: false,
    movable: false,
    minimizable: false,
    maximizable: false,
    fullscreenable: false,
    skipTaskbar: true,
    alwaysOnTop: true,
    hasShadow: false,
    show: false,
    webPreferences: {
      preload: path.join(__dirname, 'preload.js'),
      contextIsolation: true,
      nodeIntegration: false
    }
  });

  flyoutWindow.setAlwaysOnTop(true, 'pop-up-menu');
  flyoutWindow.loadFile(path.join(__dirname, '../renderer/flyout.html'));
  flyoutWindow.once('ready-to-show', () => {
    hardenOverlayWindow(getWinHwnd(flyoutWindow), false);
  });

  flyoutWindow.on('blur', () => {
    if (!flyoutPinned && !isContextMenuOpen && !isMouseInDock && !isMouseInFlyout) {
      scheduleHideFlyout(120);
    }
  });

  flyoutWindow.on('closed', () => {
    flyoutWindow = null;
  });
}

function createSettingsWindow() {
  if (settingsWindow && !settingsWindow.isDestroyed()) {
    settingsWindow.show();
    settingsWindow.focus();
    return;
  }

  settingsWindow = new BrowserWindow({
    width: 940,
    height: 740,
    minWidth: 700,
    minHeight: 520,
    frame: false,
    transparent: false,
    backgroundColor: '#111318',
    titleBarStyle: 'hidden',
    titleBarOverlay: {
      color: '#111318',
      symbolColor: '#e3e2e6',
      height: 44
    },
    show: false,
    webPreferences: {
      preload: path.join(__dirname, 'preload.js'),
      contextIsolation: true,
      nodeIntegration: false
    }
  });

  settingsWindow.loadFile(path.join(__dirname, '../renderer/settings.html'));
  settingsWindow.once('ready-to-show', () => {
    settingsWindow.show();
  });

  settingsWindow.on('closed', () => {
    settingsWindow = null;
    if (dockWindow && !dockWindow.isDestroyed() && !dockEmbeddedInTray) {
      hardenOverlayWindow(getWinHwnd(dockWindow), true);
    }
  });
}

function isPointInRect(pt, rect, pad = 4) {
  return (
    pt.x >= rect.x - pad &&
    pt.x <= rect.x + rect.width + pad &&
    pt.y >= rect.y - pad &&
    pt.y <= rect.y + rect.height + pad
  );
}

function resetPinnedIdleTimer() {
  if (pinnedIdleTimer) {
    clearTimeout(pinnedIdleTimer);
    pinnedIdleTimer = null;
  }
  if (!flyoutPinned) return;
  pinnedIdleTimer = setTimeout(() => {
    if (flyoutPinned && !isContextMenuOpen) {
      hideFlyoutNow();
    }
  }, PINNED_IDLE_MS);
}

function cancelCloseTimer() {
  if (hoverCloseTimer) {
    clearTimeout(hoverCloseTimer);
    hoverCloseTimer = null;
  }
}

function getFlyoutCapsuleScreenRect() {
  if (!flyoutWindow || flyoutWindow.isDestroyed() || !flyoutWindow.isVisible()) return null;
  const wb = flyoutWindow.getBounds();
  if (flyoutCapsuleLocalRect && flyoutCapsuleLocalRect.width > 10 && flyoutCapsuleLocalRect.height > 10) {
    return {
      x: wb.x + flyoutCapsuleLocalRect.x,
      y: wb.y + flyoutCapsuleLocalRect.y,
      width: flyoutCapsuleLocalRect.width,
      height: flyoutCapsuleLocalRect.height
    };
  }
  return wb;
}

function scheduleHideFlyout(customDelay) {
  if (!activeFolder || pendingDockClick || flyoutPinned) return;
  cancelCloseTimer();
  const delay = customDelay ?? configStore.get().hoverCloseDelay ?? 260;
  hoverCloseTimer = setTimeout(() => {
    if (flyoutPinned || isContextMenuOpen) return;
    const pt = screen.getCursorScreenPoint();
    const inDock = dockWindow && !dockWindow.isDestroyed() && isPointInRect(pt, getDockScreenBounds(), 6);
    const capsuleRect = getFlyoutCapsuleScreenRect();
    const inCapsule = capsuleRect ? isPointInRect(pt, capsuleRect, 6) : false;
    if (inDock || inCapsule) {
      return;
    }
    hideFlyoutNow();
  }, delay);
}

function hideFlyoutNow() {
  preparedDockClick = null;
  pendingDockClick = null;
  dockAction++;
  cancelCloseTimer();
  if (pinnedIdleTimer) {
    clearTimeout(pinnedIdleTimer);
    pinnedIdleTimer = null;
  }
  if (hoverOpenTimer) {
    clearTimeout(hoverOpenTimer);
    hoverOpenTimer = null;
  }
  flyoutPinned = false;
  activeFolder = null;
  lastAnchorY = null;
  flyoutCapsuleLocalRect = null;
  isMouseInFlyout = false;
  if (dockWindow && !dockWindow.isDestroyed()) {
    dockWindow.webContents.send('dock:active-folder', null);
  }
    if (flyoutWindow && !flyoutWindow.isDestroyed() && flyoutWindow.isVisible()) {
      flyoutWindow.webContents.send('flyout:hide');
      clearTimeout(hideAnimTimer);
      hideAnimTimer = setTimeout(() => {
        if (!activeFolder && flyoutWindow && !flyoutWindow.isDestroyed() && flyoutWindow.isVisible()) {
          flyoutWindow.hide();
        }
      }, 210);
    }
}

function showFlyoutForFolder(payload, pinned = false, preparedEntries = null) {
  if (!dockWindow || dockWindow.isDestroyed() || !flyoutWindow || flyoutWindow.isDestroyed()) return;
  clearTimeout(hideAnimTimer);
  const config = configStore.get();
  const dockBounds = getDockScreenBounds();
  const screenAnchor = {
    x: dockBounds.x + payload.rect.x,
    y: dockBounds.y + payload.rect.y,
    width: payload.rect.width,
    height: payload.rect.height
  };

  const isSwitching = !!(flyoutWindow.isVisible() && activeFolder && activeFolder.path !== payload.path);
  const direction =
    isSwitching && lastAnchorY !== null
      ? screenAnchor.y > lastAnchorY
        ? 1
        : screenAnchor.y < lastAnchorY
        ? -1
        : 0
      : 0;
  lastAnchorY = screenAnchor.y;

  flyoutPinned = !!pinned;
  activeFolder = {
    path: payload.path,
    name: payload.name,
    color: payload.color || null,
    emoji: payload.emoji || null,
    anchorRect: screenAnchor
  };

  const entries = preparedEntries ?? listFolderEntries(payload.path, config);

  // Use a full-height transparent canvas lane so switching folders NEVER calls OS setBounds vertically,
  // enabling 100% butter-smooth Apple Dynamic Island / macOS glass height & position morphing!
  const wa = screen.getPrimaryDisplay().workArea;
  const ox = Number(config.flyoutOffsetX) || 0;
  const canvasWidth = 148;
  const canvasX =
    currentEdge === 'right'
      ? Math.max(wa.x, dockBounds.x - canvasWidth - ox)
      : Math.min(wa.x + wa.width - canvasWidth, dockBounds.x + dockBounds.width + ox);

  const currentBounds = flyoutWindow.getBounds();
  const needsBoundsUpdate =
    !flyoutWindow.isVisible() ||
    currentBounds.x !== Math.round(canvasX) ||
    currentBounds.y !== Math.round(wa.y) ||
    currentBounds.height !== Math.round(wa.height);

  if (needsBoundsUpdate) {
    flyoutWindow.setBounds(
      {
        x: Math.round(canvasX),
        y: Math.round(wa.y),
        width: canvasWidth,
        height: Math.round(wa.height)
      },
      false
    );
  }

  flyoutWindow.setIgnoreMouseEvents(true, { forward: true });
  flyoutWindow.webContents.send('flyout:show', {
    folder: activeFolder,
    entries,
    edge: currentEdge,
    config,
    pinned: flyoutPinned,
    isSwitching,
    direction,
    layout: {
      waY: wa.y,
      waHeight: wa.height,
      dockY: dockBounds.y,
      dockHeight: dockBounds.height,
      anchorY: screenAnchor.y,
      anchorHeight: screenAnchor.height
    }
  });

  if (!flyoutWindow.isVisible()) {
    flyoutWindow.showInactive();
  }

  if (dockWindow && !dockWindow.isDestroyed()) {
    dockWindow.webContents.send('dock:active-folder', payload.path);
  }
  resetPinnedIdleTimer();
}

function setupTray() {
  tray = new Tray(createTrayIcon());
  tray.setToolTip('TrayDock · 任务栏文件夹收纳');

  const buildTrayMenu = () =>
    Menu.buildFromTemplate([
      {
        label: dockWindow && dockWindow.isVisible() ? '隐藏收纳条' : '显示收纳条',
        click: () => {
          if (!dockWindow) return;
          if (dockWindow.isVisible()) {
            hideFlyoutNow();
            dockWindow.hide();
          } else {
            repositionDock();
            dockWindow.showInactive();
          }
          tray.setContextMenu(buildTrayMenu());
        }
      },
      {
        label: '刷新文件夹与图标',
        click: () => {
          clearIconCache();
          broadcastState();
        }
      },
      {
        label: '偏好设置...',
        click: () => createSettingsWindow()
      },
      { type: 'separator' },
      {
        label: '退出 TrayDock',
        click: () => {
          app.isQuitting = true;
          app.quit();
        }
      }
    ]);

  tray.setContextMenu(buildTrayMenu());
  tray.on('click', () => {
    if (!dockWindow) return;
    if (dockWindow.isVisible()) {
      repositionDock();
      dockWindow.showInactive();
    } else {
      repositionDock();
      dockWindow.showInactive();
    }
  });
}

function registerIpc() {
  ipcMain.handle('app:get-state', () => getFullState());

  ipcMain.handle('config:update', async (_, partial) => {
    const prevRoot = configStore.get().rootFolder;
    const updated = configStore.update(partial);

    if (partial.rootFolder !== undefined && partial.rootFolder !== prevRoot) {
      setupRootWatcher();
    }
    if (partial.embedInTaskbar !== undefined || partial.dockEdge !== undefined) {
      await syncDockParent();
    }
    if (partial.alwaysOnTop !== undefined && !dockEmbeddedInTray && dockWindow && !dockWindow.isDestroyed()) {
      dockWindow.setAlwaysOnTop(updated.alwaysOnTop, updated.alwaysOnTop ? 'pop-up-menu' : 'normal');
    }
    if (partial.autoStart !== undefined) {
      try {
        app.setLoginItemSettings({ openAtLogin: !!updated.autoStart });
      } catch (err) {
        console.error('Failed to set autoStart:', err);
      }
    }

    broadcastState();
    // Live-update open flyout when user adjusts flyout minimalism/count/position settings
    if (flyoutWindow && !flyoutWindow.isDestroyed() && flyoutWindow.isVisible() && activeFolder) {
      showFlyoutForFolder(
        {
          path: activeFolder.path,
          name: activeFolder.name,
          color: activeFolder.color,
          emoji: activeFolder.emoji,
          rect: {
            x: activeFolder.anchorRect.x - getDockScreenBounds().x,
            y: activeFolder.anchorRect.y - getDockScreenBounds().y,
            width: activeFolder.anchorRect.width,
            height: activeFolder.anchorRect.height
          }
        },
        flyoutPinned
      );
    }
    return getFullState();
  });

  ipcMain.handle('dialog:pick-root-folder', async () => {
    const targetWin = settingsWindow && !settingsWindow.isDestroyed() ? settingsWindow : null;
    const res = await dialog.showOpenDialog(targetWin, {
      title: '选择收纳根目录（该目录下的所有子文件夹将固定到收纳条）',
      properties: ['openDirectory']
    });
    if (res.canceled || !res.filePaths.length) return null;
    const chosen = res.filePaths[0];
    configStore.update({ rootFolder: chosen });
    setupRootWatcher();
    broadcastState();
    // Live-update open flyout when user adjusts flyout minimalism/count/position settings
    if (flyoutWindow && !flyoutWindow.isDestroyed() && flyoutWindow.isVisible() && activeFolder) {
      showFlyoutForFolder(
        {
          path: activeFolder.path,
          name: activeFolder.name,
          color: activeFolder.color,
          emoji: activeFolder.emoji,
          rect: {
            x: activeFolder.anchorRect.x - getDockScreenBounds().x,
            y: activeFolder.anchorRect.y - getDockScreenBounds().y,
            width: activeFolder.anchorRect.width,
            height: activeFolder.anchorRect.height
          }
        },
        flyoutPinned
      );
    }
    return getFullState();
  });

  ipcMain.handle('dialog:pin-folder', async () => {
    const targetWin = settingsWindow && !settingsWindow.isDestroyed() ? settingsWindow : null;
    const res = await dialog.showOpenDialog(targetWin, {
      title: '选择要固定到收纳条的文件夹',
      properties: ['openDirectory', 'multiSelections']
    });
    if (res.canceled || !res.filePaths.length) return null;
    const cfg = configStore.get();
    const existing = new Set((cfg.pinnedFolders || []).map((f) => normalizePath(f.path)));
    const nextPinned = [...(cfg.pinnedFolders || [])];
    for (const p of res.filePaths) {
      if (!existing.has(normalizePath(p))) {
        nextPinned.push({ path: p, name: path.basename(p) });
        existing.add(normalizePath(p));
      }
    }
    configStore.update({ pinnedFolders: nextPinned });
    broadcastState();
    // Live-update open flyout when user adjusts flyout minimalism/count/position settings
    if (flyoutWindow && !flyoutWindow.isDestroyed() && flyoutWindow.isVisible() && activeFolder) {
      showFlyoutForFolder(
        {
          path: activeFolder.path,
          name: activeFolder.name,
          color: activeFolder.color,
          emoji: activeFolder.emoji,
          rect: {
            x: activeFolder.anchorRect.x - getDockScreenBounds().x,
            y: activeFolder.anchorRect.y - getDockScreenBounds().y,
            width: activeFolder.anchorRect.width,
            height: activeFolder.anchorRect.height
          }
        },
        flyoutPinned
      );
    }
    return getFullState();
  });

  ipcMain.handle('folder:pin-path', (_, folderPath) => {
    if (!folderPath || !fs.existsSync(folderPath)) return getFullState();
    const stat = fs.statSync(folderPath);
    if (!stat.isDirectory()) return getFullState();

    const cfg = configStore.get();
    const norm = normalizePath(folderPath);
    const nextHidden = (cfg.hiddenFolders || []).filter((h) => normalizePath(h) !== norm);
    const nextPinned = [...(cfg.pinnedFolders || [])];
    if (!nextPinned.some((f) => normalizePath(f.path) === norm)) {
      nextPinned.push({ path: folderPath, name: path.basename(folderPath) });
    }
    configStore.update({ pinnedFolders: nextPinned, hiddenFolders: nextHidden });
    broadcastState();
    // Live-update open flyout when user adjusts flyout minimalism/count/position settings
    if (flyoutWindow && !flyoutWindow.isDestroyed() && flyoutWindow.isVisible() && activeFolder) {
      showFlyoutForFolder(
        {
          path: activeFolder.path,
          name: activeFolder.name,
          color: activeFolder.color,
          emoji: activeFolder.emoji,
          rect: {
            x: activeFolder.anchorRect.x - getDockScreenBounds().x,
            y: activeFolder.anchorRect.y - getDockScreenBounds().y,
            width: activeFolder.anchorRect.width,
            height: activeFolder.anchorRect.height
          }
        },
        flyoutPinned
      );
    }
    return getFullState();
  });

  ipcMain.handle('folder:unpin', (_, folderPath) => {
    const cfg = configStore.get();
    const norm = normalizePath(folderPath);
    const nextPinned = (cfg.pinnedFolders || []).filter((f) => normalizePath(f.path) !== norm);
    // If it came from rootFolder, add to hiddenFolders
    const isFromRoot =
      cfg.rootFolder &&
      normalizePath(path.dirname(folderPath)) === normalizePath(cfg.rootFolder);
    const nextHidden = [...(cfg.hiddenFolders || [])];
    if (isFromRoot && !nextHidden.some((h) => normalizePath(h) === norm)) {
      nextHidden.push(folderPath);
    }
    configStore.update({ pinnedFolders: nextPinned, hiddenFolders: nextHidden });
    broadcastState();
    // Live-update open flyout when user adjusts flyout minimalism/count/position settings
    if (flyoutWindow && !flyoutWindow.isDestroyed() && flyoutWindow.isVisible() && activeFolder) {
      showFlyoutForFolder(
        {
          path: activeFolder.path,
          name: activeFolder.name,
          color: activeFolder.color,
          emoji: activeFolder.emoji,
          rect: {
            x: activeFolder.anchorRect.x - getDockScreenBounds().x,
            y: activeFolder.anchorRect.y - getDockScreenBounds().y,
            width: activeFolder.anchorRect.width,
            height: activeFolder.anchorRect.height
          }
        },
        flyoutPinned
      );
    }
    return getFullState();
  });

  ipcMain.handle('folder:toggle-hide', (_, folderPath) => {
    const cfg = configStore.get();
    const norm = normalizePath(folderPath);
    const exists = (cfg.hiddenFolders || []).some((h) => normalizePath(h) === norm);
    const nextHidden = exists
      ? (cfg.hiddenFolders || []).filter((h) => normalizePath(h) !== norm)
      : [...(cfg.hiddenFolders || []), folderPath];
    configStore.update({ hiddenFolders: nextHidden });
    broadcastState();
    // Live-update open flyout when user adjusts flyout minimalism/count/position settings
    if (flyoutWindow && !flyoutWindow.isDestroyed() && flyoutWindow.isVisible() && activeFolder) {
      showFlyoutForFolder(
        {
          path: activeFolder.path,
          name: activeFolder.name,
          color: activeFolder.color,
          emoji: activeFolder.emoji,
          rect: {
            x: activeFolder.anchorRect.x - getDockScreenBounds().x,
            y: activeFolder.anchorRect.y - getDockScreenBounds().y,
            width: activeFolder.anchorRect.width,
            height: activeFolder.anchorRect.height
          }
        },
        flyoutPinned
      );
    }
    return getFullState();
  });

  ipcMain.handle('folder:reorder', (_, orderedPaths) => {
    if (!Array.isArray(orderedPaths)) return getFullState();
    configStore.update({ folderOrder: orderedPaths.map(normalizePath) });
    broadcastState();
    return getFullState();
  });

  ipcMain.handle('folder:update-meta', (_, folderPath, meta) => {
    const cfg = configStore.get();
    const norm = normalizePath(folderPath);
    const nextMeta = { ...(cfg.folderMeta || {}), [norm]: { ...(cfg.folderMeta?.[norm] || {}), ...meta } };
    configStore.update({ folderMeta: nextMeta });
    broadcastState();
    // Live-update open flyout when user adjusts flyout minimalism/count/position settings
    if (flyoutWindow && !flyoutWindow.isDestroyed() && flyoutWindow.isVisible() && activeFolder) {
      showFlyoutForFolder(
        {
          path: activeFolder.path,
          name: activeFolder.name,
          color: activeFolder.color,
          emoji: activeFolder.emoji,
          rect: {
            x: activeFolder.anchorRect.x - getDockScreenBounds().x,
            y: activeFolder.anchorRect.y - getDockScreenBounds().y,
            width: activeFolder.anchorRect.width,
            height: activeFolder.anchorRect.height
          }
        },
        flyoutPinned
      );
    }
    return getFullState();
  });

  ipcMain.handle('dialog:pick-custom-icon', async (_, folderPath) => {
    const targetWin = settingsWindow && !settingsWindow.isDestroyed() ? settingsWindow : null;
    const res = await dialog.showOpenDialog(targetWin, {
      title: '选择自定义图标图片 (PNG / SVG / ICO / JPG)',
      properties: ['openFile'],
      filters: [{ name: '图标与图片', extensions: ['png', 'svg', 'ico', 'jpg', 'jpeg', 'webp'] }]
    });
    if (res.canceled || !res.filePaths.length) return null;

    const chosen = res.filePaths[0];
    const ext = path.extname(chosen).toLowerCase();
    let dataUrl = null;
    try {
      if (ext === '.svg') {
        const raw = fs.readFileSync(chosen);
        dataUrl = `data:image/svg+xml;base64,${raw.toString('base64')}`;
      } else {
        const img = nativeImage.createFromPath(chosen);
        if (!img.isEmpty()) {
          const resized = img.resize({ width: 64, height: 64, quality: 'best' });
          dataUrl = resized.toDataURL();
        }
      }
    } catch (err) {
      console.error('Failed to load custom icon:', err);
      return null;
    }

    if (!dataUrl) return null;
    const cfg = configStore.get();
    const norm = normalizePath(folderPath);
    const nextMeta = {
      ...(cfg.folderMeta || {}),
      [norm]: { ...(cfg.folderMeta?.[norm] || {}), customIcon: dataUrl }
    };
    configStore.update({ folderMeta: nextMeta });
    broadcastState();
    // Live-update open flyout when user adjusts flyout minimalism/count/position settings
    if (flyoutWindow && !flyoutWindow.isDestroyed() && flyoutWindow.isVisible() && activeFolder) {
      showFlyoutForFolder(
        {
          path: activeFolder.path,
          name: activeFolder.name,
          color: activeFolder.color,
          emoji: activeFolder.emoji,
          rect: {
            x: activeFolder.anchorRect.x - getDockScreenBounds().x,
            y: activeFolder.anchorRect.y - getDockScreenBounds().y,
            width: activeFolder.anchorRect.width,
            height: activeFolder.anchorRect.height
          }
        },
        flyoutPinned
      );
    }
    return getFullState();
  });

  ipcMain.handle('app:refresh', () => {
    clearIconCache();
    broadcastState();
    // Live-update open flyout when user adjusts flyout minimalism/count/position settings
    if (flyoutWindow && !flyoutWindow.isDestroyed() && flyoutWindow.isVisible() && activeFolder) {
      showFlyoutForFolder(
        {
          path: activeFolder.path,
          name: activeFolder.name,
          color: activeFolder.color,
          emoji: activeFolder.emoji,
          rect: {
            x: activeFolder.anchorRect.x - getDockScreenBounds().x,
            y: activeFolder.anchorRect.y - getDockScreenBounds().y,
            width: activeFolder.anchorRect.width,
            height: activeFolder.anchorRect.height
          }
        },
        flyoutPinned
      );
    }
    return getFullState();
  });

  // Dock hover & sizing
  ipcMain.on('dock:mouse-enter', () => {
    isMouseInDock = true;
    cancelCloseTimer();
  });

  ipcMain.on('dock:mouse-leave', () => {
    isMouseInDock = false;
    if (hoverOpenTimer) {
      clearTimeout(hoverOpenTimer);
      hoverOpenTimer = null;
    }
    scheduleHideFlyout();
  });

  ipcMain.on('dock:press-folder', (event, folderPath) => {
    if (event.sender !== dockWindow?.webContents || pendingDockClick || isContextMenuOpen) return;
    cancelCloseTimer();
    clearTimeout(hoverOpenTimer);
    hoverOpenTimer = null;
    dockAction++; // Discard a hover query already in flight.
    preparedDockClick = { path: folderPath, time: performance.now(), ready: prepareDockClick() };
  });

  ipcMain.on('dock:click-folder', async (_, payload) => {
    isMouseInDock = true;
    cancelCloseTimer();
    clearTimeout(hoverOpenTimer);
    hoverOpenTimer = null;
    if (pendingDockClick === payload.path ||
        (flyoutPinned && activeFolder?.path === payload.path && flyoutWindow?.isVisible())) {
      hideFlyoutNow();
      return;
    }

    // A shell panel may outlive its focus. Dismiss it before presenting the folder.
    const action = ++dockAction;
    pendingDockClick = payload.path;
    const press = preparedDockClick;
    preparedDockClick = null;
    const ready = press && press.path === payload.path && performance.now() - press.time < 1500
      ? press.ready : prepareDockClick();
    // Overlap the directory read with dismissal only once the click is confirmed.
    const entries = listFolderEntries(payload.path, configStore.get());
    const state = await ready;
    if (action !== dockAction) return;
    pendingDockClick = null;
    if (!flyoutWindow || flyoutWindow.isDestroyed() || isContextMenuOpen) return;
    showFlyoutForFolder(payload, true, entries);
    if (state === 'launcher') {
      flyoutWindow.show();
      flyoutWindow.focus();
    }
  });

  ipcMain.on('dock:hover-folder', (_, payload) => {
    isMouseInDock = true;
    cancelCloseTimer();
    // When user clicked to pin a folder open, don't overwrite it on accidental hover
    if (flyoutPinned || pendingDockClick) return;
    if (hoverOpenTimer) {
      clearTimeout(hoverOpenTimer);
      hoverOpenTimer = null;
    }

    // Smooth debounce when gliding across folders so intermediate icons don't flicker abruptly
    const delay =
      flyoutWindow && flyoutWindow.isVisible()
        ? Math.max(95, configStore.get().hoverOpenDelay ?? 70)
        : configStore.get().hoverOpenDelay ?? 70;

    const action = ++dockAction;
    hoverOpenTimer = setTimeout(async () => {
      hoverOpenTimer = null;
      const state = await getForegroundState();
      if (action === dockAction && isMouseInDock && !flyoutPinned && state !== 'launcher') {
        showFlyoutForFolder(payload, false);
      }
    }, delay);
  });

  ipcMain.on('dock:resize', (_, size) => {
    if (!size || !size.width || !size.height) return;
    dockDesiredSize = {
      width: Math.ceil(size.width),
      height: Math.ceil(size.height)
    };
    repositionDock();
  });

  ipcMain.on('dock:drag-delta', (_, delta) => {
    if (!dockWindow || dockWindow.isDestroyed()) return;
    const cfg = configStore.get();
    const embed = cfg.embedInTaskbar !== false;
    const area = embed ? getTaskbarRect(currentEdge) : screen.getPrimaryDisplay().workArea;
    const bounds = getDockScreenBounds();
    const isVertical = currentEdge === 'left' || currentEdge === 'right';
    if (dragStartOffset === null) {
      dragStartOffset = isVertical ? bounds.y - area.y : bounds.x - area.x;
    }
    const nextOffset = dragStartOffset + (isVertical ? delta.dy : delta.dx);
    const maxOffset = isVertical ? area.height - bounds.height - 4 : area.width - bounds.width - 4;
    const clamped = Math.max(4, Math.min(maxOffset, nextOffset));
    cfg.dockOffset = Math.round(clamped);
    repositionDock();
    // If flyout is open and set to follow Dock offset, smoothly update its CSS layout without resizing OS window
    if (
      flyoutWindow &&
      !flyoutWindow.isDestroyed() &&
      flyoutWindow.isVisible() &&
      cfg.flyoutPosition === 'follow-dock'
    ) {
      const wa = screen.getPrimaryDisplay().workArea;
      const db = getDockScreenBounds();
      flyoutWindow.webContents.send('flyout:layout-update', {
        waY: wa.y,
        waHeight: wa.height,
        dockY: db.y,
        dockHeight: db.height,
        anchorY: activeFolder?.anchorRect?.y || db.y,
        anchorHeight: activeFolder?.anchorRect?.height || 40
      });
    }
  });

  ipcMain.on('dock:drag-end', () => {
    dragStartOffset = null;
    configStore.save();
  });

  ipcMain.on('app:open-settings', () => {
    hideFlyoutNow();
    createSettingsWindow();
  });

  ipcMain.on('dock:context-menu', (_, folder) => {
    isContextMenuOpen = true;
    const menu = Menu.buildFromTemplate([
      {
        label: '更改图标...',
        click: () => {
          hideFlyoutNow();
          createSettingsWindow();
          setTimeout(() => {
            if (settingsWindow && !settingsWindow.isDestroyed()) {
              settingsWindow.webContents.send('settings:focus-folder-icon', folder.path);
            }
          }, 220);
        }
      },
      {
        label: '在资源管理器中打开',
        click: () => shell.openPath(folder.path)
      },
      {
        label: '复制文件夹路径',
        click: () => clipboard.writeText(folder.path)
      },
      { type: 'separator' },
      {
        label: '从收纳条移除',
        click: () => {
          const cfg = configStore.get();
          const norm = normalizePath(folder.path);
          const nextPinned = (cfg.pinnedFolders || []).filter((f) => normalizePath(f.path) !== norm);
          const nextHidden = [...(cfg.hiddenFolders || [])];
          if (folder.source === 'root' && !nextHidden.some((h) => normalizePath(h) === norm)) {
            nextHidden.push(folder.path);
          }
          configStore.update({ pinnedFolders: nextPinned, hiddenFolders: nextHidden });
          hideFlyoutNow();
          broadcastState();
        }
      },
      {
        label: '打开偏好设置...',
        click: () => createSettingsWindow()
      }
    ]);
    menu.popup({
      window: dockWindow,
      callback: () => {
        isContextMenuOpen = false;
      }
    });
  });

  // Flyout events
  ipcMain.on('flyout:mouse-enter', () => {
    isMouseInFlyout = true;
    cancelCloseTimer();
  });

  ipcMain.on('flyout:mouse-leave', () => {
    isMouseInFlyout = false;
    scheduleHideFlyout();
  });

  ipcMain.on('flyout:close', () => {
    hideFlyoutNow();
  });

  ipcMain.on('flyout:set-pinned', (_, pinned) => {
    flyoutPinned = !!pinned;
    if (flyoutWindow && !flyoutWindow.isDestroyed()) {
      flyoutWindow.webContents.send('flyout:pin-changed', flyoutPinned);
    }
    resetPinnedIdleTimer();
  });

  ipcMain.on('flyout:activity', () => {
    if (flyoutPinned) resetPinnedIdleTimer();
  });

  ipcMain.on('flyout:capsule-rect', (_, rect) => {
    flyoutCapsuleLocalRect = rect || null;
  });

  ipcMain.on('flyout:set-ignore-mouse', (_, ignore) => {
    if (!flyoutWindow || flyoutWindow.isDestroyed()) return;
    if (ignore) {
      flyoutWindow.setIgnoreMouseEvents(true, { forward: true });
    } else {
      flyoutWindow.setIgnoreMouseEvents(false);
    }
  });

  ipcMain.on('flyout:resize', (_, size) => {
    if (!flyoutWindow || flyoutWindow.isDestroyed() || !activeFolder || !dockWindow) return;
    // Only adjust width when cascading sub-columns open/close; keep full-height canvas stable!
    const config = configStore.get();
    const wa = screen.getPrimaryDisplay().workArea;
    const dockBounds = getDockScreenBounds();
    const ox = Number(config.flyoutOffsetX) || 0;
    const nextW = Math.max(148, Math.min(Math.ceil(size.width || 148), wa.width - 60));
    const cur = flyoutWindow.getBounds();
    if (Math.abs(cur.width - nextW) <= 2) return;
    const nextX =
      currentEdge === 'right'
        ? Math.max(wa.x, dockBounds.x - nextW - ox)
        : Math.min(wa.x + wa.width - nextW, dockBounds.x + dockBounds.width + ox);
    flyoutWindow.setBounds({ x: Math.round(nextX), y: cur.y, width: nextW, height: cur.height }, false);
  });

  ipcMain.handle('fs:list-folder', (_, folderPath) => {
    return listFolderEntries(folderPath, configStore.get());
  });

  ipcMain.handle('fs:get-icons', async (_, items) => {
    const results = {};
    await Promise.all(
      (items || []).map(async (it) => {
        const icon = await getNativeIcon(it.path, it.mtimeMs);
        if (icon) results[it.path] = icon;
      })
    );
    return results;
  });

  ipcMain.handle('item:open', async (_, itemPath) => {
    const err = await shell.openPath(itemPath);
    if (err) {
      console.error('Failed to open path:', itemPath, err);
    }
    if (configStore.get().closeAfterLaunch) {
      hideFlyoutNow();
    }
    return !err;
  });

  ipcMain.handle('item:open-explorer', (_, itemPath) => {
    shell.showItemInFolder(itemPath);
    if (configStore.get().closeAfterLaunch) {
      hideFlyoutNow();
    }
  });

  ipcMain.handle('fs:add-to-folder', async (_, targetFolder, sourcePaths) => {
    if (!targetFolder || !fs.existsSync(targetFolder) || !Array.isArray(sourcePaths)) return false;
    // Create Windows .lnk shortcuts inside targetFolder for dropped files/apps
    let changed = false;
    for (const src of sourcePaths) {
      if (!src || !fs.existsSync(src)) continue;
      if (normalizePath(path.dirname(src)) === normalizePath(targetFolder)) continue;
      const base = path.basename(src, path.extname(src));
      const lnkPath = path.join(targetFolder, `${base}.lnk`);
      const ok = shell.writeShortcutLink(lnkPath, 'create', {
        target: src,
        cwd: path.dirname(src)
      });
      if (ok) changed = true;
    }
    return changed;
  });

  ipcMain.on('item:context-menu', (_, item) => {
    isContextMenuOpen = true;
    const template = [
      {
        label: item.isDir ? '打开文件夹' : '打开 / 运行',
        click: () => {
          shell.openPath(item.path);
          if (configStore.get().closeAfterLaunch) hideFlyoutNow();
        }
      }
    ];

    if (item.isExecutable) {
      template.push({
        label: '以管理员身份运行',
        click: () => {
          const escaped = item.path.replace(/'/g, "''");
          execFile('powershell.exe', [
            '-NoProfile',
            '-Command',
            `Start-Process -FilePath '${escaped}' -Verb RunAs`
          ]);
          if (configStore.get().closeAfterLaunch) hideFlyoutNow();
        }
      });
    }

    template.push(
      {
        label: '打开文件所在位置',
        click: () => {
          shell.showItemInFolder(item.path);
          if (configStore.get().closeAfterLaunch) hideFlyoutNow();
        }
      },
      {
        label: '复制完整路径',
        click: () => clipboard.writeText(item.path)
      }
    );

    if (item.isDir) {
      template.push(
        { type: 'separator' },
        {
          label: '固定此文件夹到收纳条',
          click: () => {
            const cfg = configStore.get();
            const norm = normalizePath(item.path);
            const nextPinned = [...(cfg.pinnedFolders || [])];
            if (!nextPinned.some((f) => normalizePath(f.path) === norm)) {
              nextPinned.push({ path: item.path, name: path.basename(item.path) });
              configStore.update({ pinnedFolders: nextPinned });
              broadcastState();
            }
          }
        }
      );
    }

    const menu = Menu.buildFromTemplate(template);
    menu.popup({
      window: flyoutWindow,
      callback: () => {
        isContextMenuOpen = false;
      }
    });
  });
}

app.whenReady().then(() => {
  configStore = new ConfigStore();
  ensureIconWorker();
  // Click anywhere outside the Dock & Flyout glass capsule -> auto-close flyout immediately
  // Uses live DIP screen coordinates against actual capsule geometry (100% immune to missed mouseleave events!)
  setGlobalMouseDownHandler(({ x, y }) => {
    if (!pendingDockClick && (!flyoutWindow || flyoutWindow.isDestroyed() || !flyoutWindow.isVisible())) return;
    if (isContextMenuOpen) return;
    // Use the press position, not the later cursor position after the shell animates.
    const pt = screen.screenToDipPoint({ x, y });
    const inDock = dockWindow && !dockWindow.isDestroyed() && isPointInRect(pt, getDockScreenBounds(), 4);
    const capsuleRect = getFlyoutCapsuleScreenRect();
    const inCapsule = capsuleRect ? isPointInRect(pt, capsuleRect, 4) : false;
    if (!inDock && !inCapsule) {
      hideFlyoutNow();
    }
  });
  registerIpc();
  createDockWindow().catch(err => console.error('TrayDock: dock creation failed', err));
  createFlyoutWindow();
  setupTray();
  setupRootWatcher();

  screen.on('display-metrics-changed', async () => {
    await syncDockParent();
    broadcastState();
  });

  // Check fullscreen click-through and recover stacking within the current parent.
  let wasFullscreen = false;
  let guardBusy = false;
  setInterval(async () => {
    if (guardBusy || !dockWindow || dockWindow.isDestroyed() || !dockWindow.isVisible()) {
      return;
    }
    guardBusy = true;
    try {
      const fg = await checkAndRaiseAboveTaskbar(getWinHwnd(dockWindow));
      if (fg === 'fullscreen') {
        if (!wasFullscreen) {
          wasFullscreen = true;
          dockWindow.setIgnoreMouseEvents(true);
          if (flyoutWindow && !flyoutWindow.isDestroyed() && flyoutWindow.isVisible()) {
            hideFlyoutNow();
          }
        }
      } else {
        if (wasFullscreen) {
          wasFullscreen = false;
          dockWindow.setIgnoreMouseEvents(false);
          if (!dockEmbeddedInTray) raiseWindowNoActivate(getWinHwnd(dockWindow));
        }
        // Safety net for missed mouseleave when moving mouse rapidly out of unpinned flyout
        if (
          !flyoutPinned &&
          !isContextMenuOpen &&
          flyoutWindow &&
          !flyoutWindow.isDestroyed() &&
          flyoutWindow.isVisible() &&
          !hoverCloseTimer
        ) {
          const pt = screen.getCursorScreenPoint();
          const inDock = isPointInRect(pt, getDockScreenBounds(), 8);
          const cap = getFlyoutCapsuleScreenRect();
          const inCap = cap ? isPointInRect(pt, cap, 8) : false;
          if (!inDock && !inCap) {
            isMouseInFlyout = false;
            flyoutWindow.setIgnoreMouseEvents(true, { forward: true });
            scheduleHideFlyout(120);
          }
        }
      }
    } finally {
      guardBusy = false;
    }
  }, 200);
});

app.on('before-quit', () => {
  shutdownIconWorker();
});

app.on('window-all-closed', (e) => {
  if (!app.isQuitting) {
    e.preventDefault();
  }
});

app.on('second-instance', () => {
  if (dockWindow && !dockWindow.isDestroyed()) {
    repositionDock();
    dockWindow.showInactive();
  }
});
