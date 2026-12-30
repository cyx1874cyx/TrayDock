let presetSequence = 0;
window.TRAYDOCK_ICONS = {
  presets: [
    {
      id: 'wrench',
      label: '扳手 · 工具',
      defaultColor: '#38bdf8',
      keywords: ['工具', 'tool', 'util', '维修', '维护'],
      svg: `<path d="M21 9a7 7 0 0 1-9 6L6 21a3 3 0 0 1-4-4l6-6a7 7 0 0 1 9-9l-5 5 1 3 3 1 5-5Z"/><path fill="#fff" opacity=".45" d="M8 11a7 7 0 0 1 9-9l-5 5 1 3 3 1 5-5a7 7 0 0 1-9 9Z"/><circle cx="4.5" cy="18.5" r="1.3" fill="#173256"/>`
    },
    {
      id: 'bot',
      label: '机器人 · Agent / AI',
      defaultColor: '#a78bfa',
      keywords: ['agent', 'ai', '智能', '机器', 'bot', 'llm', '模型', 'gpt'],
      svg: `<path stroke="currentColor" stroke-width="2" d="M12 7V3M2 12v3m20-3v3"/><circle cx="12" cy="3" r="2"/><rect x="3" y="6" width="18" height="15" rx="5"/><rect x="5" y="9" width="14" height="8" rx="4" fill="#252046"/><path stroke="#a6faff" stroke-width="2.5" d="M9 12v2m6-2v2"/>`
    },
    {
      id: 'briefcase',
      label: '公文包 · 办公软件',
      defaultColor: '#60a5fa',
      keywords: ['办公', 'office', '工作', 'work', '商务'],
      svg: `<rect x="8" y="3" width="8" height="6" rx="2" fill="none" stroke="currentColor" stroke-width="2"/><rect x="1" y="6" width="22" height="15" rx="3"/><path fill="#082979" opacity=".38" d="M1 11q11 5 22 0v7q0 3-3 3H4q-3 0-3-3Z"/><rect x="10" y="12" width="4" height="4" rx="1" fill="white"/>`
    },
    {
      id: 'cog',
      label: '齿轮 · 机械 / 仿真',
      defaultColor: '#fb923c',
      keywords: ['机械', '仿真', 'cad', 'cae', '3d', '结构', '工程', 'solid', 'ansys', 'matlab'],
      svg: `<path fill-rule="evenodd" d="M10 1h4l1 3 2 1 3-.5 2 4-2 2v3l2 2-2 4-3-.5-2 1-1 3h-4l-1-3-2-1-3 .5-2-4 2-2v-3l-2-2 2-4 3 .5 2-1ZM8 12a4 4 0 1 0 8 0 4 4 0 1 0-8 0"/><circle cx="12" cy="12" r="5" stroke="white" opacity=".5" stroke-width="2" fill="none"/>`
    },
    {
      id: 'palette',
      label: '调色板 · 平面设计',
      defaultColor: '#f472b6',
      keywords: ['平面', '设计', '美工', 'ps', 'ui', 'design', '画', '图'],
      svg: `<path d="M12 1a11 11 0 0 0 0 22c6 0-1-7 5-7C27 16 22 1 12 1"/><circle cx="6" cy="15" r="2" fill="#663ab6"/><circle cx="6.5" cy="9" r="2" fill="#235dda"/><circle cx="12" cy="6" r="2" fill="#fff"/><circle cx="17.5" cy="9" r="2" fill="#ffe76b"/>`
    },
    {
      id: 'cpu',
      label: '芯片 · 嵌入式 / 硬件',
      defaultColor: '#34d399',
      keywords: ['嵌入', '芯片', '硬件', '单片机', 'stm', 'fpga', 'pcb', '电路', 'mcu', 'embed'],
      svg: `<path stroke="currentColor" stroke-width="2" d="M7 2v20m5 0V2m5 0v20M2 7h20m0 5H2m0 5h20"/><rect x="4" y="4" width="16" height="16" rx="3"/><rect x="7" y="7" width="10" height="10" rx="2" fill="#074542"/><rect x="9" y="9" width="6" height="6" rx="1"/>`
    },
    {
      id: 'rocket',
      label: '火箭 · 项目',
      defaultColor: '#fb7185',
      keywords: ['项目', 'project', '工程项目', '启动'],
      svg: `<path fill="#ffb53d" d="M9 17Q8 22 1 23Q2 16 7 15Z"/><path d="M4 13 2 12Q4 6 12 7l5 5q1 8-5 10l-1-3Z"/><path fill="#fff" d="M5 13Q12 1 22 2q1 10-11 17Z"/><path d="M14 4q4-2.5 8-2 0 5-2 8Z"/><circle cx="14" cy="10" r="2.7" fill="#4378dc"/><path fill="#b4c7ef" d="M8 16q8-2 12-6-2 5-9 9Z"/>`
    },
    {
      id: 'grid',
      label: '应用网格 · 软件集',
      defaultColor: '#22d3ee',
      keywords: ['软件', 'app', '应用', '程序', '套件'],
      svg: `<rect x="2" y="2" width="9" height="9" rx="2.5"/><rect x="13" y="2" width="9" height="9" rx="2.5" fill="#afacff" transform="rotate(15 17.5 6.5)"/><rect x="2" y="13" width="9" height="9" rx="2.5" fill="#5188ee"/><rect x="13" y="13" width="9" height="9" rx="2.5"/>`
    },
    {
      id: 'terminal',
      label: '终端 · 开发代码',
      defaultColor: '#4ade80',
      keywords: ['代码', '开发', 'dev', 'code', '编程', 'ide', '终端'],
      svg: `<rect x="1" y="3" width="22" height="18" rx="3"/><rect x="2" y="6" width="20" height="14" rx="2" fill="#192a3d"/><path d="m6 10 3 3-3 3m6 0h5" stroke="currentColor" stroke-width="2" fill="none"/>`
    },
    {
      id: 'book',
      label: '书本 · 文档 / 学习',
      defaultColor: '#fbbf24',
      keywords: ['文档', '学习', '资料', '笔记', '书', 'doc', 'note', '论文'],
      svg: `<rect x="4" y="2" width="16" height="20" rx="3"/><path d="M8 2h1v15H8" fill="#9c5100"/><path d="M20 17H8a2 2 0 0 0 0 4h12" fill="#fff"/><path stroke="white" stroke-width="2" d="M12 7h5"/>`
    },
    {
      id: 'globe',
      label: '地球 · 网络 / 浏览器',
      defaultColor: '#38bdf8',
      keywords: ['网络', '浏览器', 'web', 'net', '代理', '网站', '云'],
      svg: `<circle cx="12" cy="12" r="11"/><path d="M2 12h20M12 2c-6 5-6 15 0 20 6-5 6-15 0-20Z" stroke="white" opacity=".85" stroke-width="1.5" fill="none"/>`
    },
    {
      id: 'shield',
      label: '盾牌 · 安全 / 系统',
      defaultColor: '#34d399',
      keywords: ['安全', '系统', '杀毒', '防护', 'system', 'security'],
      svg: `<path d="m12 1 10 4q0 14-10 18Q2 19 2 5Z"/><path d="M12 1v22Q2 19 2 5Z" fill="white" opacity=".28"/><path d="m7 12 3 3 7-7" stroke="#fff" stroke-width="2.2" fill="none"/>`
    },
    {
      id: 'film',
      label: '影音 · 视频 / 剪辑',
      defaultColor: '#f43f5e',
      keywords: ['视频', '影音', '剪辑', '影视', 'video', 'media'],
      svg: `<rect x="1" y="4" width="22" height="16" rx="4"/><path d="m10 8 7 4-7 4Z" fill="white"/>`
    },
    {
      id: 'music',
      label: '音符 · 音乐 / 音频',
      defaultColor: '#e879f9',
      keywords: ['音乐', '音频', 'music', 'audio', '声'],
      svg: `<path d="M7 15V5l14-3v14a4 3.5 0 1 1-3-3V8l-8 2v8a4 3.5 0 1 1-3-3Z"/>`
    },
    {
      id: 'gamepad',
      label: '手柄 · 游戏 / 娱乐',
      defaultColor: '#818cf8',
      keywords: ['游戏', '娱乐', 'game', 'steam'],
      svg: `<path d="M5 6q7-2 14 0c3 1 6 15 1 14l-5-4H9l-5 4C-1 21 2 7 5 6"/><path d="M5 11h5m-2.5-2.5v5" stroke="white" stroke-width="2"/><circle cx="15" cy="12" r="1.5" fill="#242864"/><circle cx="18" cy="9" r="1.5" fill="white"/>`
    },
    {
      id: 'image',
      label: '图片 · 相册 / 素材',
      defaultColor: '#2dd4bf',
      keywords: ['图片', '素材', '相册', 'photo', 'image', '壁纸'],
      svg: `<rect x="1" y="3" width="22" height="18" rx="3"/><circle cx="7" cy="9" r="2.5" fill="#fff6ae"/><path d="m2 18 6-5 3 2 6-6 6 6v3q0 3-3 3H4Z" fill="#163a83" opacity=".62"/>`
    },
    {
      id: 'database',
      label: '数据库 · 数据 / 存储',
      defaultColor: '#60a5fa',
      keywords: ['数据', '存储', 'db', 'sql', '备份', '盘'],
      svg: `<path d="M3 5h18v14a9 3.5 0 0 1-18 0Z"/><ellipse cx="12" cy="5" rx="9" ry="3.5" fill="white" opacity=".65"/><path stroke="white" opacity=".6" stroke-width="1.5" fill="none" d="M3 10a9 3.5 0 0 0 18 0M3 15a9 3.5 0 0 0 18 0"/>`
    },
    {
      id: 'cloud',
      label: '云朵 · 网盘 / 同步',
      defaultColor: '#38bdf8',
      keywords: ['网盘', '同步', 'cloud', 'drive'],
      svg: `<path d="M6 20a5 5 0 0 1-1-10 7 7 0 0 1 14 0 5 5 0 0 1-1 10Z"/><path d="M1 15q1-10 15 0-14-4-11 5-4-1-4-5" fill="#fff" opacity=".35"/>`
    },
    {
      id: 'box',
      label: '工具箱 · 杂项 / 打包',
      defaultColor: '#f59e0b',
      keywords: ['箱', '杂项', '临时', '下载', 'download', '包'],
      svg: `<path d="m12 1 10 5v12l-10 5-10-5V6Z"/><path d="m12 11 10-5v12l-10 5Z" fill="#643400" opacity=".38"/><path d="m2 6 10-5 10 5-10 5Z" fill="#fff" opacity=".35"/><path d="m7 4 10 5v4" fill="none" stroke="#fff" stroke-width="2"/>`
    },
    {
      id: 'message',
      label: '气泡 · 聊天 / 通讯',
      defaultColor: '#34d399',
      keywords: ['聊天', '社交', '通讯', 'chat', '微信', 'qq', 'mail', '邮件'],
      svg: `<path d="M12 2C0 2-1 13 4 18l-1 5 6-2C25 24 29 2 12 2"/><path stroke="white" stroke-width="2" d="M7 10h10M7 14h6"/>`
    },
    {
      id: 'zap',
      label: '闪电 · 常用 / 快捷',
      defaultColor: '#facc15',
      keywords: ['常用', '快捷', 'quick', '高频', '热'],
      svg: `<path d="M14 1 2 14h8l-1 9L22 9h-9Z"/>`
    },
    {
      id: 'star',
      label: '星标 · 收藏',
      defaultColor: '#fbbf24',
      keywords: ['收藏', '精选', 'fav', 'star'],
      svg: `<path d="m12 1 3.5 7L23 9l-5.5 5.5L19 22l-7-3.5L5 22l1.5-7.5L1 9l7.5-1Z"/>`
    },
    {
      id: 'folder',
      label: '经典文件夹',
      defaultColor: '#eab308',
      keywords: [],
      svg: `<path d="M1 6q0-3 3-3h5l3 3h8q3 0 3 3v9q0 3-3 3H4q-3 0-3-3Z"/><rect x="3" y="8" width="18" height="10" rx="2" fill="white"/><rect x="1" y="10" width="22" height="11" rx="2"/>`
    }
  ],

  getPresetById(id) {
    return this.presets.find((p) => p.id === id) || null;
  },

  /**
   * Smartly suggest an icon preset from a folder name (e.g. 工具 -> wrench, Agent -> bot).
   */
  guessPresetForName(name) {
    const lower = (name || '').toLowerCase();
    if (!lower) return this.getPresetById('folder');
    // Specific checks so "办公软件" -> briefcase and "项目软件" -> grid
    if (lower.includes('办公')) return this.getPresetById('briefcase');
    if (lower.includes('软件') || lower.includes('应用')) {
      return this.getPresetById('grid');
    }
    for (const preset of this.presets) {
      if (preset.keywords.some((kw) => lower.includes(kw))) {
        return preset;
      }
    }
    return this.getPresetById('folder');
  },

  renderPresetSvg(presetId, colorOverride, fallbackName) {
    const preset = this.getPresetById(presetId) || this.guessPresetForName(fallbackName);
    const color = /^#[0-9a-f]{6}$/i.test(colorOverride) ? colorOverride : preset.defaultColor;
    // Repeated presets can use different colors in the same document.
    const id = 'preset-' + ++presetSequence;
    return `<svg class="preset-svg" viewBox="0 0 24 24" color="${color}" fill="url(#${id})"
      stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <defs><linearGradient id="${id}" x2="35%" y2="100%">
        <stop stop-color="color-mix(in srgb, currentColor 55%, white)"/>
        <stop offset=".52" stop-color="currentColor"/>
        <stop offset="1" stop-color="color-mix(in srgb, currentColor 70%, #161044)"/>
      </linearGradient></defs>
      ${preset.svg}
    </svg>`;
  }
};
