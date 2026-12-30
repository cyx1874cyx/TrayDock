const rootEl = document.getElementById('flyout-root');
const columnsWrapEl = document.getElementById('columns-wrap');

let currentConfig = {};
let currentEdge = 'left';
let currentLayout = { waY: 0, waHeight: 900, dockY: 300, dockHeight: 360, anchorY: 400, anchorHeight: 40 };
let isPinned = false;
let isVisible = false;
let isOverGlass = false;
let columns = []; // [{ folderPath, folderName, entries, searchQuery, searchVisible, openSubPath }]
let mainColEl = null; // Persistent glass capsule for Apple Dynamic Island morphing!
let subHoverTimer = null;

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
  root.style.setProperty('--surface-alpha', String(config.opacity ?? 0.86));
  root.style.setProperty('--accent', accent);
  root.style.setProperty('--accent-soft', hexToRgba(accent, 0.17));
  root.style.setProperty('--accent-border', hexToRgba(accent, 0.42));
}

function fallbackIconSvg(isDir) {
  if (isDir) {
    return `<svg viewBox="0 0 24 24" fill="none">
      <path d="M2.5 6.2A2.2 2.2 0 0 1 4.7 4h4.1a2 2 0 0 1 1.56.75l1.04 1.25a1 1 0 0 0 .78.37H19.3A2.2 2.2 0 0 1 21.5 8.57V17.8A2.2 2.2 0 0 1 19.3 20H4.7a2.2 2.2 0 0 1-2.2-2.2V6.2Z" fill="#fbbf24" fill-opacity="0.92"/>
      <path d="M2.5 9c0-.66.54-1.2 1.2-1.2h16.6c.66 0 1.2.54 1.2 1.2v8.8A2.2 2.2 0 0 1 19.3 20H4.7a2.2 2.2 0 0 1-2.2-2.2V9Z" fill="#eab308"/>
      <path d="M3.7 7.8h16.6c.66 0 1.2.54 1.2 1.2v.65h-19V9c0-.66.54-1.2 1.2-1.2Z" fill="#ffffff" fill-opacity="0.24"/>
    </svg>`;
  }
  return `<svg viewBox="0 0 24 24" fill="none" stroke="#94a3b8" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">
    <path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z"/>
    <polyline points="14 2 14 8 20 8"/>
  </svg>`;
}

// Measure the live list after layout. Offsets exclude the hover magnification
// and slide animation but include wrapped labels, tile padding and row gaps.
function layoutColumns(immediate = false) {
  const limit = Math.max(0, Math.trunc(Number(currentConfig.flyoutMaxVisibleItems) || 0));
  const available = Math.max(1, (currentLayout.waHeight || window.innerHeight) - 20);
  const sizes = Array.from(columnsWrapEl.children, el => {
    const list = el.querySelector('.col-body').lastElementChild;
    const count = list.childElementCount;
    const capped = limit > 0 && count > limit;
    const last = capped ? list.children[limit - 1] : list.lastElementChild;
    const bottom = parseFloat(getComputedStyle(list).paddingBottom);
    const rows = last ? last.offsetTop + last.offsetHeight + bottom : 0;
    const chrome = el.querySelector('.col-header').offsetHeight +
      el.querySelector('.search-bar').offsetHeight + (el.offsetHeight - el.clientHeight);
    // Leave one pixel for independently rounded fractional line heights.
    const natural = Math.ceil(rows + chrome) + 1;
    const height = Math.min(available, Math.max(106, natural));
    return { el, list, height, scroll: capped || natural > height };
  });
  if (!sizes.length) return;
  for (const { el, list, height, scroll } of sizes) {
    el.style.height = height + 'px';
    list.style.overflowY = scroll ? 'auto' : 'hidden';
    if (!scroll) list.scrollTop = 0;
  }
  positionWrap(Math.max(...sizes.map(size => size.height)), immediate);
}

function reportCapsuleRect(topY, capsuleHeight) {
  const count = columns.length;
  const totalWidth = 108 + (count - 1) * 112;
  const leftX = currentEdge === 'right' ? Math.max(0, window.innerWidth - totalWidth - 8) : 8;
  window.trayDock.flyoutCapsuleRect({
    x: leftX,
    y: Math.round(topY),
    width: totalWidth,
    height: Math.round(capsuleHeight)
  });
}

