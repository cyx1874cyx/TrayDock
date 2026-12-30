const EDGE_LABELS = {
  left: '屏幕左侧',
  bottom: '屏幕底部',
  right: '屏幕右侧',
  top: '屏幕顶部'
};

let state = null;
let editingFolder = null;

function renderFolderPreviewHtml(f) {
  if (f.customIcon) {
    return `<img src="${f.customIcon}" alt="" />`;
  }
  return window.TRAYDOCK_ICONS.renderPresetSvg(f.iconPreset, f.color, f.name);
}

function openIconModal(folder) {
  editingFolder = folder;
  const modal = document.getElementById('icon-modal');
  document.getElementById('icon-modal-title').textContent = `更改图标 · ${folder.name}`;
  const guessed = window.TRAYDOCK_ICONS.guessPresetForName(folder.name);
  const currentPresetId = folder.iconPreset || guessed.id;
  const currentColor = folder.color || (window.TRAYDOCK_ICONS.getPresetById(currentPresetId)?.defaultColor || '#38bdf8');
  document.getElementById('modal-icon-color').value = currentColor;

  const grid = document.getElementById('icon-grid');
  grid.innerHTML = '';

  for (const preset of window.TRAYDOCK_ICONS.presets) {
    const btn = document.createElement('button');
    btn.className = 'icon-choice';
    btn.title = preset.label;
    if (!folder.customIcon && currentPresetId === preset.id) {
      btn.classList.add('selected');
    }
    btn.innerHTML = `
      ${window.TRAYDOCK_ICONS.renderPresetSvg(preset.id, null, '')}
      <span class="icon-choice-label">${preset.label.split(' · ')[0]}</span>
    `;
    btn.addEventListener('click', async () => {
      await window.trayDock.updateFolderMeta(folder.path, {
        iconPreset: preset.id,
        customIcon: null,
        color: null
      });
      modal.classList.add('hidden');
    });
    grid.appendChild(btn);
  }

  modal.classList.remove('hidden');
}

// Sidebar tab switching (MD3 Navigation Pills)
document.querySelectorAll('.md-nav-pill').forEach((btn) => {
  btn.addEventListener('click', () => {
    document.querySelectorAll('.md-nav-pill').forEach((b) => b.classList.remove('active'));
    document.querySelectorAll('.tab-panel').forEach((p) => p.classList.remove('active'));
    btn.classList.add('active');
    document.querySelector('.md-content').scrollTop = 0;
    document.getElementById(`tab-${btn.dataset.tab}`).classList.add('active');
  });
});

