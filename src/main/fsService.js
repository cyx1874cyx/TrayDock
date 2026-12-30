const fs = require('fs');
const path = require('path');
const { spawn } = require('child_process');
const { app } = require('electron');

const IGNORED_NAMES = new Set([
  'desktop.ini',
  'thumbs.db',
  '.ds_store',
  '$recycle.bin',
  'system volume information'
]);

const EXECUTABLE_EXTS = new Set(['.exe', '.lnk', '.bat', '.cmd', '.msi', '.ps1', '.com']);

// Cache icons keyed by `${fullPath}|${mtimeMs}`
const iconCache = new Map();
const MAX_ICON_CACHE = 800;

function normalizePath(p) {
  return path.resolve(p).toLowerCase();
}

function getDisplayName(fileName, isDir, config) {
  if (isDir) return fileName;
  const ext = path.extname(fileName).toLowerCase();
  if (config.hideAllExt) {
    return path.basename(fileName, ext) || fileName;
  }
  if (config.hideShortcutExt && (ext === '.lnk' || ext === '.url')) {
    return path.basename(fileName, ext) || fileName;
  }
  return fileName;
}

/**
 * List top-level folders to show on the Dock:
 * - Immediate subdirectories of config.rootFolder (excluding hiddenFolders)
 * - Plus any explicitly pinned folders in config.pinnedFolders
 */
function getDockFolders(config) {
  const result = [];
  const seen = new Set();
  const hiddenSet = new Set((config.hiddenFolders || []).map(normalizePath));

  // 1. Subfolders from rootFolder
  if (config.rootFolder && fs.existsSync(config.rootFolder)) {
    try {
      const entries = fs.readdirSync(config.rootFolder, { withFileTypes: true });
      const dirs = entries
        .filter((e) => {
          if (!e.isDirectory()) return false;
          if (!config.showHiddenFiles && e.name.startsWith('.')) return false;
          if (IGNORED_NAMES.has(e.name.toLowerCase())) return false;
          return true;
        })
        .sort((a, b) => a.name.localeCompare(b.name, 'zh-CN', { numeric: true, sensitivity: 'base' }));

      for (const dir of dirs) {
        const fullPath = path.join(config.rootFolder, dir.name);
        const norm = normalizePath(fullPath);
        if (hiddenSet.has(norm) || seen.has(norm)) continue;
        seen.add(norm);
        const meta = (config.folderMeta && config.folderMeta[norm]) || {};
        result.push({
          path: fullPath,
          name: meta.label || dir.name,
          originalName: dir.name,
          source: 'root',
          color: meta.color || null,
          emoji: meta.emoji || null,
          iconPreset: meta.iconPreset || null,
          customIcon: meta.customIcon || null
        });
      }
    } catch (err) {
      console.error('Failed to read rootFolder:', err);
    }
  }

  // 2. Explicitly pinned folders
  for (const pin of config.pinnedFolders || []) {
    if (!pin || !pin.path || !fs.existsSync(pin.path)) continue;
    const norm = normalizePath(pin.path);
    if (seen.has(norm)) continue;
    seen.add(norm);
    const meta = (config.folderMeta && config.folderMeta[norm]) || {};
    result.push({
      path: pin.path,
      name: meta.label || pin.name || path.basename(pin.path),
      originalName: path.basename(pin.path),
      source: 'pinned',
      color: meta.color || pin.color || null,
      emoji: meta.emoji || pin.emoji || null,
      iconPreset: meta.iconPreset || null,
      customIcon: meta.customIcon || null
    });
  }

  // 3. Apply custom user order if configured
  const order = config.folderOrder || [];
  if (order.length > 0) {
    const orderIndex = new Map();
    order.forEach((p, idx) => orderIndex.set(normalizePath(p), idx));
    result.sort((a, b) => {
      const ia = orderIndex.has(normalizePath(a.path)) ? orderIndex.get(normalizePath(a.path)) : Number.MAX_SAFE_INTEGER;
      const ib = orderIndex.has(normalizePath(b.path)) ? orderIndex.get(normalizePath(b.path)) : Number.MAX_SAFE_INTEGER;
      if (ia !== ib) return ia - ib;
      return 0;
    });
  }

  return result;
}