function positionWrap(capsuleHeight, immediate = false) {
  const waY = currentLayout.waY || 0;
  const waH = currentLayout.waHeight || window.innerHeight || 900;
  const pos = currentConfig.flyoutPosition || 'center';
  const oy = Number(currentConfig.flyoutOffsetY) || 0;

  let top = 0;
  if (pos === 'top') {
    top = 14 + oy;
  } else if (pos === 'bottom') {
    top = waH - capsuleHeight - 14 + oy;
  } else if (pos === 'follow-dock') {
    const dockRelY = (currentLayout.dockY || 0) - waY;
    top = dockRelY + Math.round(((currentLayout.dockHeight || 300) - capsuleHeight) / 2) + oy;
  } else if (pos === 'follow') {
    const anchorRelY = (currentLayout.anchorY || 0) - waY;
    top = anchorRelY + Math.round(((currentLayout.anchorHeight || 40) - capsuleHeight) / 2) + oy;
  } else {
    top = Math.round((waH - capsuleHeight) / 2) + oy;
  }

  top = Math.min(Math.max(10, top), Math.max(10, waH - capsuleHeight - 10));

  if (immediate) {
    columnsWrapEl.style.transition = 'none';
    columnsWrapEl.style.transform = `translate3d(0, ${Math.round(top)}px, 0)`;
    void columnsWrapEl.offsetHeight; // force reflow
    columnsWrapEl.style.transition = '';
  } else {
    columnsWrapEl.style.transform = `translate3d(0, ${Math.round(top)}px, 0)`;
  }

  reportCapsuleRect(top, capsuleHeight);
}

function reportCanvasWidth() {
  const count = columns.length;
  const w = count <= 1 ? 148 : count === 2 ? 264 : 380;
  window.trayDock.flyoutResize({ width: w, height: currentLayout.waHeight || 900 });
}

/**
 * Vertical macOS Dock magnification wave
 */
function attachVerticalDockWave(listEl) {
  let rafId = null;
  let lastY = 0;
  const RADIUS = 135;
  const MAX_SCALE = 0.36;
  const MAX_POP_X = 4;

  function updateWave() {
    rafId = null;
    const dir = currentEdge === 'right' ? -1 : 1;
    const tiles = listEl.querySelectorAll('.menu-item');
    for (const tile of tiles) {
      const icon = tile.querySelector('.item-icon');
      if (!icon) continue;
      const rect = tile.getBoundingClientRect();
      const cy = rect.top + rect.height / 2;
      const dist = Math.abs(lastY - cy);

      if (dist < RADIUS) {
        const t = 0.5 * (1 + Math.cos((Math.PI * dist) / RADIUS));
        const scale = 1 + MAX_SCALE * t;
        const popX = dir * MAX_POP_X * t;
        icon.style.transform = `translateX(${popX.toFixed(2)}px) scale(${scale.toFixed(3)})`;
        icon.style.filter =
          t > 0.4 ? `drop-shadow(0 6px 12px rgba(0, 0, 0, ${(0.25 + t * 0.32).toFixed(2)}))` : '';
      } else {
        icon.style.transform = '';
        icon.style.filter = '';
      }
    }
  }

  listEl.addEventListener('mousemove', (e) => {
    lastY = e.clientY;
    listEl.classList.add('dock-wave-active');
    if (!rafId) rafId = requestAnimationFrame(updateWave);
  });

  listEl.addEventListener('mouseleave', () => {
    if (rafId) {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
    listEl.classList.remove('dock-wave-active');
    listEl.querySelectorAll('.item-icon').forEach((icon) => {
      icon.style.transform = '';
      icon.style.filter = '';
    });
  });
}

function buildListLayer(col, colIndex) {
  const listEl = document.createElement('div');
  listEl.className = 'col-list';
  attachVerticalDockWave(listEl);

  const q = (col.searchQuery || '').trim().toLowerCase();
  const filtered = q
    ? col.entries.filter((it) => it.name.toLowerCase().includes(q) || it.rawName.toLowerCase().includes(q))
    : col.entries;

  if (!filtered.length) {
    const empty = document.createElement('div');
    empty.className = 'col-empty';
    empty.textContent = q ? '无匹配项' : '空目录\n可拖入文件';
    listEl.appendChild(empty);
    return listEl;
  }

  for (const item of filtered) {
    const tile = document.createElement('div');
    tile.className = 'menu-item';
    if (col.openSubPath && col.openSubPath === item.path) {
      tile.classList.add('sub-open');
    }
    tile.dataset.path = item.path;
    tile.title = item.rawName;

    const iconHtml = item.icon ? `<img src="${item.icon}" alt="" />` : fallbackIconSvg(item.isDir);
    const dirBadgeHtml = item.isDir
      ? `<span class="dir-badge"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"><polyline points="9 18 15 12 9 6"/></svg></span>`
      : '';

    tile.innerHTML = `
      <span class="item-icon">${iconHtml}${dirBadgeHtml}</span>
      <span class="item-name"></span>
    `;
    tile.querySelector('.item-name').textContent = item.name;

    tile.addEventListener('mouseenter', () => {
      clearTimeout(subHoverTimer);
      if (item.isDir) {
        subHoverTimer = setTimeout(() => openSubColumn(colIndex, item), 150);
      } else {
        subHoverTimer = setTimeout(() => closeSubColumnsAfter(colIndex), 180);
      }
    });

    tile.addEventListener('click', () => window.trayDock.openItem(item.path));
    tile.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      window.trayDock.showItemContextMenu(item);
    });

    listEl.appendChild(tile);
  }

  return listEl;
}