function renderSettings(s) {
  state = s;
  const { config, folders, detectedTaskbarEdge } = s;

  // Apply accent
  document.documentElement.style.setProperty('--accent', config.accentColor || '#38bdf8');

  // Folders tab
  document.getElementById('root-folder-display').textContent =
    config.rootFolder || '尚未选择根目录';

  const pinnedListEl = document.getElementById('pinned-list');
  pinnedListEl.innerHTML = '';

  if (!folders || !folders.length) {
    pinnedListEl.innerHTML = '<div class="empty-hint">暂无固定文件夹，点击右上角“+ 固定文件夹”或选择收纳根目录</div>';
  } else {
    let dragSrcIndex = -1;

    const commitOrder = (fromIdx, toIdx) => {
      if (fromIdx === toIdx || fromIdx < 0 || toIdx < 0 || toIdx >= folders.length) return;
      const paths = folders.map((item) => item.path);
      const [moved] = paths.splice(fromIdx, 1);
      paths.splice(toIdx, 0, moved);
      window.trayDock.reorderFolders(paths);
    };

    folders.forEach((f, idx) => {
      const row = document.createElement('div');
      row.className = 'pinned-item';
      row.draggable = true;
      row.innerHTML = `
        <span class="drag-grip" title="按住上下拖动排序">
          <svg viewBox="0 0 16 16" width="14" height="14" fill="currentColor">
            <circle cx="5.5" cy="4" r="1.2"/><circle cx="10.5" cy="4" r="1.2"/>
            <circle cx="5.5" cy="8" r="1.2"/><circle cx="10.5" cy="8" r="1.2"/>
            <circle cx="5.5" cy="12" r="1.2"/><circle cx="10.5" cy="12" r="1.2"/>
          </svg>
        </span>
        <div class="pinned-preview" title="点击更改图标">${renderFolderPreviewHtml(f)}</div>
        <div class="pinned-info">
          <div class="pinned-name">
            <span class="name-text"></span>
            <span class="pinned-badge">${f.source === 'root' ? '根目录' : '手动固定'}</span>
          </div>
          <div class="pinned-path"></div>
        </div>
        <div class="pinned-actions">
          <button class="order-btn btn-up" title="上移" ${idx === 0 ? 'disabled' : ''}>
            <span class="fluent" aria-hidden="true">&#xE70E;</span>
          </button>
          <button class="order-btn btn-down" title="下移" ${idx === folders.length - 1 ? 'disabled' : ''}>
            <span class="fluent" aria-hidden="true">&#xE70D;</span>
          </button>
          <button class="btn-chip btn-change-icon">换图标</button>
          <button class="order-btn btn-remove" title="移除" aria-label="移除"><span class="fluent" aria-hidden="true">&#xE74D;</span></button>
        </div>
      `;
      row.querySelector('.name-text').textContent = f.name;
      row.querySelector('.name-text').title = f.name;
      row.querySelector('.pinned-path').textContent = f.path;
      row.querySelector('.pinned-path').title = f.path;

      row.querySelector('.btn-up').addEventListener('click', () => commitOrder(idx, idx - 1));
      row.querySelector('.btn-down').addEventListener('click', () => commitOrder(idx, idx + 1));
      row.querySelector('.pinned-preview').addEventListener('click', () => openIconModal(f));
      row.querySelector('.btn-change-icon').addEventListener('click', () => openIconModal(f));
      row.querySelector('.btn-remove').addEventListener('click', () => {
        window.trayDock.unpinFolder(f.path);
      });

      // Drag & drop sorting
      row.addEventListener('dragstart', (e) => {
        dragSrcIndex = idx;
        row.classList.add('dragging');
        e.dataTransfer.effectAllowed = 'move';
        e.dataTransfer.setData('text/plain', String(idx));
      });
      row.addEventListener('dragend', () => {
        row.classList.remove('dragging');
        pinnedListEl.querySelectorAll('.pinned-item').forEach((el) => {
          el.classList.remove('drag-over-top', 'drag-over-bottom');
        });
      });
      row.addEventListener('dragover', (e) => {
        e.preventDefault();
        if (dragSrcIndex === -1 || dragSrcIndex === idx) return;
        const rect = row.getBoundingClientRect();
        const isAfter = e.clientY > rect.top + rect.height / 2;
        row.classList.toggle('drag-over-top', !isAfter);
        row.classList.toggle('drag-over-bottom', isAfter);
      });
      row.addEventListener('dragleave', () => {
        row.classList.remove('drag-over-top', 'drag-over-bottom');
      });
      row.addEventListener('drop', (e) => {
        e.preventDefault();
        row.classList.remove('drag-over-top', 'drag-over-bottom');
        if (dragSrcIndex === -1 || dragSrcIndex === idx) return;
        const rect = row.getBoundingClientRect();
        const isAfter = e.clientY > rect.top + rect.height / 2;
        let targetIdx = isAfter ? idx + 1 : idx;
        if (dragSrcIndex < targetIdx) targetIdx -= 1;
        commitOrder(dragSrcIndex, targetIdx);
        dragSrcIndex = -1;
      });

      pinnedListEl.appendChild(row);
    });
  }

  // Dock tab
  document.getElementById('chk-embed-taskbar').checked = config.embedInTaskbar !== false;
  document.getElementById('sel-max-icons').value = String(config.maxVisibleIcons ?? 0);
  document.getElementById('sel-dock-icon-size').value = config.dockIconSize || 'normal';
  const dockGap = config.dockIconGap ?? 3;
  const rngDockGap = document.getElementById('rng-dock-gap');
  if (rngDockGap) {
    rngDockGap.value = String(dockGap);
    const gapVal = document.getElementById('dock-gap-val');
    if (gapVal) gapVal.textContent = String(dockGap);
  }
  const chkDockWave = document.getElementById('chk-dock-wave');
  if (chkDockWave) chkDockWave.checked = config.dockWaveAnimation !== false;
  const chkDockHit = document.getElementById('chk-dock-hit-expand');
  if (chkDockHit) chkDockHit.checked = config.dockExpandHitArea !== false;
  document.getElementById('detected-edge-hint').textContent =
    `当前自动检测任务栏位置：${EDGE_LABELS[detectedTaskbarEdge] || '屏幕左侧'}`;
  document.getElementById('sel-dock-edge').value = config.dockEdge || 'auto';
  document.getElementById('sel-dock-style').value = config.dockStyle || 'labeled';
  document.getElementById('chk-always-on-top').checked = !!config.alwaysOnTop;

  // Flyout minimalism & position
  document.getElementById('chk-show-flyout-title').checked = config.showFlyoutTitle !== false;
  document.getElementById('chk-show-flyout-actions').checked = config.showFlyoutActions !== false;
  document.getElementById('sel-flyout-max-items').value = String(config.flyoutMaxVisibleItems ?? 0);
  document.getElementById('sel-flyout-pos').value = config.flyoutPosition || 'center';
  document.getElementById('rng-flyout-oy').value = config.flyoutOffsetY ?? 0;
  document.getElementById('flyout-oy-val').textContent = String(config.flyoutOffsetY ?? 0);
  document.getElementById('rng-flyout-ox').value = config.flyoutOffsetX ?? 0;
  document.getElementById('flyout-ox-val').textContent = String(config.flyoutOffsetX ?? 0);

  // Appearance tab
  const chkAcrylic = document.getElementById('chk-native-acrylic');
  if (chkAcrylic) chkAcrylic.checked = !!config.nativeAcrylic;
  const opPct = Math.round((config.opacity ?? 0.86) * 100);
  document.getElementById('rng-opacity').value = opPct;
  document.getElementById('opacity-val').textContent = `${opPct}%`;
  document.getElementById('sel-item-size').value = config.itemSize || 'normal';

  document.querySelectorAll('.swatch').forEach((sw) => {
    sw.classList.toggle('active', sw.dataset.color.toLowerCase() === (config.accentColor || '#38bdf8').toLowerCase());
  });

  // Behavior tab
  document.getElementById('rng-open-delay').value = config.hoverOpenDelay ?? 70;
  document.getElementById('open-delay-val').textContent = String(config.hoverOpenDelay ?? 70);
  document.getElementById('rng-close-delay').value = config.hoverCloseDelay ?? 260;
  document.getElementById('close-delay-val').textContent = String(config.hoverCloseDelay ?? 260);
  document.getElementById('chk-hide-shortcut-ext').checked = !!config.hideShortcutExt;
  document.getElementById('chk-hide-all-ext').checked = !!config.hideAllExt;
  document.getElementById('chk-close-after-launch').checked = !!config.closeAfterLaunch;
  document.getElementById('chk-auto-start').checked = !!config.autoStart;
}