/**
 * List entries inside a folder for the hover flyout menu.
 */
function listFolderEntries(folderPath, config) {
  if (!folderPath || !fs.existsSync(folderPath)) {
    return [];
  }

  let dirents = [];
  try {
    dirents = fs.readdirSync(folderPath, { withFileTypes: true });
  } catch (err) {
    console.error('Failed to list folder:', folderPath, err);
    return [];
  }

  const items = [];
  for (const d of dirents) {
    const lower = d.name.toLowerCase();
    if (IGNORED_NAMES.has(lower)) continue;
    if (!config.showHiddenFiles && d.name.startsWith('.')) continue;

    const fullPath = path.join(folderPath, d.name);
    let isDir = d.isDirectory();
    let mtimeMs = 0;

    try {
      const st = fs.statSync(fullPath);
      isDir = st.isDirectory();
      mtimeMs = Math.floor(st.mtimeMs);
    } catch {
      // Broken symlink or permission issue: keep dirent info
    }

    const ext = isDir ? '' : path.extname(d.name).toLowerCase();
    items.push({
      path: fullPath,
      name: getDisplayName(d.name, isDir, config),
      rawName: d.name,
      isDir,
      ext,
      isExecutable: !isDir && EXECUTABLE_EXTS.has(ext),
      isShortcut: !isDir && (ext === '.lnk' || ext === '.url'),
      mtimeMs,
      icon: iconCache.get(`${fullPath}|${mtimeMs}`) || null
    });
  }

  // Sort: directories first, then files, natural zh-CN order
  items.sort((a, b) => {
    if (a.isDir !== b.isDir) return a.isDir ? -1 : 1;
    return a.name.localeCompare(b.name, 'zh-CN', { numeric: true, sensitivity: 'base' });
  });

  return items;
}

// Persistent Windows Shell IShellItemImageFactory worker for crisp 64x64 transparent icons
let workerProc = null;
let workerReady = false;
let workerReqId = 1;
const workerPending = new Map();
const workerQueue = [];
let workerBuffer = '';
let globalMouseDownHandler = null;

function setGlobalMouseDownHandler(cb) {
  globalMouseDownHandler = cb;
}

function ensureIconWorker() {
  if (workerProc && !workerProc.killed) return;
  workerReady = false;
  workerBuffer = '';
  const scriptPath = path.join(__dirname, 'iconWorker.ps1');
  workerProc = spawn(
    'powershell.exe',
    ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', scriptPath],
    { windowsHide: true, stdio: ['pipe', 'pipe', 'pipe'] }
  );

  workerProc.stdout.setEncoding('utf8');
  workerProc.stdout.on('data', (chunk) => {
    workerBuffer += chunk;
    let idx;
    while ((idx = workerBuffer.indexOf('\n')) !== -1) {
      const line = workerBuffer.slice(0, idx).trim();
      workerBuffer = workerBuffer.slice(idx + 1);
      if (!line) continue;
      if (line === 'READY') {
        workerReady = true;
        while (workerQueue.length) {
          const msg = workerQueue.shift();
          try {
            workerProc.stdin.write(msg + '\n', 'utf8');
          } catch {}
        }
        continue;
      }
      try {
        const parsed = JSON.parse(line);
        if (parsed.event === 'mousedown') {
          if (globalMouseDownHandler) globalMouseDownHandler({ x: parsed.x, y: parsed.y });
          continue;
        }
        const cb = workerPending.get(parsed.id);
        if (cb) {
          workerPending.delete(parsed.id);
          if (parsed.fgstate !== undefined) {
            cb(parsed.fgstate);
          } else if (parsed.ok !== undefined) {
            cb(!!parsed.ok);
          } else {
            cb(parsed.icon ? `data:image/png;base64,${parsed.icon}` : null);
          }
        }
      } catch {}
    }
  });

  workerProc.on('exit', () => {
    workerProc = null;
    workerReady = false;
    for (const [, cb] of workerPending) cb(null);
    workerPending.clear();
  });
}