async function hydrateIcons(colIndex, entries, targetListEl) {
  const missing = entries.filter((e) => !e.icon).map((e) => ({ path: e.path, mtimeMs: e.mtimeMs }));
  if (!missing.length) return;

  const iconMap = await window.trayDock.getIcons(missing);
  const col = columns[colIndex];
  if (!col) return;

  for (const entry of col.entries) {
    if (iconMap[entry.path]) entry.icon = iconMap[entry.path];
  }

  if (!targetListEl || !targetListEl.isConnected) return;
  targetListEl.querySelectorAll('.menu-item').forEach((tile) => {
    const p = tile.dataset.path;
    if (iconMap[p]) {
      const iconBox = tile.querySelector('.item-icon');
      if (iconBox) {
        const badge = iconBox.querySelector('.dir-badge');
        iconBox.innerHTML = `<img src="${iconMap[p]}" alt="" />`;
        if (badge) iconBox.appendChild(badge);
      }
    }
  });
}

function createGlassColumnShell(colIndex) {
  const colEl = document.createElement('div');
  colEl.className = `flyout-column glass-panel ${colIndex > 0 ? 'sub-column' : ''}`;
  colEl.innerHTML = `
    <div class="col-header">
      <div class="col-title"></div>
      <div class="col-header-actions">
        ${
          colIndex === 0
            ? `<button class="icon-btn btn-pin" title="固定展开">
                <span class="fluent" aria-hidden="true">&#xE718;</span>
              </button>`
            : ''
        }
        <button class="icon-btn btn-search" title="筛选">
          <span class="fluent" aria-hidden="true">&#xE721;</span>
        </button>
        <button class="icon-btn btn-explorer" title="打开目录">
          <span class="fluent" aria-hidden="true">&#xE8B7;</span>
        </button>
        ${
          colIndex === 0
            ? `<button class="icon-btn btn-close" title="关闭 (Esc)">
                <span class="fluent" aria-hidden="true">&#xE711;</span>
              </button>`
            : ''
        }
      </div>
    </div>
    <div class="search-bar hidden">
      <input type="text" class="search-input" placeholder="搜索..." />
    </div>
    <div class="col-body"></div>
  `;

  const pinBtn = colEl.querySelector('.btn-pin');
  if (pinBtn) pinBtn.addEventListener('click', () => window.trayDock.flyoutSetPinned(!isPinned));

  const closeBtn = colEl.querySelector('.btn-close');
  if (closeBtn) closeBtn.addEventListener('click', () => window.trayDock.flyoutClose());

  colEl.querySelector('.btn-explorer').addEventListener('click', () => {
    const col = columns[colIndex];
    if (col) window.trayDock.openItem(col.folderPath);
  });

  const searchBar = colEl.querySelector('.search-bar');
  const searchInput = colEl.querySelector('.search-input');
  colEl.querySelector('.btn-search').addEventListener('click', () => {
    const col = columns[colIndex];
    if (!col) return;
    col.searchVisible = !col.searchVisible;
    searchBar.classList.toggle('hidden', !col.searchVisible);
    if (col.searchVisible) {
      searchInput.focus();
    } else {
      col.searchQuery = '';
      searchInput.value = '';
      swapColumnBody(colEl, col, colIndex, 0, false);
    }
    layoutColumns();
  });

  searchInput.addEventListener('input', () => {
    const col = columns[colIndex];
    if (!col) return;
    col.searchQuery = searchInput.value;
    swapColumnBody(colEl, col, colIndex, 0, false);
    layoutColumns();
  });

  // Drag & drop files into glass capsule to create shortcuts
  colEl.addEventListener('dragover', (e) => {
    e.preventDefault();
    colEl.classList.add('drop-active');
  });
  colEl.addEventListener('dragleave', (e) => {
    if (!colEl.contains(e.relatedTarget)) colEl.classList.remove('drop-active');
  });
  colEl.addEventListener('drop', async (e) => {
    e.preventDefault();
    colEl.classList.remove('drop-active');
    const col = columns[colIndex];
    if (!col) return;
    const paths = Array.from(e.dataTransfer.files || [])
      .map((f) => window.trayDock.getPathForFile(f))
      .filter(Boolean);
    if (!paths.length) return;
    const changed = await window.trayDock.createShortcutInFolder(col.folderPath, paths);
    if (changed) {
      col.entries = await window.trayDock.listFolder(col.folderPath);
      const list = swapColumnBody(colEl, col, colIndex, 0, false);
      hydrateIcons(colIndex, col.entries, list);
      layoutColumns();
    }
  });

  return colEl;
}