// Event bindings
document.getElementById('btn-choose-root').addEventListener('click', () => {
  window.trayDock.pickRootFolder();
});

document.getElementById('btn-clear-root').addEventListener('click', () => {
  window.trayDock.updateConfig({ rootFolder: '', hiddenFolders: [] });
});

document.getElementById('btn-pin-more').addEventListener('click', () => {
  window.trayDock.pinFolderDialog();
});

document.getElementById('chk-embed-taskbar').addEventListener('change', (e) => {
  window.trayDock.updateConfig({ embedInTaskbar: e.target.checked, dockOffset: null });
});

document.getElementById('sel-max-icons').addEventListener('change', (e) => {
  window.trayDock.updateConfig({ maxVisibleIcons: Number(e.target.value) });
});

document.getElementById('sel-dock-icon-size').addEventListener('change', (e) => {
  window.trayDock.updateConfig({ dockIconSize: e.target.value });
});

const rngDockGapEl = document.getElementById('rng-dock-gap');
if (rngDockGapEl) {
  rngDockGapEl.addEventListener('input', (e) => {
    const val = Number(e.target.value);
    const gapVal = document.getElementById('dock-gap-val');
    if (gapVal) gapVal.textContent = String(val);
    window.trayDock.updateConfig({ dockIconGap: val });
  });
}

const chkDockWaveEl = document.getElementById('chk-dock-wave');
if (chkDockWaveEl) {
  chkDockWaveEl.addEventListener('change', (e) => {
    window.trayDock.updateConfig({ dockWaveAnimation: e.target.checked });
  });
}

const chkDockHitEl = document.getElementById('chk-dock-hit-expand');
if (chkDockHitEl) {
  chkDockHitEl.addEventListener('change', (e) => {
    window.trayDock.updateConfig({ dockExpandHitArea: e.target.checked });
  });
}

// Icon Modal actions
document.getElementById('btn-close-modal').addEventListener('click', () => {
  document.getElementById('icon-modal').classList.add('hidden');
});

document.getElementById('icon-modal').addEventListener('click', (e) => {
  if (e.target.id === 'icon-modal') {
    e.target.classList.add('hidden');
  }
});

document.getElementById('btn-upload-icon').addEventListener('click', async () => {
  if (!editingFolder) return;
  const res = await window.trayDock.pickCustomIcon(editingFolder.path);
  if (res) {
    document.getElementById('icon-modal').classList.add('hidden');
  }
});

document.getElementById('modal-icon-color').addEventListener('change', async (e) => {
  if (!editingFolder) return;
  await window.trayDock.updateFolderMeta(editingFolder.path, {
    color: e.target.value,
    customIcon: null
  });
});

document.getElementById('btn-reset-icon').addEventListener('click', async () => {
  if (!editingFolder) return;
  await window.trayDock.updateFolderMeta(editingFolder.path, {
    iconPreset: null,
    customIcon: null,
    color: null
  });
  document.getElementById('icon-modal').classList.add('hidden');
});

