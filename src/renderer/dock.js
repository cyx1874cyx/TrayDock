const shellEl = document.getElementById('dock-shell');
const panelEl = document.getElementById('dock-panel');
const folderListEl = document.getElementById('folder-list');
const emptyStateEl = document.getElementById('empty-state');
const dragHandleEl = document.getElementById('drag-handle');

const SIZE_MAP = {
  small: { btn: 34, icon: 20 },
  normal: { btn: 40, icon: 23 },
  large: { btn: 44, icon: 26 }
};

let currentState = null;
let activeFolderPath = null;

function hexToRgba(hex, alpha) {
  const clean = (hex || '#38bdf8').replace('#', '');
  const num = parseInt(clean.length === 3 ? clean.split('').map((c) => c + c).join('') : clean, 16);
  const r = (num >> 16) & 255;
  const g = (num >> 8) & 255;
  const b = num & 255;
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

function applyTheme(config) {
  const root = document.documentElement;
  const accent = config.accentColor || '#38bdf8';
  const sz = SIZE_MAP[config.dockIconSize] || SIZE_MAP.normal;
  root.style.setProperty('--surface-alpha', String(config.opacity ?? 0.86));
  root.style.setProperty('--accent', accent);
  root.style.setProperty('--accent-soft', hexToRgba(accent, 0.17));
  root.style.setProperty('--accent-border', hexToRgba(accent, 0.42));
  root.style.setProperty('--dock-btn-size', `${sz.btn}px`);
  root.style.setProperty('--dock-icon-size', `${sz.icon}px`);
}

function renderFolderIcon(folder) {
  if (folder.customIcon) {
    return `<span class="folder-icon-wrap"><img class="custom-icon-img" src="${folder.customIcon}" alt="" /></span>`;
  }
  if (folder.emoji) {
    return `<span class="folder-icon-wrap">${folder.emoji}</span>`;
  }
  return `<span class="folder-icon-wrap">${window.TRAYDOCK_ICONS.renderPresetSvg(
    folder.iconPreset,
    folder.color,
    folder.name
  )}</span>`;
}

function reportSize() {
  requestAnimationFrame(() => {
    const isEmbedded = currentState?.config?.embedInTaskbar !== false;
    const isHorizontal = currentState?.edge === 'top' || currentState?.edge === 'bottom';
    const folders = currentState?.folders || [];
    const cfg = currentState?.config || {};
    const sz = SIZE_MAP[cfg.dockIconSize] || SIZE_MAP.normal;
    const maxVis = Number(cfg.maxVisibleIcons || 0);
    const visibleCount =
      folders.length === 0
        ? 1
        : maxVis > 0
        ? Math.min(folders.length, maxVis)
        : folders.length;

    // Apply exact list cap only when maxVisibleIcons > 0, otherwise let all icons show freely
    const gap = 3;
    const listSpan = visibleCount * sz.btn + Math.max(0, visibleCount - 1) * gap;
    if (isHorizontal) {
      folderListEl.style.maxHeight = '';
      folderListEl.style.maxWidth = maxVis > 0 ? `${listSpan}px` : 'none';
    } else {
      folderListEl.style.maxWidth = '';
      folderListEl.style.maxHeight = maxVis > 0 ? `${listSpan}px` : 'none';
    }

    const rect = panelEl.getBoundingClientRect();
    const pad = isEmbedded ? 2 : 12;
    const computedMainAxis = Math.ceil(listSpan + 74); // drag handle + quiet actions + padding
    const w = isHorizontal ? Math.max(Math.ceil(rect.width + pad), computedMainAxis) : Math.ceil(rect.width + pad);
    const h = isHorizontal ? Math.ceil(rect.height + pad) : Math.max(Math.ceil(rect.height + pad), computedMainAxis);

    if (w > 20 && h > 20) {
      window.trayDock.resizeDock({ width: w, height: h });
    }
  });
}

function buildPayload(el, folder) {
  const r = el.getBoundingClientRect();
  return {
    path: folder.path,
    name: folder.name,
    color: folder.color,
    emoji: folder.emoji,
    rect: { x: r.x, y: r.y, width: r.width, height: r.height }
  };
}

function render(state) {
  currentState = state;
  const { config, edge, folders } = state;

  applyTheme(config);

  const isHorizontal = edge === 'top' || edge === 'bottom';
  const isEmbedded = config.embedInTaskbar !== false;
  const styleClass = isEmbedded ? 'style-icon-only' : `style-${config.dockStyle || 'labeled'}`;
  shellEl.className = `dock-shell edge-${edge} ${styleClass} ${isEmbedded ? 'embedded' : 'floating'} ${
    isHorizontal ? 'horizontal' : 'vertical'
  }`;

  folderListEl.innerHTML = '';

  if (!folders || folders.length === 0) {
    emptyStateEl.classList.remove('hidden');
    folderListEl.style.display = 'none';
  } else {
    emptyStateEl.classList.add('hidden');
    folderListEl.style.display = 'flex';

    folders.forEach((folder) => {
      const el = document.createElement('div');
      el.className = 'folder-item';
      if (activeFolderPath && activeFolderPath === folder.path) {
        el.classList.add('active');
      }
      el.dataset.path = folder.path;
      el.title = folder.name;

      el.innerHTML = `${renderFolderIcon(folder)}<span class="folder-label"></span>`;
      el.querySelector('.folder-label').textContent = folder.name;

      // Hover opens right-side flyout immediately
      el.addEventListener('mouseenter', () => {
        window.trayDock.hoverFolder(buildPayload(el, folder));
      });

      // Start dismissing the launcher on press. Only a completed click opens a folder.
      el.addEventListener('mousedown', (e) => {
        if (e.button === 0) window.trayDock.pressFolder(folder.path);
      });
      el.addEventListener('click', () => {
        window.trayDock.clickFolder(buildPayload(el, folder));
      });

      // Right-click menu (includes "更改图标...")
      el.addEventListener('contextmenu', (e) => {
        e.preventDefault();
        window.trayDock.openDockContextMenu(folder);
      });

      // Drag files onto a folder icon to create shortcuts inside it
      el.addEventListener('dragover', (e) => {
        e.preventDefault();
        e.stopPropagation();
        el.classList.add('drop-target');
      });
      el.addEventListener('dragleave', () => {
        el.classList.remove('drop-target');
      });
      el.addEventListener('drop', async (e) => {
        e.preventDefault();
        e.stopPropagation();
        el.classList.remove('drop-target');
        const files = Array.from(e.dataTransfer.files || [])
          .map((f) => window.trayDock.getPathForFile(f))
          .filter(Boolean);
        if (files.length) {
          await window.trayDock.createShortcutInFolder(folder.path, files);
        }
      });

      folderListEl.appendChild(el);
    });
  }

  reportSize();
}

// Mouse enter / leave on dock window
document.addEventListener('mouseenter', () => window.trayDock.dockMouseEnter());
document.addEventListener('mouseleave', () => window.trayDock.dockMouseLeave());

// Drop a folder anywhere on Dock panel to pin it
panelEl.addEventListener('dragover', (e) => {
  e.preventDefault();
  panelEl.classList.add('drag-over');
});
panelEl.addEventListener('dragleave', (e) => {
  if (!panelEl.contains(e.relatedTarget)) {
    panelEl.classList.remove('drag-over');
  }
});
panelEl.addEventListener('drop', async (e) => {
  e.preventDefault();
  panelEl.classList.remove('drag-over');
  const files = Array.from(e.dataTransfer.files || [])
    .map((f) => window.trayDock.getPathForFile(f))
    .filter(Boolean);
  for (const p of files) {
    await window.trayDock.pinFolderPath(p);
  }
});

// Drag handle to slide icon strip smoothly inside taskbar blank area
let dragging = false;
let startScreenX = 0;
let startScreenY = 0;

dragHandleEl.addEventListener('mousedown', (e) => {
  if (e.button !== 0) return;
  dragging = true;
  startScreenX = e.screenX;
  startScreenY = e.screenY;
  e.preventDefault();
});

window.addEventListener('mousemove', (e) => {
  if (!dragging) return;
  window.trayDock.dragDockDelta({
    dx: e.screenX - startScreenX,
    dy: e.screenY - startScreenY
  });
});

window.addEventListener('mouseup', () => {
  if (!dragging) return;
  dragging = false;
  window.trayDock.dragDockEnd();
});

// Action buttons
document.getElementById('btn-pick-root').addEventListener('click', () => {
  window.trayDock.pickRootFolder();
});

document.getElementById('btn-add-folder').addEventListener('click', () => {
  window.trayDock.pinFolderDialog();
});

document.getElementById('btn-settings').addEventListener('click', () => {
  window.trayDock.openSettings();
});

// Subscriptions
window.trayDock.onStateUpdated((state) => render(state));
window.trayDock.onActiveFolderChanged((folderPath) => {
  activeFolderPath = folderPath;
  document.querySelectorAll('.folder-item').forEach((el) => {
    el.classList.toggle('active', !!folderPath && el.dataset.path === folderPath);
  });
});

// Init
window.trayDock.getState().then(render);