function syncColumnHeader(colEl, col) {
  const showTitle = currentConfig.showFlyoutTitle !== false;
  const showActions = currentConfig.showFlyoutActions !== false;
  const header = colEl.querySelector('.col-header');
  const titleEl = colEl.querySelector('.col-title');
  const actionsEl = colEl.querySelector('.col-header-actions');

  header.classList.toggle('hidden', !showTitle && !showActions);
  titleEl.classList.toggle('hidden', !showTitle);
  actionsEl.classList.toggle('hidden', !showActions);

  titleEl.textContent = col.folderName;
  titleEl.title = col.folderPath;

  const pinBtn = colEl.querySelector('.btn-pin');
  if (pinBtn) {
    pinBtn.classList.toggle('pinned-active', isPinned);
    pinBtn.title = isPinned ? '已固定（点击取消固定）' : '固定展开（鼠标移开不消失）';
  }

  colEl.classList.remove('size-compact', 'size-normal', 'size-large');
  colEl.classList.add(`size-${currentConfig.itemSize || 'normal'}`);
}

/**
 * Apple optical blur cross-dissolve between old and new folder lists inside the persistent glass capsule!
 */
function swapColumnBody(colEl, col, colIndex, direction = 0, animate = true) {
  const body = colEl.querySelector('.col-body');
  const oldLayers = Array.from(body.querySelectorAll('.col-list:not(.layer-leaving)'));
  const newLayer = buildListLayer(col, colIndex);

  if (animate && oldLayers.length) {
    const slideFrom = direction > 0 ? '14px' : direction < 0 ? '-14px' : '8px';
    const slideTo = direction > 0 ? '-14px' : direction < 0 ? '14px' : '-8px';
    for (const old of oldLayers) {
      old.style.setProperty('--slide-to', slideTo);
      old.classList.remove('layer-entering');
      old.classList.add('layer-leaving');
      setTimeout(() => old.remove(), 220);
    }
    newLayer.style.setProperty('--slide-from', slideFrom);
    newLayer.classList.add('layer-entering');
  } else {
    body.innerHTML = '';
  }

  body.appendChild(newLayer);
  return newLayer;
}

async function openSubColumn(parentColIndex, item) {
  if (parentColIndex >= 2) return;
  const parent = columns[parentColIndex];
  if (!parent) return;

  parent.openSubPath = item.path;
  const entries = await window.trayDock.listFolder(item.path);
  if (!columns[parentColIndex] || columns[parentColIndex].openSubPath !== item.path) return;

  closeSubColumnsAfter(parentColIndex);
  const subCol = {
    folderPath: item.path,
    folderName: item.name,
    entries,
    searchQuery: '',
    searchVisible: false,
    openSubPath: null
  };
  columns.push(subCol);

  const subEl = createGlassColumnShell(parentColIndex + 1);
  syncColumnHeader(subEl, subCol);
  const list = swapColumnBody(subEl, subCol, parentColIndex + 1, 0, false);
  columnsWrapEl.appendChild(subEl);
  layoutColumns();

  reportCanvasWidth();
  hydrateIcons(parentColIndex + 1, entries, list);
}

