const { screen } = require('electron');

/**
 * Detect which screen edge the Windows taskbar occupies by comparing
 * primaryDisplay.bounds and primaryDisplay.workArea.
 */
function detectTaskbarEdge(display = screen.getPrimaryDisplay()) {
  const { bounds, workArea } = display;
  if (workArea.x > bounds.x) return 'left';
  if (workArea.y > bounds.y) return 'top';
  if (workArea.width < bounds.width && workArea.x === bounds.x) return 'right';
  if (workArea.height < bounds.height && workArea.y === bounds.y) return 'bottom';
  return 'left';
}

function resolveDockEdge(configEdge, display = screen.getPrimaryDisplay()) {
  if (!configEdge || configEdge === 'auto') {
    return detectTaskbarEdge(display);
  }
  return configEdge;
}

/**
 * Return the exact rectangle of the Windows taskbar on the detected/selected edge.
 */
function getTaskbarRect(edge, display = screen.getPrimaryDisplay()) {
  const { bounds, workArea } = display;
  const DEFAULT_THICKNESS = 48;

  if (edge === 'left') {
    const thickness = workArea.x > bounds.x ? workArea.x - bounds.x : DEFAULT_THICKNESS;
    return { x: bounds.x, y: bounds.y, width: thickness, height: bounds.height };
  }
  if (edge === 'right') {
    const rightGap = (bounds.x + bounds.width) - (workArea.x + workArea.width);
    const thickness = rightGap > 0 ? rightGap : DEFAULT_THICKNESS;
    return { x: bounds.x + bounds.width - thickness, y: bounds.y, width: thickness, height: bounds.height };
  }
  if (edge === 'top') {
    const thickness = workArea.y > bounds.y ? workArea.y - bounds.y : DEFAULT_THICKNESS;
    return { x: bounds.x, y: bounds.y, width: bounds.width, height: thickness };
  }
  // bottom
  const bottomGap = (bounds.y + bounds.height) - (workArea.y + workArea.height);
  const thickness = bottomGap > 0 ? bottomGap : DEFAULT_THICKNESS;
  return { x: bounds.x, y: bounds.y + bounds.height - thickness, width: bounds.width, height: thickness };
}

/**
 * Compute Dock window bounds:
 * - In 'taskbar-overlay' mode (default): sits directly ON TOP of the taskbar's blank space,
 *   matching the taskbar thickness so icons blend seamlessly into the taskbar!
 * - In 'floating' mode: floats just outside the taskbar inside workArea.
 */
function computeDockBounds({
  edge,
  width,
  height,
  offset,
  gap = 6,
  embedInTaskbar = true,
  display = screen.getPrimaryDisplay()
}) {
  const tb = getTaskbarRect(edge, display);
  const wa = display.workArea;

  if (embedInTaskbar) {
    const isVertical = edge === 'left' || edge === 'right';
    if (isVertical) {
      const w = tb.width;
      const maxH = Math.max(80, tb.height - 60);
      const h = Math.min(Math.round(height), maxH);
      // Default to ~54% down the taskbar (right in the blank middle gap between pinned apps and tray!)
      const defaultY = tb.y + Math.round((tb.height - h) * 0.54);
      const y =
        offset !== null && offset !== undefined
          ? Math.min(Math.max(tb.y + 4, tb.y + offset), tb.y + tb.height - h - 4)
          : defaultY;
      return { x: Math.round(tb.x), y: Math.round(y), width: Math.round(w), height: h };
    } else {
      const h = tb.height;
      const maxW = Math.max(80, tb.width - 120);
      const w = Math.min(Math.round(width), maxW);
      const defaultX = tb.x + Math.round((tb.width - w) * 0.62);
      const x =
        offset !== null && offset !== undefined
          ? Math.min(Math.max(tb.x + 4, tb.x + offset), tb.x + tb.width - w - 4)
          : defaultX;
      return { x: Math.round(x), y: Math.round(tb.y), width: w, height: Math.round(h) };
    }
  }

  // Fallback floating beside taskbar
  const maxW = Math.max(120, wa.width - gap * 2);
  const maxH = Math.max(120, wa.height - gap * 2);
  const w = Math.min(Math.round(width), maxW);
  const h = Math.min(Math.round(height), maxH);

  let x = wa.x + gap;
  let y = wa.y + gap;

  if (edge === 'left') {
    x = wa.x + gap;
    y =
      offset !== null && offset !== undefined
        ? Math.min(Math.max(wa.y + gap, wa.y + offset), wa.y + wa.height - h - gap)
        : wa.y + Math.round((wa.height - h) / 2);
  } else if (edge === 'right') {
    x = wa.x + wa.width - w - gap;
    y =
      offset !== null && offset !== undefined
        ? Math.min(Math.max(wa.y + gap, wa.y + offset), wa.y + wa.height - h - gap)
        : wa.y + Math.round((wa.height - h) / 2);
  } else if (edge === 'top') {
    y = wa.y + gap;
    x =
      offset !== null && offset !== undefined
        ? Math.min(Math.max(wa.x + gap, wa.x + offset), wa.x + wa.width - w - gap)
        : wa.x + Math.round((wa.width - w) / 2);
  } else {
    y = wa.y + wa.height - h - gap;
    x =
      offset !== null && offset !== undefined
        ? Math.min(Math.max(wa.x + gap, wa.x + offset), wa.x + wa.width - w - gap)
        : wa.x + Math.round((wa.width - w) / 2);
  }

  return { x: Math.round(x), y: Math.round(y), width: w, height: h };
}