function extractShellIcon64(filePath) {
  return new Promise((resolve) => {
    ensureIconWorker();
    const id = workerReqId++;
    const timer = setTimeout(() => {
      if (workerPending.has(id)) {
        workerPending.delete(id);
        resolve(null);
      }
    }, 4000);

    workerPending.set(id, (dataUrl) => {
      clearTimeout(timer);
      resolve(dataUrl);
    });

    const payload = JSON.stringify({ id, path: filePath });
    if (workerReady && workerProc && !workerProc.killed) {
      try {
        workerProc.stdin.write(payload + '\n', 'utf8');
      } catch {
        workerPending.delete(id);
        clearTimeout(timer);
        resolve(null);
      }
    } else {
      workerQueue.push(payload);
    }
  });
}

/**
 * Extract true 64x64 transparent Windows Explorer shell icon via IShellItemImageFactory,
 * with Electron app.getFileIcon fallback.
 */
async function getNativeIcon(filePath, mtimeMs = 0) {
  const key = `${filePath}|${mtimeMs}`;
  if (iconCache.has(key)) {
    return iconCache.get(key);
  }

  let dataUrl = await extractShellIcon64(filePath);

  if (!dataUrl) {
    try {
      const img = await app.getFileIcon(filePath, { size: 'large' });
      if (img && !img.isEmpty()) {
        dataUrl = img.toDataURL();
      }
    } catch {}
  }

  if (dataUrl) {
    if (iconCache.size >= MAX_ICON_CACHE) {
      const firstKey = iconCache.keys().next().value;
      iconCache.delete(firstKey);
    }
    iconCache.set(key, dataUrl);
  }
  return dataUrl;
}

function embedAsTaskbarChild(hwndBigInt, embed = true) {
  return new Promise((resolve) => {
    ensureIconWorker();
    const id = workerReqId++;
    const timer = setTimeout(() => {
      if (workerPending.has(id)) {
        workerPending.delete(id);
        resolve(false);
      }
    }, 3000);
    workerPending.set(id, (res) => {
      clearTimeout(timer);
      resolve(!!res);
    });
    const payload = JSON.stringify({
      id,
      op: 'embed',
      hwnd: Number(hwndBigInt),
      embed: !!embed
    });
    if (workerReady && workerProc && !workerProc.killed) {
      try {
        workerProc.stdin.write(payload + '\n', 'utf8');
      } catch {
        workerPending.delete(id);
        clearTimeout(timer);
        resolve(false);
      }
    } else {
      workerQueue.push(payload);
    }
  });
}

function startDockZOrderHook(hwndBigInt) {
  return new Promise((resolve) => {
    ensureIconWorker();
    const id = workerReqId++;
    const timer = setTimeout(() => {
      if (workerPending.has(id)) {
        workerPending.delete(id);
        resolve(false);
      }
    }, 3000);
    workerPending.set(id, (res) => {
      clearTimeout(timer);
      resolve(!!res);
    });
    const payload = JSON.stringify({ id, op: 'watch', hwnd: Number(hwndBigInt) });
    if (workerReady && workerProc && !workerProc.killed) {
      try {
        workerProc.stdin.write(payload + '\n', 'utf8');
      } catch {
        workerPending.delete(id);
        clearTimeout(timer);
        resolve(false);
      }
    } else {
      workerQueue.push(payload);
    }
  });
}