function closeSubColumnsAfter(colIndex) {
  if (columns.length <= colIndex + 1) return;
  if (columns[colIndex]) columns[colIndex].openSubPath = null;
  columns = columns.slice(0, colIndex + 1);
  while (columnsWrapEl.children.length > colIndex + 1) {
    columnsWrapEl.lastElementChild.remove();
  }
  layoutColumns();
  reportCanvasWidth();
}

// Report user activity (throttled) so 15s idle auto-close resets while interacting with flyout
let lastActivitySent = 0;
function notifyActivity() {
  const now = Date.now();
  if (now - lastActivitySent > 800) {
    lastActivitySent = now;
    window.trayDock.flyoutActivity();
  }
}

document.addEventListener('wheel', notifyActivity, { passive: true });
document.addEventListener('keydown', notifyActivity);
document.addEventListener('mousedown', notifyActivity);

// Selective mouse pass-through: transparent space above/below the glass capsule passes clicks straight through!
document.addEventListener('mousemove', (e) => {
  if (!isVisible) return;
  const over = !!e.target.closest('.flyout-column');
  if (over) notifyActivity();
  if (over !== isOverGlass) {
    isOverGlass = over;
    window.trayDock.flyoutSetIgnoreMouse(!over);
    if (over) {
      window.trayDock.flyoutMouseEnter();
    } else {
      window.trayDock.flyoutMouseLeave();
    }
  }
});

document.addEventListener('mouseleave', () => {
  if (isOverGlass) {
    isOverGlass = false;
    window.trayDock.flyoutSetIgnoreMouse(true);
    window.trayDock.flyoutMouseLeave();
  }
});

document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape') window.trayDock.flyoutClose();
});

window.trayDock.onFlyoutShow(({ folder, entries, edge, config, pinned, isSwitching, direction, layout }) => {
  clearTimeout(subHoverTimer);
  currentConfig = config || {};
  currentEdge = edge || 'left';
  if (layout) currentLayout = layout;
  isPinned = !!pinned;
  applyTheme(currentConfig);

  const wasHidden = !isVisible || !mainColEl || !mainColEl.isConnected;
  isVisible = true;
  rootEl.className = `flyout-root edge-${currentEdge}`;

  rootEl.classList.toggle('click-open', isPinned);

  // Close any stale sub-columns when switching root folder
  while (columnsWrapEl.children.length > 1) {
    columnsWrapEl.lastElementChild.remove();
  }

  const mainCol = {
    folderPath: folder.path,
    folderName: folder.name,
    entries: entries || [],
    searchQuery: '',
    searchVisible: false,
    openSubPath: null
  };
  columns = [mainCol];

  if (!mainColEl || !mainColEl.isConnected) {
    columnsWrapEl.innerHTML = '';
    mainColEl = createGlassColumnShell(0);
    columnsWrapEl.appendChild(mainColEl);
  }

  // Reset search bar
  mainColEl.querySelector('.search-bar').classList.add('hidden');
  mainColEl.querySelector('.search-input').value = '';

  syncColumnHeader(mainColEl, mainCol);

  if (wasHidden) {
    rootEl.classList.add('is-hidden');
    mainColEl.style.transition = 'none';
  }
  const list = swapColumnBody(mainColEl, mainCol, 0, direction || 0, !wasHidden && !!isSwitching);
  layoutColumns(wasHidden);
  hydrateIcons(0, entries || [], list);
  if (wasHidden) {
    // positionWrap already flushed the hidden style. A click can reveal it now.
    const reveal = () => {
      if (!isVisible) return;
      mainColEl.style.transition = '';
      rootEl.classList.remove('is-hidden');
    };
    if (isPinned) reveal();
    else requestAnimationFrame(reveal);
  }

  reportCanvasWidth();
});

window.trayDock.onFlyoutPinChanged((pinned) => {
  isPinned = !!pinned;
  if (mainColEl && columns[0]) syncColumnHeader(mainColEl, columns[0]);
});

window.trayDock.onFlyoutLayoutUpdate((layout) => {
  currentLayout = layout;
  if (isVisible && mainColEl && columns[0]) {
    layoutColumns();
  }
});

window.trayDock.onFlyoutHide(() => {
  clearTimeout(subHoverTimer);
  isPinned = false;
  isVisible = false;
  isOverGlass = false;
  window.trayDock.flyoutSetIgnoreMouse(true);
  rootEl.classList.add('is-hidden');
});