/**
 * Compute Flyout window bounds supporting fixed alignment ('center' | 'top' | 'bottom' | 'follow')
 * plus fine-grained user X/Y offsets.
 */
function computeFlyoutBounds({
  edge,
  dockBounds,
  anchorRect,
  flyoutWidth,
  flyoutHeight,
  position = 'center',
  offsetX = 0,
  offsetY = 0,
  display = screen.getPrimaryDisplay()
}) {
  const wa = display.workArea;
  const maxH = Math.round(wa.height * 0.9);
  const w = Math.min(Math.round(flyoutWidth), wa.width - 16);
  const h = Math.min(Math.round(flyoutHeight), maxH);
  const ox = Number(offsetX) || 0;
  const oy = Number(offsetY) || 0;

  let x = 0;
  let y = 0;

  if (edge === 'left' || edge === 'right') {
    x = edge === 'left' ? dockBounds.x + dockBounds.width + ox : dockBounds.x - w - ox;
    if (position === 'top') {
      y = wa.y + 16 + oy;
    } else if (position === 'bottom') {
      y = wa.y + wa.height - h - 16 + oy;
    } else if (position === 'follow-dock') {
      // Align flyout vertical center with the Dock's center (follows manual Dock dragging!)
      y = dockBounds.y + Math.round((dockBounds.height - h) / 2) + oy;
    } else if (position === 'follow' && anchorRect) {
      y = anchorRect.y + Math.round((anchorRect.height - h) / 2) + oy;
    } else {
      // 'center' (default)
      y = wa.y + Math.round((wa.height - h) / 2) + oy;
    }
  } else {
    y = edge === 'top' ? dockBounds.y + dockBounds.height + oy : dockBounds.y - h - oy;
    if (position === 'top') {
      x = wa.x + 16 + ox;
    } else if (position === 'bottom') {
      x = wa.x + wa.width - w - 16 + ox;
    } else if (position === 'follow-dock') {
      x = dockBounds.x + Math.round((dockBounds.width - w) / 2) + ox;
    } else if (position === 'follow' && anchorRect) {
      x = anchorRect.x + Math.round((anchorRect.width - w) / 2) + ox;
    } else {
      x = wa.x + Math.round((wa.width - w) / 2) + ox;
    }
  }

  x = Math.min(Math.max(wa.x, x), wa.x + wa.width - w);
  y = Math.min(Math.max(wa.y + 6, y), wa.y + wa.height - h - 6);

  return { x: Math.round(x), y: Math.round(y), width: w, height: h };
}

module.exports = {
  detectTaskbarEdge,
  resolveDockEdge,
  getTaskbarRect,
  computeDockBounds,
  computeFlyoutBounds
};