function checkAndRaiseAboveTaskbar(hwndBigInt) {
  return new Promise((resolve) => {
    if (!workerReady || !workerProc || workerProc.killed) {
      resolve('normal');
      return;
    }
    const id = workerReqId++;
    const timer = setTimeout(() => {
      if (workerPending.has(id)) {
        workerPending.delete(id);
        resolve('normal');
      }
    }, 400);
    workerPending.set(id, (res) => {
      clearTimeout(timer);
      resolve(res || 'normal');
    });
    try {
      workerProc.stdin.write(
        JSON.stringify({ id, op: 'checkraise', hwnd: Number(hwndBigInt) }) + '\n',
        'utf8'
      );
    } catch {
      workerPending.delete(id);
      clearTimeout(timer);
      resolve('normal');
    }
  });
}

function raiseWindowNoActivate(hwndBigInt) {
  if (!workerReady || !workerProc || workerProc.killed) return;
  try {
    const id = workerReqId++;
    workerProc.stdin.write(JSON.stringify({ id, op: 'raise', hwnd: Number(hwndBigInt) }) + '\n', 'utf8');
  } catch {}
}

function hardenOverlayWindow(hwndBigInt, noActivate = true) {
  return new Promise((resolve) => {
    ensureIconWorker();
    const id = workerReqId++;
    const timer = setTimeout(() => {
      if (workerPending.has(id)) {
        workerPending.delete(id);
        resolve(false);
      }
    }, 3000);
    workerPending.set(id, (res) => {
      clearTimeout(timer);
      resolve(!!res);
    });
    const payload = JSON.stringify({
      id,
      op: 'harden',
      hwnd: Number(hwndBigInt),
      noActivate: !!noActivate
    });
    if (workerReady && workerProc && !workerProc.killed) {
      try {
        workerProc.stdin.write(payload + '\n', 'utf8');
      } catch {
        workerPending.delete(id);
        clearTimeout(timer);
        resolve(false);
      }
    } else {
      workerQueue.push(payload);
    }
  });
}

function setTaskbarOwner(hwndBigInt, attach = true) {
  return new Promise((resolve) => {
    ensureIconWorker();
    const id = workerReqId++;
    const timer = setTimeout(() => {
      if (workerPending.has(id)) {
        workerPending.delete(id);
        resolve(false);
      }
    }, 3000);
    workerPending.set(id, (res) => {
      clearTimeout(timer);
      resolve(!!res);
    });
    const payload = JSON.stringify({ id, op: 'owner', hwnd: Number(hwndBigInt), attach: !!attach });
    if (workerReady && workerProc && !workerProc.killed) {
      try {
        workerProc.stdin.write(payload + '\n', 'utf8');
      } catch {
        workerPending.delete(id);
        clearTimeout(timer);
        resolve(false);
      }
    } else {
      workerQueue.push(payload);
    }
  });
}

function getForegroundState() { return queryShell('fgstate'); }
function prepareDockClick() { return queryShell('prepareClick'); }

function queryShell(op) {
  return new Promise((resolve) => {
    if (!workerReady || !workerProc || workerProc.killed) {
      resolve('normal');
      return;
    }
    const id = workerReqId++;
    const timer = setTimeout(() => {
      if (workerPending.has(id)) {
        workerPending.delete(id);
        resolve('normal');
      }
    }, 600);
    workerPending.set(id, (res) => {
      clearTimeout(timer);
      resolve(res || 'normal');
    });
    try {
      workerProc.stdin.write(JSON.stringify({ id, op }) + '\n', 'utf8');
    } catch {
      workerPending.delete(id);
      clearTimeout(timer);
      resolve('normal');
    }
  });
}

function shutdownIconWorker() {
  if (workerProc && !workerProc.killed) {
    try { workerProc.kill(); } catch {}
  }
  workerProc = null;
}

function clearIconCache() {
  iconCache.clear();
}

module.exports = {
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
  raiseWindowNoActivate,
  setTaskbarOwner,
  getForegroundState,
  prepareDockClick,
  shutdownIconWorker,
  normalizePath
};
