const fs = require('fs');
const path = require('path');
const { app } = require('electron');

const DEFAULT_CONFIG = {
  // Root folder whose immediate subfolders appear on the Dock (SystemTrayMenu style)
  rootFolder: '',
  // Extra individually pinned folders (each: { path, name, color, icon })
  pinnedFolders: [],
  // Hidden subfolder paths from rootFolder
  hiddenFolders: [],
  // Custom display order of normalized folder paths on the Dock
  folderOrder: [],
  // Custom folder overrides keyed by normalized path: { label, color, emoji }
  folderMeta: {},
  // Dock placement: 'auto' | 'left' | 'bottom' | 'right' | 'top'
  dockEdge: 'auto',
  // Offset along the dock edge in pixels (null = centered)
  dockOffset: null,
  // Margin from the taskbar / screen edge
  dockGap: 6,
  // Embed directly on top of the Windows taskbar blank space (seamless icons)
  embedInTaskbar: true,
  // Max icons visible before scrolling (0 = show all without scrolling)
  maxVisibleIcons: 0,
  // Taskbar icon button size: 'small' (34px) | 'normal' (40px) | 'large' (44px)
  dockIconSize: 'normal',
  // 'icon-only' (seamless taskbar icons) | 'compact' | 'labeled'
  dockStyle: 'icon-only',
  // Always on top
  alwaysOnTop: true,
  // Hover delays in ms
  hoverOpenDelay: 70,
  hoverCloseDelay: 260,
  // Visual theme
  opacity: 0.86,
  accentColor: '#38bdf8',
  itemSize: 'normal', // 'compact' | 'normal' | 'large'
  // File listing & flyout minimalism/layout
  showFlyoutTitle: true,
  showFlyoutActions: true,
  flyoutMaxVisibleItems: 0, // 0 = auto fit screen height, >0 = exact visible count
  flyoutPosition: 'center', // 'center' | 'top' | 'bottom' | 'follow'
  flyoutOffsetX: 0,
  flyoutOffsetY: 0,
  showHiddenFiles: false,
  hideShortcutExt: true,
  hideAllExt: false,
  closeAfterLaunch: true,
  autoStart: false
};

class ConfigStore {
  constructor() {
    this.configPath = path.join(app.getPath('userData'), 'traydock-config.json');
    this.data = this._load();
  }

  _load() {
    try {
      if (fs.existsSync(this.configPath)) {
        const raw = fs.readFileSync(this.configPath, 'utf-8');
        const parsed = JSON.parse(raw);
        return { ...DEFAULT_CONFIG, ...parsed };
      }
    } catch (err) {
      console.error('Failed to load config:', err);
    }
    return { ...DEFAULT_CONFIG };
  }

  save() {
    try {
      const dir = path.dirname(this.configPath);
      if (!fs.existsSync(dir)) {
        fs.mkdirSync(dir, { recursive: true });
      }
      fs.writeFileSync(this.configPath, JSON.stringify(this.data, null, 2), 'utf-8');
    } catch (err) {
      console.error('Failed to save config:', err);
    }
  }

  get() {
    return this.data;
  }

  update(partial) {
    this.data = { ...this.data, ...partial };
    this.save();
    return this.data;
  }
}

module.exports = { ConfigStore, DEFAULT_CONFIG };