window.trayDock.onFocusFolderIcon((folderPath) => {
  if (!state || !state.folders) return;
  const found = state.folders.find((f) => f.path === folderPath);
  if (found) {
    // Ensure folders tab is active
    document.querySelectorAll('.md-nav-pill').forEach((b) => b.classList.toggle('active', b.dataset.tab === 'folders'));
    document.querySelectorAll('.tab-panel').forEach((p) => p.classList.toggle('active', p.id === 'tab-folders'));
    openIconModal(found);
  }
});

document.getElementById('sel-dock-edge').addEventListener('change', (e) => {
  window.trayDock.updateConfig({ dockEdge: e.target.value, dockOffset: null });
});

document.getElementById('sel-dock-style').addEventListener('change', (e) => {
  window.trayDock.updateConfig({ dockStyle: e.target.value });
});

document.getElementById('btn-reset-offset').addEventListener('click', () => {
  window.trayDock.updateConfig({ dockOffset: null });
});

document.getElementById('chk-always-on-top').addEventListener('change', (e) => {
  window.trayDock.updateConfig({ alwaysOnTop: e.target.checked });
});

// Flyout minimalism & position events
document.getElementById('chk-show-flyout-title').addEventListener('change', (e) => {
  window.trayDock.updateConfig({ showFlyoutTitle: e.target.checked });
});

document.getElementById('chk-show-flyout-actions').addEventListener('change', (e) => {
  window.trayDock.updateConfig({ showFlyoutActions: e.target.checked });
});

document.getElementById('sel-flyout-max-items').addEventListener('change', (e) => {
  window.trayDock.updateConfig({ flyoutMaxVisibleItems: Number(e.target.value) });
});

document.getElementById('sel-flyout-pos').addEventListener('change', (e) => {
  window.trayDock.updateConfig({ flyoutPosition: e.target.value });
});

document.getElementById('rng-flyout-oy').addEventListener('input', (e) => {
  const val = Number(e.target.value);
  document.getElementById('flyout-oy-val').textContent = String(val);
  window.trayDock.updateConfig({ flyoutOffsetY: val });
});

document.getElementById('rng-flyout-ox').addEventListener('input', (e) => {
  const val = Number(e.target.value);
  document.getElementById('flyout-ox-val').textContent = String(val);
  window.trayDock.updateConfig({ flyoutOffsetX: val });
});

document.getElementById('btn-reset-flyout-pos').addEventListener('click', () => {
  document.getElementById('rng-flyout-oy').value = 0;
  document.getElementById('flyout-oy-val').textContent = '0';
  document.getElementById('rng-flyout-ox').value = 0;
  document.getElementById('flyout-ox-val').textContent = '0';
  window.trayDock.updateConfig({ flyoutOffsetX: 0, flyoutOffsetY: 0, flyoutPosition: 'center' });
});

const chkAcrylicEl = document.getElementById('chk-native-acrylic');
if (chkAcrylicEl) {
  chkAcrylicEl.addEventListener('change', (e) => {
    window.trayDock.updateConfig({ nativeAcrylic: e.target.checked });
  });
}

document.getElementById('rng-opacity').addEventListener('input', (e) => {
  const val = Number(e.target.value);
  document.getElementById('opacity-val').textContent = `${val}%`;
  window.trayDock.updateConfig({ opacity: val / 100 });
});

document.querySelectorAll('.swatch').forEach((sw) => {
  sw.addEventListener('click', () => {
    window.trayDock.updateConfig({ accentColor: sw.dataset.color });
  });
});

document.getElementById('sel-item-size').addEventListener('change', (e) => {
  window.trayDock.updateConfig({ itemSize: e.target.value });
});

document.getElementById('rng-open-delay').addEventListener('input', (e) => {
  const val = Number(e.target.value);
  document.getElementById('open-delay-val').textContent = String(val);
  window.trayDock.updateConfig({ hoverOpenDelay: val });
});

document.getElementById('rng-close-delay').addEventListener('input', (e) => {
  const val = Number(e.target.value);
  document.getElementById('close-delay-val').textContent = String(val);
  window.trayDock.updateConfig({ hoverCloseDelay: val });
});

document.getElementById('chk-hide-shortcut-ext').addEventListener('change', (e) => {
  window.trayDock.updateConfig({ hideShortcutExt: e.target.checked });
});

document.getElementById('chk-hide-all-ext').addEventListener('change', (e) => {
  window.trayDock.updateConfig({ hideAllExt: e.target.checked });
});

document.getElementById('chk-close-after-launch').addEventListener('change', (e) => {
  window.trayDock.updateConfig({ closeAfterLaunch: e.target.checked });
});

document.getElementById('chk-auto-start').addEventListener('change', (e) => {
  window.trayDock.updateConfig({ autoStart: e.target.checked });
});

window.trayDock.onStateUpdated(renderSettings);
window.trayDock.getState().then(renderSettings);
