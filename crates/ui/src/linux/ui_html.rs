//! Embedded 1:1 Wallpaper Engine–style dark slate-blue UI for Linux `frame-ui`.

/// Served over `frameui://localhost/index.html`.
pub(crate) const UI_HTML: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>WallForge</title>
<style>
  :root {
    color-scheme: dark;
    --bg: #131a22;
    --panel: #1b2633;
    --panel-alt: #16202b;
    --card: #1f2c3b;
    --card-hover: #263648;
    --border: #2a3b4d;
    --accent: #3b82c4;
    --accent-dark: #2b5c8f;
    --text: #e6eef7;
    --muted: #8ea3b8;
    --ok: #34d399;
    --danger: #e05252;
  }
  body.theme-dark {
    --bg: #121216; --panel: #1a1b20; --panel-alt: #15161b; --card: #22242c; --card-hover: #2b2e38; --border: #2e313c;
  }
  body.theme-light {
    color-scheme: light;
    --bg: #edf1f6; --panel: #ffffff; --panel-alt: #f5f7fa; --card: #e5ebf3; --card-hover: #d8e2ee; --border: #c5d1df;
    --text: #16202b; --muted: #516377;
  }
  body.seasonal .topnav {
    background: linear-gradient(90deg, var(--panel), rgba(59,130,196,.22), var(--panel));
  }
  body.ui-low * { transition: none !important; animation: none !important; backdrop-filter: none !important; }
  body.ui-medium .badge { backdrop-filter: none !important; }
  .grid.trans-fade { animation: fadeIn .18s ease; }
  .grid.trans-slide { animation: slideIn .18s ease; }
  @keyframes fadeIn { from { opacity: .45; } to { opacity: 1; } }
  @keyframes slideIn { from { opacity: .5; transform: translateY(6px); } to { opacity: 1; transform: none; } }
  .settings-modal { width: 680px; max-height: 88vh; }
  .s-sec { border: 1px solid var(--border); border-radius: 5px; padding: 10px 12px; background: var(--panel-alt); display: flex; flex-direction: column; gap: 8px; }
  .s-sec h4 { margin: 0 0 2px; font-size: 11.5px; text-transform: uppercase; letter-spacing: .6px; color: var(--accent); }
  .preset-row { display: flex; gap: 6px; }
  .preset-row button { flex: 1; font-weight: 600; }
  .preset-row button.active { background: var(--accent-dark); border-color: var(--accent); color: #fff; }
  .rule-list { display: flex; flex-direction: column; gap: 6px; max-height: 220px; overflow-y: auto; }
  .rule-item { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 6px 8px; background: var(--card); border: 1px solid var(--border); border-radius: 4px; font-size: 12px; }
  .plugin-row { display: flex; align-items: center; justify-content: space-between; padding: 10px 12px; background: var(--panel-alt); border: 1px solid var(--border); border-radius: 5px; }
  .about-kv { display: grid; grid-template-columns: 140px 1fr; gap: 6px 12px; font-size: 12.5px; }
  .about-kv .k { color: var(--muted); }
  * { box-sizing: border-box; }
  html, body { height: 100%; margin: 0; overflow: hidden; }
  body {
    font: 13px/1.4 "Segoe UI", "Inter", system-ui, -apple-system, sans-serif;
    background: var(--bg);
    color: var(--text);
    display: flex;
    flex-direction: column;
    user-select: none;
  }

  /* 1. Top Navigation Bar */
  .topnav {
    height: 44px;
    flex-shrink: 0;
    background: var(--panel);
    border-bottom: 1px solid var(--border);
    display: flex;
    align-items: center;
    padding: 0 12px;
    gap: 8px;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 14px;
    font-weight: 700;
    color: #fff;
    margin-right: 10px;
  }
  .brand svg { width: 20px; height: 20px; fill: var(--accent); flex-shrink: 0; }
  .tabs { display: flex; height: 100%; gap: 2px; }
  .tab {
    height: 100%;
    background: transparent;
    border: none;
    border-bottom: 2px solid transparent;
    color: var(--muted);
    padding: 0 16px;
    font: 600 13px/1 inherit;
    cursor: pointer;
  }
  .tab:hover { color: var(--text); background: rgba(59,130,196,.08); }
  .tab.active { color: #fff; border-bottom-color: var(--accent); background: rgba(59,130,196,.12); }
  .topnav-right { margin-left: auto; display: flex; align-items: center; gap: 8px; }
  .steam-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    font-weight: 600;
    padding: 3px 9px;
    border-radius: 999px;
    background: rgba(52,211,153,.12);
    border: 1px solid rgba(52,211,153,.35);
    color: var(--ok);
  }
  .steam-pill.offline {
    background: rgba(142,163,184,.12);
    border-color: var(--border);
    color: var(--muted);
  }

  /* Controls & Buttons */
  button {
    background: var(--card);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 5px 11px;
    font: inherit;
    cursor: pointer;
  }
  button:hover { background: var(--card-hover); border-color: var(--accent); }
  button.primary { background: var(--accent-dark); border-color: var(--accent); color: #fff; font-weight: 600; }
  button.primary:hover { background: var(--accent); }
  button.danger { background: rgba(224,82,82,.16); border-color: rgba(224,82,82,.5); color: #fca5a5; }
  button.danger:hover { background: rgba(224,82,82,.3); }
  button.active-toggle { background: var(--accent-dark); border-color: var(--accent); color: #fff; }
  input[type="search"], input[type="text"], select {
    background: var(--bg);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 5px 9px;
    font: inherit;
    outline: none;
  }
  input:focus, select:focus { border-color: var(--accent); }

  /* 2. Installed Toolbar */
  .toolbar {
    flex-shrink: 0;
    background: var(--panel-alt);
    border-bottom: 1px solid var(--border);
    padding: 8px 12px;
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .toolbar input[type="search"] { flex: 1; min-width: 190px; }

  /* 3. Main Split: Optional Filter Drawer + Scrollable Grid + Fixed 340px Inspector */
  .workspace {
    display: flex;
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }
  .filter-drawer {
    width: 220px;
    flex-shrink: 0;
    min-height: 0;
    overflow-y: auto;
    background: var(--panel-alt);
    border-right: 1px solid var(--border);
    padding: 12px;
    display: none;
    flex-direction: column;
    gap: 12px;
  }
  .filter-drawer.open { display: flex; }
  .filter-group { display: flex; flex-direction: column; gap: 5px; }
  .filter-title {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: .5px;
    color: var(--muted);
    margin-bottom: 2px;
  }
  .check-row {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 12.5px;
    cursor: pointer;
    color: var(--text);
  }
  .check-row input { accent-color: var(--accent); margin: 0; }

  .grid-pane {
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
    padding: 12px;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(165px, 1fr));
    grid-auto-rows: max-content;
    gap: 10px;
    align-content: start;
  }
  /* Bulletproof 1:1 square card in WebKit2GTK using padding-top: 100% */
  .card {
    position: relative;
    width: 100%;
    border-radius: 5px;
    overflow: hidden;
    background: var(--card);
    border: 2px solid var(--border);
    cursor: pointer;
    transition: border-color .1s ease, transform .1s ease;
  }
  .card:hover { border-color: #4f79a3; transform: translateY(-1px); }
  .card.selected { border-color: var(--accent); box-shadow: 0 0 0 1px var(--accent); }
  .card.running::after {
    content: "";
    position: absolute;
    top: 7px;
    right: 7px;
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: var(--ok);
    box-shadow: 0 0 6px var(--ok);
    z-index: 3;
  }
  .card-media {
    position: relative;
    width: 100%;
    padding-top: 100%;
    background: #0d1218;
    overflow: hidden;
  }
  .card-media img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .card-badges {
    position: absolute;
    top: 6px;
    left: 6px;
    display: flex;
    gap: 4px;
    z-index: 2;
    pointer-events: none;
  }
  .badge {
    font-size: 10px;
    font-weight: 600;
    padding: 2px 5px;
    border-radius: 3px;
    background: rgba(19, 26, 34, 0.85);
    border: 1px solid rgba(255,255,255,.1);
    color: #dbe7f3;
  }
  .badge.type { background: rgba(43, 92, 143, 0.92); border-color: rgba(59,130,196,.6); color: #fff; }
  .card-overlay {
    position: absolute;
    left: 0; right: 0; bottom: 0;
    padding: 20px 8px 7px;
    background: linear-gradient(transparent, rgba(10, 15, 21, 0.92));
    z-index: 2;
    pointer-events: none;
    text-align: center;
  }
  .card-title {
    font-size: 12px;
    font-weight: 600;
    color: #fff;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    text-shadow: 0 1px 2px rgba(0,0,0,.9);
  }
  .placeholder-tab {
    margin: 60px auto;
    max-width: 460px;
    text-align: center;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 28px 24px;
    color: var(--muted);
  }
  .placeholder-tab h2 { margin: 0 0 8px; color: var(--text); font-size: 16px; }

  /* Pass 2: Discover carousels, Workshop pagination & download progress bar */
  .discover-wrap { display: none; flex-direction: column; gap: 18px; }
  .carousel-sec { display: flex; flex-direction: column; gap: 8px; }
  .carousel-head { display: flex; align-items: center; justify-content: space-between; }
  .carousel-head h3 { margin: 0; font-size: 14px; font-weight: 700; color: #fff; }
  .carousel-row-wrap { position: relative; display: flex; align-items: center; gap: 6px; }
  .carousel-row {
    flex: 1;
    min-width: 0;
    display: flex;
    gap: 10px;
    overflow-x: auto;
    scroll-behavior: smooth;
    padding-bottom: 4px;
  }
  .carousel-row .card { width: 170px; flex-shrink: 0; }
  .carousel-arrow { width: 28px; height: 64px; flex-shrink: 0; font-size: 18px; padding: 0; }
  .pager {
    display: none;
    align-items: center;
    justify-content: center;
    gap: 5px;
    padding: 12px 0 6px;
    flex-wrap: wrap;
  }
  .pager button.cur { background: var(--accent-dark); border-color: var(--accent); color: #fff; font-weight: 700; }
  .progress-wrap {
    width: 100%;
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 4px;
    overflow: hidden;
    height: 18px;
    position: relative;
  }
  .progress-fill {
    height: 100%;
    background: linear-gradient(90deg, var(--accent-dark), var(--accent));
    transition: width .15s linear;
  }
  .progress-txt {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 11px;
    font-weight: 600;
    color: #fff;
  }
  .vote-row { display: flex; gap: 6px; }
  .vote-row button { flex: 1; font-size: 12px; padding: 4px 6px; }

  /* Right Inspector Sidebar (340px) */
  .inspector {
    width: 340px;
    flex-shrink: 0;
    min-height: 0;
    overflow-y: auto;
    background: var(--panel);
    border-left: 1px solid var(--border);
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .inspector-empty {
    margin: auto;
    text-align: center;
    color: var(--muted);
    font-size: 13px;
  }
  .insp-preview {
    width: 100%;
    aspect-ratio: 16 / 9;
    object-fit: cover;
    border-radius: 4px;
    background: #0d1218;
    border: 1px solid var(--border);
  }
  .insp-title { margin: 0; font-size: 15px; font-weight: 700; color: #fff; line-height: 1.3; }
  .insp-meta { display: flex; flex-wrap: wrap; gap: 5px; font-size: 11.5px; color: var(--muted); }
  .insp-actions { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; }
  .insp-actions button.full { grid-column: 1 / -1; }
  .section {
    border-top: 1px solid var(--border);
    padding-top: 10px;
    display: flex;
    flex-direction: column;
    gap: 7px;
  }
  .section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .section-title {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: .5px;
    color: var(--muted);
  }
  .field {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 12.5px;
  }
  .field label { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .field input[type="range"] { width: 130px; accent-color: var(--accent); }
  .field input[type="color"] { width: 42px; height: 24px; padding: 0; border: 1px solid var(--border); border-radius: 3px; background: transparent; cursor: pointer; }
  .field select, .field input[type="text"] { width: 145px; padding: 3px 7px; font-size: 12px; }

  /* 4. Bottom Playlist Strip & Footer */
  .playlist-strip {
    flex-shrink: 0;
    background: var(--panel-alt);
    border-top: 1px solid var(--border);
    padding: 6px 12px;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .pl-controls { display: flex; align-items: center; gap: 5px; flex-shrink: 0; }
  .pl-label { font-weight: 700; font-size: 12px; color: var(--text); margin-right: 4px; }
  .pl-strip-thumbs {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    overflow-x: auto;
    height: 44px;
  }
  .pl-thumb {
    position: relative;
    width: 64px;
    height: 38px;
    flex-shrink: 0;
    border-radius: 4px;
    overflow: hidden;
    border: 1px solid var(--border);
    background: var(--card);
    cursor: pointer;
  }
  .pl-thumb:hover { border-color: var(--accent); }
  .pl-thumb img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .pl-thumb .rm {
    position: absolute;
    top: 1px; right: 1px;
    width: 15px; height: 15px;
    padding: 0;
    border: none;
    border-radius: 3px;
    background: rgba(19,26,34,.85);
    color: #fca5a5;
    font-size: 11px;
    line-height: 15px;
    display: none;
  }
  .pl-thumb:hover .rm { display: block; }

  .footer-bar {
    flex-shrink: 0;
    height: 44px;
    background: var(--panel);
    border-top: 1px solid var(--border);
    padding: 0 12px;
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .footer-status { font-size: 12px; color: var(--muted); }
  .footer-right { display: flex; gap: 8px; }

  /* 5. Modals (Displays, Settings, Playlist Configure) */
  .modal-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(8, 12, 17, 0.72);
    display: none;
    align-items: center;
    justify-content: center;
    z-index: 100;
  }
  .modal-backdrop.open { display: flex; }
  .modal {
    width: 560px;
    max-width: 92vw;
    max-height: 84vh;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 6px;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    box-shadow: 0 18px 48px rgba(0,0,0,.55);
  }
  .modal-header {
    padding: 12px 16px;
    background: var(--panel-alt);
    border-bottom: 1px solid var(--border);
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-weight: 700;
  }
  .modal-tabs {
    display: flex;
    background: var(--panel-alt);
    border-bottom: 1px solid var(--border);
    padding: 0 12px;
  }
  .modal-tab {
    background: transparent;
    border: none;
    border-bottom: 2px solid transparent;
    color: var(--muted);
    padding: 8px 14px;
    font-weight: 600;
    cursor: pointer;
  }
  .modal-tab.active { color: #fff; border-bottom-color: var(--accent); }
  .modal-body {
    padding: 16px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .modal-footer {
    padding: 10px 16px;
    background: var(--panel-alt);
    border-top: 1px solid var(--border);
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
  .monitor-cards { display: flex; gap: 10px; flex-wrap: wrap; }
  .mon-card {
    flex: 1;
    min-width: 150px;
    background: var(--card);
    border: 2px solid var(--border);
    border-radius: 5px;
    padding: 12px;
    cursor: pointer;
  }
  .mon-card.active { border-color: var(--accent); background: rgba(43,92,143,.25); }
  .mon-card h4 { margin: 0 0 4px; font-size: 13.5px; }
  .mon-card div { font-size: 11.5px; color: var(--muted); }
</style>
</head>
<body>
  <!-- 1. Top Navigation Bar -->
  <nav class="topnav">
    <div class="brand">
      <svg viewBox="0 0 512 512" style="width:22px;height:22px;border-radius:5px;">
        <defs>
          <linearGradient id="wfC" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#7dd3fc"/><stop offset="100%" stop-color="#2563eb"/></linearGradient>
          <linearGradient id="wfF" x1="0" y1="1" x2="1" y2="0"><stop offset="0%" stop-color="#ea580c"/><stop offset="100%" stop-color="#fde047"/></linearGradient>
        </defs>
        <rect x="16" y="16" width="480" height="480" rx="112" fill="#111824" stroke="#38bdf8" stroke-width="18"/>
        <polygon points="104,132 160,132 204,284 204,328 150,328" fill="url(#wfC)"/>
        <polygon points="150,328 204,328 256,222 256,164" fill="#60a5fa"/>
        <polygon points="256,164 256,222 308,328 362,328" fill="url(#wfF)"/>
        <polygon points="308,284 352,132 408,132 362,328 308,328" fill="url(#wfF)"/>
      </svg>
      <span>WallForge</span>
    </div>
    <div class="tabs">
      <button class="tab active" data-tab="installed">Installed</button>
      <button class="tab" data-tab="discover">Discover</button>
      <button class="tab" data-tab="workshop">Workshop</button>
    </div>
    <div class="topnav-right">
      <button id="displaysBtn">Displays</button>
      <button id="settingsBtn">Settings</button>
      <span id="steamBadge" class="steam-pill offline">&bull; Steam</span>
    </div>
  </nav>

  <!-- 2. Installed Toolbar -->
  <div id="installedToolbar" class="toolbar">
    <button id="filterToggleBtn">Filter results</button>
    <input id="searchInput" type="search" placeholder="Search installed wallpapers by title, tag, or ID..." />
    <select id="sortSelect">
      <option value="name">Sort: Name</option>
      <option value="type">Sort: Type</option>
      <option value="recent">Sort: Recently Added</option>
      <option value="size">Sort: File Size</option>
    </select>
    <button id="sortDirBtn" title="Toggle ascending / descending">&uarr; Asc</button>
    <button id="refreshBtn">Refresh</button>
  </div>

  <!-- 3. Main Workspace (Collapsible Filter Drawer + Scrollable Grid + 340px Inspector) -->
  <div class="workspace">
    <aside id="filterDrawer" class="filter-drawer">
      <div class="filter-group">
        <div class="filter-title">Type</div>
        <label class="check-row"><input type="checkbox" class="f-type" value="Scene" checked /> Scene</label>
        <label class="check-row"><input type="checkbox" class="f-type" value="Video" checked /> Video</label>
        <label class="check-row"><input type="checkbox" class="f-type" value="Web" checked /> Web</label>
        <label class="check-row"><input type="checkbox" class="f-type" value="Live2D" checked /> Live2D</label>
      </div>
      <div class="filter-group">
        <div class="filter-title">Source</div>
        <label class="check-row"><input type="checkbox" class="f-src" value="Workshop" checked /> Workshop</label>
        <label class="check-row"><input type="checkbox" class="f-src" value="WE Preset" checked /> Built-in</label>
        <label class="check-row"><input type="checkbox" class="f-src" value="My Project" checked /> My Projects</label>
        <label class="check-row"><input type="checkbox" class="f-src" value="Custom" checked /> Custom</label>
      </div>
      <div class="filter-group">
        <div class="filter-title">Tag / Resolution</div>
        <select id="tagFilterSel"><option value="">All Tags</option></select>
      </div>
      <div id="wsExtraFilters" style="display:none;flex-direction:column;gap:10px;">
        <div class="filter-group">
          <div class="filter-title">Resolution</div>
          <select id="wsResSel">
            <option value="">Any Resolution</option>
            <option value="3840 x 2160">4K (3840 x 2160)</option>
            <option value="2560 x 1440">1440p (2560 x 1440)</option>
            <option value="1920 x 1080">1080p (1920 x 1080)</option>
            <option value="3440 x 1440">Ultrawide (3440 x 1440)</option>
          </select>
        </div>
        <div class="filter-group">
          <div class="filter-title">Age Rating</div>
          <select id="wsAgeSel">
            <option value="Everyone">Everyone</option>
            <option value="Questionable">Questionable</option>
            <option value="Mature">Mature</option>
            <option value="">All Ratings</option>
          </select>
        </div>
      </div>
      <button id="resetFiltersBtn">Reset Filters</button>
    </aside>

    <section class="grid-pane">
      <div id="grid" class="grid"></div>
      <div id="discoverWrap" class="discover-wrap"></div>
      <div id="wsPager" class="pager"></div>
      <div id="placeholderTab" class="placeholder-tab" style="display:none;"></div>
    </section>

    <aside id="inspector" class="inspector">
      <div class="inspector-empty">Please select a wallpaper</div>
    </aside>
  </div>

  <!-- 4. Bottom Playlist Strip & Footer -->
  <div class="playlist-strip">
    <div class="pl-controls">
      <span class="pl-label">Playlist (<span id="plCount">0</span>)</span>
      <button id="plLoadBtn">Load</button>
      <button id="plSaveBtn">Save</button>
      <button id="plConfigBtn">Configure</button>
      <button id="plAddBtn">+ Add</button>
      <button id="plNextBtn">Next</button>
    </div>
    <div id="plThumbs" class="pl-strip-thumbs"></div>
  </div>

  <footer class="footer-bar">
    <div style="display:flex;align-items:center;gap:12px;">
      <button id="openFileBtn">Open Wallpaper</button>
      <span id="footerStatus" class="footer-status">Loading library...</span>
    </div>
    <div class="footer-right">
      <button id="okBtn" class="primary">OK</button>
      <button id="cancelBtn">Cancel</button>
    </div>
  </footer>

  <!-- Displays Modal -->
  <div id="displaysModal" class="modal-backdrop">
    <div class="modal">
      <div class="modal-header">
        <span>Displays (Wayland Outputs)</span>
        <button onclick="closeModals()">&times;</button>
      </div>
      <div class="modal-body">
        <div class="field">
          <label>Display Layout Mode</label>
          <select id="displayModeSel">
            <option value="clone">Clone single wallpaper across all monitors</option>
            <option value="per-monitor">Wallpaper per monitor</option>
          </select>
        </div>
        <div id="monitorCards" class="monitor-cards"></div>
      </div>
      <div class="modal-footer">
        <button class="primary" onclick="closeModals()">Done</button>
      </div>
    </div>
  </div>

  <!-- Settings Modal (1:1 Wallpaper Engine 4-tab dialog) -->
  <div id="settingsModal" class="modal-backdrop">
    <div class="modal settings-modal">
      <div class="modal-header">
        <span>Settings</span>
        <button onclick="closeModals()">&times;</button>
      </div>
      <div class="modal-tabs">
        <button class="modal-tab active" data-stab="perf">Performance</button>
        <button class="modal-tab" data-stab="general">General</button>
        <button class="modal-tab" data-stab="plugins">Plugins</button>
        <button class="modal-tab" data-stab="about">About</button>
      </div>
      <div class="modal-body" style="max-height:66vh;">
        <!-- TAB 1: PERFORMANCE -->
        <div id="stab-perf" style="display:flex;flex-direction:column;gap:12px;">
          <div class="s-sec">
            <h4>Playback</h4>
            <div class="field"><label>Other application focused</label>
              <select id="sOtherFocused"><option value="keep">Keep running</option><option value="pause">Pause</option><option value="mute">Mute</option><option value="stop">Stop (free memory)</option></select>
            </div>
            <div class="field"><label>Other application maximized</label>
              <select id="sOtherMax"><option value="keep">Keep running</option><option value="pause">Pause</option><option value="mute">Mute</option><option value="stop">Stop (free memory)</option></select>
            </div>
            <div class="field"><label>Other application fullscreen</label>
              <select id="sOtherFs"><option value="keep">Keep running</option><option value="pause">Pause</option><option value="mute">Mute</option><option value="stop">Stop (free memory)</option></select>
            </div>
            <div class="field"><label>Other application playing audio</label>
              <select id="sOtherAudio"><option value="keep">Keep running</option><option value="mute">Mute</option><option value="pause">Pause</option></select>
            </div>
            <div class="field"><label>Display asleep</label>
              <select id="sDisplayAsleep"><option value="keep">Keep running</option><option value="pause">Pause</option><option value="stop">Stop (free memory)</option></select>
            </div>
            <div class="field"><label>Application rules (<span id="sRuleCount">0</span> configured)</label>
              <button id="openRulesBtn">Edit</button>
            </div>
          </div>

          <div class="s-sec">
            <h4>Quality</h4>
            <div class="preset-row">
              <button data-qpreset="low">Low</button>
              <button data-qpreset="medium">Medium</button>
              <button data-qpreset="high">High</button>
              <button data-qpreset="ultra">Ultra</button>
            </div>
            <div class="field"><label>FPS (<span id="sFpsLbl">30</span>)</label>
              <input id="sFps" type="range" min="10" max="240" step="1" value="30" />
            </div>
            <div class="field"><label>Post-processing</label>
              <select id="sPostProc"><option value="disabled">Disabled</option><option value="enabled">Enabled</option><option value="ultra">Ultra</option></select>
            </div>
            <div class="field"><label>Anti-aliasing</label>
              <select id="sMsaa"><option value="1">None</option><option value="2">MSAA x2</option><option value="4">MSAA x4</option><option value="8">MSAA x8</option></select>
            </div>
            <div class="field"><label>Texture resolution</label>
              <select id="sTexRes"><option value="performance">High Performance</option><option value="auto">Automatic</option><option value="quality">High Quality</option></select>
            </div>
            <div class="field"><label>Shadows</label>
              <select id="sShadows"><option value="off">Disabled</option><option value="low">Low</option><option value="medium">Medium</option><option value="high">High</option><option value="ultra">Ultra</option></select>
            </div>
            <label class="check-row"><input id="sPcss" type="checkbox" /> Soft shadows (PCSS)</label>
            <div class="field"><label>Ambient occlusion (SSAO)</label>
              <select id="sSsao"><option value="disabled">Disabled</option><option value="enabled">Enabled</option></select>
            </div>
            <div class="field"><label>Volumetric lighting</label>
              <select id="sVolumetric"><option value="disabled">Disabled</option><option value="low">Low</option><option value="medium">Medium</option><option value="high">High</option></select>
            </div>
            <label class="check-row"><input id="sReflections" type="checkbox" /> Reflections</label>
            <div class="field"><label>Preferred GPU</label>
              <select id="sPrefGpu"><option value="igpu">Integrated GPU (Save dGPU VRAM)</option><option value="dgpu">Discrete GPU (Performance)</option><option value="auto">Automatic</option></select>
            </div>
            <label class="check-row"><input id="sAdaptiveFps" type="checkbox" /> Adaptive FPS (drop FPS when idle)</label>
            <div class="field"><label>Idle FPS / Delay (sec)</label>
              <div style="display:flex;gap:6px;"><input id="sIdleFps" type="number" min="1" max="60" value="15" style="width:72px;" /><input id="sIdleDelay" type="number" min="1" max="300" value="10" style="width:72px;" /></div>
            </div>
            <label class="check-row"><input id="sGamingMode" type="checkbox" /> Full-Kill Gaming Mode (stop worker during games)</label>
            <div class="field"><label>Gaming processes (comma-separated)</label>
              <input id="sGamingProcs" type="text" placeholder="gamescope, gamemoded, steam_app_*, wine64-preloader, reaper" />
            </div>
          </div>
        </div>

        <!-- TAB 2: GENERAL (all 10 sections in exact order) -->
        <div id="stab-general" style="display:none;flex-direction:column;gap:10px;">
          <div class="s-sec">
            <h4>1. Automatic Startup</h4>
            <div class="field">
              <label class="check-row"><input id="sAutostart" type="checkbox" /> Start with Linux (~/.config/autostart)</label>
              <button id="sHighPrioBtn">Set high priority</button>
            </div>
            <label class="check-row"><input id="sStartMin" type="checkbox" /> Start minimized to KDE tray</label>
            <label class="check-row"><input id="sCrashProt" type="checkbox" /> Protect against crashes (halt after 3 crashes / 15s)</label>
            <label class="check-row"><input id="sSafeHib" type="checkbox" /> Safe start after hibernation (2s wake delay)</label>
          </div>

          <div class="s-sec">
            <h4>2. Basic Setup</h4>
            <div class="field"><label>Language</label>
              <select id="sLang"><option value="en">English</option><option value="auto">System Default</option><option value="zh-CN">简体中文</option><option value="tr">Türkçe</option></select>
            </div>
            <div class="field"><label>Hotkeys (KDE / IPC socket)</label><button id="openHotkeysBtn">Edit</button></div>
            <div class="field"><label>Wallpaper browser transition</label>
              <select id="sTransition"><option value="none">None</option><option value="fade">Fade</option><option value="slide">Slide</option></select>
            </div>
          </div>

          <div class="s-sec">
            <h4>3. Linux / KDE Plasma</h4>
            <div class="field"><label>Adjust KDE color</label>
              <select id="sKdeAccent"><option value="disabled">Disabled</option><option value="accent">Accent only</option><option value="full_palette">Full KDE Plasma Palette</option></select>
            </div>
            <label class="check-row"><input id="sSyncKonsole" type="checkbox" /> Sync Konsole terminal colors (FrameRustDynamic.colorscheme)</label>
            <label class="check-row"><input id="sPerDesktop" type="checkbox" /> Enable per-virtual-desktop wallpapers (KWin 6)</label>
            <div class="field"><label>Wallpaper switch transition</label>
              <div style="display:flex;gap:6px;"><select id="sTransMode"><option value="none">None</option><option value="crossfade">Crossfade</option><option value="zoom_fade">Zoom Fade</option></select><input id="sTransMs" type="number" min="0" max="1000" value="400" style="width:76px;" /></div>
            </div>
            <div class="field"><label>Monitor identification</label>
              <select id="sMonId"><option value="connector">Managed (Connector Name)</option><option value="layout">Layout (Position)</option></select>
            </div>
            <div class="field"><label>Manage monitors</label><button id="openDisplaysFromSetBtn">Edit</button></div>
            <label class="check-row"><input id="sResumeSwitch" type="checkbox" /> Resume while switching windows (Alt+Tab)</label>
            <label class="check-row"><input id="sOverrideDesk" type="checkbox" /> Override desktop wallpaper image (plasma-apply-wallpaperimage)</label>
            <label class="check-row"><input id="sOverrideLock" type="checkbox" /> Override lockscreen image (kscreenlockerrc)</label>
          </div>

          <div class="s-sec">
            <h4>4. Media</h4>
            <label class="check-row"><input id="sMediaEnabled" type="checkbox" /> Media integration support (MPRIS2)</label>
            <div class="field"><label>Media blocklist (<span id="sBlockCount">0</span> blocked)</label><button id="openBlocklistBtn">Edit</button></div>
          </div>

          <div class="s-sec">
            <h4>5. Appearance</h4>
            <div class="field"><label>Theme</label>
              <select id="sTheme"><option value="dark_old">Dark (Old — Wallpaper Engine)</option><option value="dark">Dark</option><option value="light">Light</option></select>
            </div>
            <label class="check-row"><input id="sSeasonal" type="checkbox" /> Use seasonal theming</label>
            <label class="check-row"><input id="sUiHwAccel" type="checkbox" /> UI hardware acceleration (applies on restart)</label>
            <div class="field"><label>UI quality</label>
              <select id="sUiQuality"><option value="low">Low</option><option value="medium">Medium - Reduce effects</option><option value="high">High</option></select>
            </div>
          </div>

          <div class="s-sec">
            <h4>6. Audio</h4>
            <label class="check-row"><input id="sAudioOutput" type="checkbox" /> Audio output (unmute wallpapers)</label>
            <div class="field"><label>Audio recording device</label><select id="sRecDev"></select></div>
            <div class="field"><label>Recording volume (<span id="sRecVolLbl">100</span>%)</label>
              <input id="sRecVol" type="range" min="0" max="100" value="100" />
            </div>
            <div class="field"><label>Recording threshold (<span id="sRecThrLbl">5</span>%)</label>
              <input id="sRecThr" type="range" min="0" max="100" value="5" />
            </div>
            <label class="check-row"><input id="sReloadOutput" type="checkbox" /> Reload when changing output device (pactl subscribe)</label>
          </div>

          <div class="s-sec">
            <h4>7. Video</h4>
            <div class="field"><label>Video framework</label>
              <select id="sVidFw"><option value="vulkan_egl">libmpv Vulkan/EGL (Default)</option><option value="vaapi">libmpv VA-API</option><option value="software">libmpv Software</option></select>
            </div>
            <label class="check-row"><input id="sVidHw" type="checkbox" /> Video hardware acceleration (hwdec=auto-safe)</label>
            <div class="field"><label>Video loading</label>
              <select id="sVidLoad"><option value="disk">From disk</option><option value="memory">In-memory</option></select>
            </div>
            <div class="field"><label>Video loop</label>
              <select id="sVidLoop"><option value="default">Default</option><option value="seamless">Seamless</option><option value="playlist">Sync to playlist</option></select>
            </div>
            <div class="field"><label>WebM framework</label>
              <select id="sWebmFw"><option value="libmpv">Prefer libmpv</option><option value="webkitgtk">Prefer WebKitGTK</option></select>
            </div>
          </div>

          <div class="s-sec">
            <h4>8. Advanced</h4>
            <div class="field"><label>Process priority</label>
              <select id="sProcPrio"><option value="below_normal">Below Normal (nice 10)</option><option value="normal">Normal (nice 0)</option><option value="above_normal">Above Normal (nice -5)</option></select>
            </div>
            <div class="field"><label>Graphics backend / Shader cache</label>
              <select id="sGfxBackend"><option value="vulkan">Vulkan (Default)</option><option value="vulkan_no_cache">Vulkan (No pipeline cache)</option></select>
            </div>
            <label class="check-row"><input id="sPauseVram" type="checkbox" /> Pause when VRAM is exhausted (&ge;90% AMD sysfs)</label>
            <label class="check-row"><input id="sHideMini" type="checkbox" /> Hide other applications in mini mode</label>
            <label class="check-row"><input id="sHiPrec" type="checkbox" /> Use high-precision timers</label>
            <label class="check-row"><input id="sRestartCrash" type="checkbox" /> Restart after crashing</label>
          </div>

          <div class="s-sec">
            <h4>9. Developers</h4>
            <div class="field"><label>Log level (RUST_LOG)</label>
              <select id="sLogLevel"><option value="error">Errors only</option><option value="warn">Warnings</option><option value="info">Info</option><option value="debug">Debug</option></select>
            </div>
            <div class="field"><label>WebKit / Browser flags</label><input id="sWebkitFlags" type="text" placeholder="Optional flags" /></div>
            <div class="field"><label>WE Assets Override</label><input id="sWeOverride" type="text" placeholder="Auto-detected" /></div>
            <div class="field"><label>WebKit DevTools</label><button id="openDevtoolsBtn">Open Devtools</button></div>
          </div>

          <div class="s-sec" style="border-color:rgba(224,82,82,.45);">
            <h4 style="color:#fca5a5;">10. Reset</h4>
            <div class="field">
              <label>Restore defaults in settings.json, playlists.json, and wallpaper_props.json</label>
              <button id="resetAllBtn" class="danger">RESET</button>
            </div>
          </div>
        </div>

        <!-- TAB 3: PLUGINS -->
        <div id="stab-plugins" style="display:none;flex-direction:column;gap:8px;">
          <div class="plugin-row">
            <div><strong>PipeWire Audio Capture</strong><div style="font-size:11.5px;color:var(--muted);">48kHz default-sink monitor loopback &rarr; 128-band FFT</div></div>
            <label class="check-row"><input id="pPipewire" type="checkbox" /> Enabled</label>
          </div>
          <div class="plugin-row">
            <div><strong>MPRIS2 Media Integration</strong><div style="font-size:11.5px;color:var(--muted);">KDE Plasma session D-Bus track metadata, art &amp; transport</div></div>
            <label class="check-row"><input id="pMpris" type="checkbox" /> Enabled</label>
          </div>
          <div class="plugin-row">
            <div><strong>KWin 6 Auto-Pause Bridge</strong><div style="font-size:11.5px;color:var(--muted);">Ephemeral KWin /Scripting observer for fullscreen/maximized pause</div></div>
            <label class="check-row"><input id="pKwin" type="checkbox" /> Enabled</label>
          </div>
          <div class="plugin-row">
            <div><strong>Steamworks ISteamUGC Bridge</strong><div style="font-size:11.5px;color:var(--muted);">Short-lived --steam-bridge helper for Discover, Workshop &amp; 1-click Subscribe</div></div>
            <label class="check-row"><input id="pSteam" type="checkbox" /> Enabled</label>
          </div>
          <div class="plugin-row">
            <div><strong>OpenRGB / LED Sync</strong><div id="pOpenRgbStatus" style="font-size:11.5px;color:var(--muted);">Checking openrgb CLI...</div></div>
            <label class="check-row"><input id="pOpenRgb" type="checkbox" /> Enabled</label>
          </div>
          <div class="plugin-row">
            <div><strong>Hardware Telemetry Bridge</strong><div style="font-size:11.5px;color:var(--muted);">1 Hz CPU/GPU sysfs telemetry &rarr; Shadertoy uTelemetry &amp; Web window.frameTelemetry</div></div>
            <label class="check-row"><input id="pTelemetry" type="checkbox" /> Enabled</label>
          </div>
        </div>

        <!-- TAB 4: ABOUT -->
        <div id="stab-about" style="display:none;flex-direction:column;gap:12px;">
          <div class="s-sec">
            <h4>WallForge (Linux / KDE Plasma 6 Wayland)</h4>
            <div class="about-kv">
              <span class="k">Version</span><span id="abVer">-</span>
              <span class="k">GPU / Vulkan</span><span id="abGpu">-</span>
              <span class="k">VRAM Usage</span><span id="abVram">-</span>
              <span class="k">Compositor</span><span id="abComp">-</span>
              <span class="k">Steam Library</span><span id="abSteam">-</span>
              <span class="k">Control Socket</span><span id="abSock">-</span>
            </div>
          </div>
          <div style="display:flex;gap:8px;">
            <button id="abOpenConfigBtn">Open ~/.config/frame-rust</button>
            <button id="abOpenLogBtn">Open frame-rust.log</button>
          </div>
        </div>
      </div>
      <div class="modal-footer">
        <button onclick="closeModals()">Cancel</button>
        <button id="saveSettingsBtn" class="primary">Apply &amp; Save</button>
      </div>
    </div>
  </div>

  <!-- Sub-Modal: Application Rules -->
  <div id="rulesModal" class="modal-backdrop">
    <div class="modal">
      <div class="modal-header"><span>Application Rules</span><button onclick="document.getElementById('rulesModal').classList.remove('open')">&times;</button></div>
      <div class="modal-body">
        <div style="display:flex;gap:6px;">
          <input id="newRulePat" type="text" placeholder="e.g. gamescope, steam_app_*, firefox" style="flex:1;" />
          <select id="newRuleCond"><option value="running">Is running</option><option value="focused">Is focused</option><option value="maximized">Is maximized</option><option value="audio">Is playing audio</option></select>
          <select id="newRuleAct"><option value="stop">Stop</option><option value="pause">Pause</option><option value="mute">Mute</option><option value="keep">Keep running</option></select>
          <button id="addRuleBtn" class="primary">Add</button>
        </div>
        <div id="rulesList" class="rule-list"></div>
      </div>
      <div class="modal-footer"><button class="primary" onclick="document.getElementById('rulesModal').classList.remove('open')">Done</button></div>
    </div>
  </div>

  <!-- Sub-Modal: Hotkeys -->
  <div id="hotkeysModal" class="modal-backdrop">
    <div class="modal">
      <div class="modal-header"><span>Global Hotkeys (KDE / IPC Socket)</span><button onclick="document.getElementById('hotkeysModal').classList.remove('open')">&times;</button></div>
      <div class="modal-body">
        <div class="field"><label>Pause / Resume</label><input id="hkPause" type="text" /></div>
        <div class="field"><label>Mute / Unmute</label><input id="hkMute" type="text" /></div>
        <div class="field"><label>Next Playlist Wallpaper</label><input id="hkNext" type="text" /></div>
        <div class="field"><label>Show / Hide UI</label><input id="hkUi" type="text" /></div>
        <div style="font-size:11.5px;color:var(--muted);">Tip: In KDE System Settings &rarr; Shortcuts, bind any key to:<br/><code>echo pause | socat - UNIX-CONNECT:$XDG_RUNTIME_DIR/frame-rust.sock</code> (supports <code>pause</code>, <code>mute</code>, <code>next</code>, <code>toggle-ui</code>).</div>
      </div>
      <div class="modal-footer"><button class="primary" onclick="document.getElementById('hotkeysModal').classList.remove('open')">Done</button></div>
    </div>
  </div>

  <!-- Sub-Modal: Media Blocklist -->
  <div id="blocklistModal" class="modal-backdrop">
    <div class="modal">
      <div class="modal-header"><span>Media Blocklist (MPRIS2)</span><button onclick="document.getElementById('blocklistModal').classList.remove('open')">&times;</button></div>
      <div class="modal-body">
        <div style="display:flex;gap:6px;">
          <input id="newBlockApp" type="text" placeholder="e.g. firefox, chromium, brave" style="flex:1;" />
          <button id="addBlockBtn" class="primary">Add</button>
        </div>
        <div id="blockList" class="rule-list"></div>
      </div>
      <div class="modal-footer"><button class="primary" onclick="document.getElementById('blocklistModal').classList.remove('open')">Done</button></div>
    </div>
  </div>

  <!-- Playlist Configure Modal -->
  <div id="plModal" class="modal-backdrop">
    <div class="modal">
      <div class="modal-header">
        <span>Configure Playlist</span>
        <button onclick="closeModals()">&times;</button>
      </div>
      <div class="modal-body">
        <div class="field"><label>Change wallpaper every</label>
          <select id="plCfgInterval">
            <option value="0">Disabled (manual)</option>
            <option value="5">5 minutes</option>
            <option value="15">15 minutes</option>
            <option value="30">30 minutes</option>
            <option value="60">1 hour</option>
          </select>
        </div>
        <div class="field"><label>Playback order</label>
          <select id="plCfgOrder">
            <option value="sequential">Sequential</option>
            <option value="random">Random</option>
          </select>
        </div>
        <label class="check-row"><input id="plCfgLogin" type="checkbox" /> Change wallpaper on login</label>
      </div>
      <div class="modal-footer">
        <button onclick="closeModals()">Cancel</button>
        <button id="savePlCfgBtn" class="primary">Save</button>
      </div>
    </div>
  </div>

<script>
const send = (obj) => window.webkit.messageHandlers.frameUiIpc.postMessage(JSON.stringify(obj));
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, c => ({ "&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;","'":"&#39;" }[c]));

let state = {
  wallpapers: [],
  monitors: [],
  activeByMonitor: {},
  activePath: null,
  paused: false,
  steamDetected: false,
  steamPath: "",
  settings: {},
  playlist: { items: [], intervalMins: 0, order: "sequential", changeOnLogin: false, saved: {} },
};

let currentTab = "installed";
let sortField = "name";
let sortAsc = true;
let selectedPath = null;
let selectedUgc = null; // UgcItemDto when selecting Discover/Workshop item
let targetMonitor = "All Monitors";
let displayMode = "clone";

// Pass 2: ISteamUGC Discover & Workshop state
let discoverLoaded = false;
let discoverSections = {
  approved: { title: "Recent Approved Wallpapers", sortKey: "accepted", items: [], loading: false, error: null },
  popular: { title: "Popular right now", sortKey: "trend:7", items: [], loading: false, error: null },
  toprated: { title: "Top Rated", sortKey: "toprated", items: [], loading: false, error: null },
};
let wsSort = "trend:7";
let wsPage = 1;
let wsTotalResults = 0;
let wsItems = [];
let wsLoading = false;
let wsError = null;
let wsSearchTimer = null;
let downloads = {}; // id -> { downloaded, total, installed }
let autoApplyOnFinish = true;

function fmtSize(bytes) {
  if (!bytes) return "—";
  if (bytes < 1024 * 1024) return (bytes / 1024).toFixed(0) + " KB";
  return (bytes / (1024 * 1024)).toFixed(1) + " MB";
}

function rgbFloatToHex(str) {
  const p = String(str || "1 1 1").trim().split(/\s+/).map(Number);
  if (p.length < 3 || p.some(Number.isNaN)) return "#ffffff";
  return "#" + p.slice(0, 3).map(v => Math.max(0, Math.min(255, Math.round(v * 255))).toString(16).padStart(2, "0")).join("");
}
function hexToRgbFloat(hex) {
  const h = hex.replace("#", "");
  if (h.length !== 6) return "1 1 1";
  return [0, 2, 4].map(i => (parseInt(h.slice(i, i + 2), 16) / 255).toFixed(3)).join(" ");
}

function closeModals() {
  document.querySelectorAll(".modal-backdrop").forEach(m => m.classList.remove("open"));
}

function activeMonitorArg() {
  return displayMode === "per-monitor" ? targetMonitor : "All Monitors";
}

function populateTagDropdown() {
  const sel = document.getElementById("tagFilterSel");
  const prev = sel.value;
  const tags = new Set();
  for (const w of state.wallpapers) for (const t of (w.tags || [])) tags.add(t);
  sel.innerHTML = '<option value="">All Tags</option>' + [...tags].sort().map(t => `<option value="${esc(t)}">${esc(t)}</option>`).join("");
  if ([...sel.options].some(o => o.value === prev)) sel.value = prev;
}

function syncSortDropdown() {
  const sel = document.getElementById("sortSelect");
  const dirBtn = document.getElementById("sortDirBtn");
  const wsExtra = document.getElementById("wsExtraFilters");
  if (currentTab === "installed") {
    sel.innerHTML = `
      <option value="name">Sort: Name</option>
      <option value="type">Sort: Type</option>
      <option value="recent">Sort: Recently Added</option>
      <option value="size">Sort: File Size</option>`;
    sel.value = sortField;
    dirBtn.style.display = "inline-block";
    wsExtra.style.display = "none";
  } else {
    sel.innerHTML = `
      <option value="trend:1">Most Popular (Today)</option>
      <option value="trend:7">Most Popular (Week)</option>
      <option value="trend:30">Most Popular (Month)</option>
      <option value="trend:365">Most Popular (Year)</option>
      <option value="toprated">Most Popular (All Time / Top Rated)</option>
      <option value="recent">Most Recent</option>
      <option value="subscribed">Most Subscribed</option>
      <option value="accepted">Recent Approved</option>`;
    sel.value = wsSort;
    dirBtn.style.display = "none";
    wsExtra.style.display = "flex";
  }
}

function loadDiscover() {
  discoverLoaded = true;
  discoverSections.approved.loading = true;
  discoverSections.popular.loading = true;
  discoverSections.toprated.loading = true;
  renderGrid();
  send({ cmd: "steamQuery", reqId: "disc:approved", queryType: "accepted", trendDays: 0, search: "", requiredTags: ["Everyone"], page: 1 });
  send({ cmd: "steamQuery", reqId: "disc:popular", queryType: "trend", trendDays: 7, search: "", requiredTags: ["Everyone"], page: 1 });
  send({ cmd: "steamQuery", reqId: "disc:toprated", queryType: "toprated", trendDays: 0, search: "", requiredTags: ["Everyone"], page: 1 });
}

function fetchWorkshop() {
  wsLoading = true;
  wsError = null;
  renderGrid();
  const [qt, daysStr] = wsSort.split(":");
  const trendDays = Number(daysStr) || 0;
  const search = document.getElementById("searchInput").value.trim();
  const requiredTags = [];
  const checkedTypes = [...document.querySelectorAll(".f-type:checked")].map(i => i.value);
  if (checkedTypes.length === 1 && checkedTypes[0] !== "Live2D") requiredTags.push(checkedTypes[0]);
  const resTag = document.getElementById("wsResSel").value;
  if (resTag) requiredTags.push(resTag);
  const ageTag = document.getElementById("wsAgeSel").value;
  if (ageTag) requiredTags.push(ageTag);
  const tagVal = document.getElementById("tagFilterSel").value;
  if (tagVal) requiredTags.push(tagVal);
  send({
    cmd: "steamQuery",
    reqId: "ws:main",
    queryType: search ? "search" : qt,
    trendDays,
    search,
    requiredTags,
    page: wsPage,
  });
}

function makeUgcCard(it) {
  const card = document.createElement("div");
  const localWp = state.wallpapers.find(w => w.id === it.id);
  const isInstalled = Boolean(localWp || it.installed || (downloads[it.id] && downloads[it.id].installed));
  card.className = "card" + (selectedUgc && selectedUgc.id === it.id ? " selected" : "") + (isInstalled ? " running" : "");
  card.onclick = () => {
    selectedUgc = it;
    selectedPath = null;
    renderGrid();
    renderInspector();
  };
  card.innerHTML = `
    <div class="card-media">
      <img loading="lazy" decoding="async" src="${esc(it.previewUrl)}" alt="" />
      <div class="card-badges">
        <span class="badge type">${esc(it.wallpaperType)}</span>
        <span class="badge">${isInstalled ? "Installed" : "Workshop"}</span>
      </div>
      <div class="card-overlay"><div class="card-title">${esc(it.title)}</div></div>
    </div>`;
  return card;
}

function renderDiscover() {
  const wrap = document.getElementById("discoverWrap");
  wrap.innerHTML = "";
  if (!state.steamConnected) {
    wrap.innerHTML = `<div class="placeholder-tab"><h2>Steam Offline</h2><p>Start the Steam desktop client to browse live Discover carousels and 1-click subscribe via ISteamUGC.</p></div>`;
    return;
  }
  for (const [key, sec] of Object.entries(discoverSections)) {
    const block = document.createElement("div");
    block.className = "carousel-sec";
    block.innerHTML = `<div class="carousel-head"><h3>${esc(sec.title)}</h3><button data-more="${esc(sec.sortKey)}">See more &rarr;</button></div>`;
    block.querySelector("button").onclick = () => {
      wsSort = sec.sortKey;
      wsPage = 1;
      currentTab = "workshop";
      document.querySelectorAll(".tab").forEach(b => b.classList.toggle("active", b.dataset.tab === "workshop"));
      syncSortDropdown();
      fetchWorkshop();
    };
    if (sec.loading) {
      block.innerHTML += `<div style="color:var(--muted);padding:12px 0;">Loading from Steamworks...</div>`;
    } else if (sec.error) {
      block.innerHTML += `<div style="color:#fca5a5;padding:12px 0;">${esc(sec.error)}</div>`;
    } else {
      const rowWrap = document.createElement("div");
      rowWrap.className = "carousel-row-wrap";
      const leftBtn = document.createElement("button");
      leftBtn.className = "carousel-arrow";
      leftBtn.innerHTML = "&lsaquo;";
      const row = document.createElement("div");
      row.className = "carousel-row";
      for (const it of sec.items) row.appendChild(makeUgcCard(it));
      const rightBtn = document.createElement("button");
      rightBtn.className = "carousel-arrow";
      rightBtn.innerHTML = "&rsaquo;";
      leftBtn.onclick = () => row.scrollBy({ left: -540, behavior: "smooth" });
      rightBtn.onclick = () => row.scrollBy({ left: 540, behavior: "smooth" });
      rowWrap.append(leftBtn, row, rightBtn);
      block.appendChild(rowWrap);
    }
    wrap.appendChild(block);
  }
}

function renderWorkshopPager() {
  const pager = document.getElementById("wsPager");
  const totalPages = Math.max(1, Math.min(200, Math.ceil(wsTotalResults / 50)));
  if (currentTab !== "workshop" || wsLoading || wsError || !wsItems.length) {
    pager.style.display = "none";
    return;
  }
  pager.style.display = "flex";
  pager.innerHTML = "";
  const addBtn = (lbl, pageNum, disabled, cur) => {
    const b = document.createElement("button");
    b.textContent = lbl;
    if (cur) b.className = "cur";
    b.disabled = disabled;
    b.onclick = () => { wsPage = pageNum; fetchWorkshop(); };
    pager.appendChild(b);
  };
  addBtn("<", Math.max(1, wsPage - 1), wsPage <= 1, false);
  const start = Math.max(1, wsPage - 2);
  const end = Math.min(totalPages, start + 4);
  for (let p = start; p <= end; p++) addBtn(String(p), p, false, p === wsPage);
  if (end < totalPages) {
    const dots = document.createElement("span");
    dots.textContent = "...";
    dots.style.color = "var(--muted)";
    pager.appendChild(dots);
    addBtn(String(totalPages), totalPages, false, false);
  }
  addBtn(">", Math.min(totalPages, wsPage + 1), wsPage >= totalPages, false);
}

function renderGrid() {
  const grid = document.getElementById("grid");
  const ph = document.getElementById("placeholderTab");
  const tb = document.getElementById("installedToolbar");
  const disc = document.getElementById("discoverWrap");
  const pager = document.getElementById("wsPager");

  if (currentTab === "discover") {
    tb.style.display = "none";
    grid.style.display = "none";
    pager.style.display = "none";
    ph.style.display = "none";
    document.getElementById("filterDrawer").classList.remove("open");
    disc.style.display = "flex";
    renderDiscover();
    return;
  }

  disc.style.display = "none";
  tb.style.display = "flex";
  ph.style.display = "none";

  if (currentTab === "workshop") {
    grid.style.display = "grid";
    grid.innerHTML = "";
    if (!state.steamConnected) {
      grid.style.display = "none";
      pager.style.display = "none";
      ph.style.display = "block";
      ph.innerHTML = `<h2>Steam Offline</h2><p>Launch the Steam desktop client to search &amp; subscribe to Steam Workshop (AppID 431960).</p>`;
      return;
    }
    if (wsLoading) {
      grid.style.display = "none";
      pager.style.display = "none";
      ph.style.display = "block";
      ph.innerHTML = `<h2>Querying Steam Workshop...</h2><p>Fetching page ${wsPage} via native ISteamUGC.</p>`;
      return;
    }
    if (wsError) {
      grid.style.display = "none";
      pager.style.display = "none";
      ph.style.display = "block";
      ph.innerHTML = `<h2>Workshop Error</h2><p>${esc(wsError)}</p>`;
      return;
    }
    for (const it of wsItems) grid.appendChild(makeUgcCard(it));
    renderWorkshopPager();
    return;
  }

  pager.style.display = "none";
  grid.style.display = "grid";
  grid.innerHTML = "";

  const q = document.getElementById("searchInput").value.trim().toLowerCase();
  const allowedTypes = new Set([...document.querySelectorAll(".f-type:checked")].map(i => i.value.toLowerCase()));
  const allowedSrcs = new Set([...document.querySelectorAll(".f-src:checked")].map(i => i.value.toLowerCase()));
  const tagVal = document.getElementById("tagFilterSel").value;

  let list = state.wallpapers.filter(w => {
    if (!allowedTypes.has(w.type.toLowerCase())) return false;
    if (!allowedSrcs.has(w.source.toLowerCase())) return false;
    if (tagVal && !(w.tags || []).includes(tagVal)) return false;
    if (!q) return true;
    return w.title.toLowerCase().includes(q)
      || w.id.toLowerCase().includes(q)
      || (w.tags || []).some(t => t.toLowerCase().includes(q));
  });

  const dir = sortAsc ? 1 : -1;
  list.sort((a, b) => {
    if (sortField === "name") return dir * a.title.localeCompare(b.title);
    if (sortField === "type") return dir * (a.type.localeCompare(b.type) || a.title.localeCompare(b.title));
    if (sortField === "recent") return dir * ((a.mtimeSecs || 0) - (b.mtimeSecs || 0));
    if (sortField === "size") return dir * ((a.sizeBytes || 0) - (b.sizeBytes || 0));
    return 0;
  });

  const runningSet = new Set(Object.values(state.activeByMonitor || {}));
  if (state.activePath) runningSet.add(state.activePath);

  for (const w of list) {
    const card = document.createElement("div");
    card.className = "card"
      + (selectedPath === w.path ? " selected" : "")
      + (runningSet.has(w.path) ? " running" : "");
    card.onclick = () => { selectedPath = w.path; selectedUgc = null; renderGrid(); renderInspector(); };
    card.ondblclick = () => send({ cmd: "apply", path: w.path, monitor: activeMonitorArg() });

    const srcLabel = w.source === "WE Preset" ? "Built-in" : w.source;
    card.innerHTML = `
      <div class="card-media">
        <img loading="lazy" decoding="async" src="${w.hasPreview ? "frameui://localhost/preview/" + w.idx : ""}" alt="" />
        <div class="card-badges">
          <span class="badge type">${esc(w.type)}</span>
          <span class="badge">${esc(srcLabel)}</span>
        </div>
        <div class="card-overlay"><div class="card-title">${esc(w.title)}</div></div>
      </div>`;
    grid.appendChild(card);
  }

  document.getElementById("footerStatus").textContent = state.activePath
    ? (state.paused ? "Paused: " : "Active: ") + (state.wallpapers.find(x => x.path === state.activePath)?.title || state.activePath.split("/").pop())
    : `Showing ${list.length} of ${state.wallpapers.length} wallpapers`;
}

function renderInspector() {
  const el = document.getElementById("inspector");

  if (selectedUgc) {
    const it = selectedUgc;
    const localWp = state.wallpapers.find(x => x.id === it.id);
    const dl = downloads[it.id];
    const isInstalled = Boolean(localWp || it.installed || (dl && dl.installed));
    const isDownloading = Boolean(dl && !dl.installed);
    const pct = dl && dl.total > 0 ? Math.min(100, Math.round((dl.downloaded / dl.total) * 100)) : 0;
    const scorePct = Math.round((it.score || 0) * 100);

    el.innerHTML = `
      <img class="insp-preview" src="${esc(it.previewUrl)}" alt="" />
      <h2 class="insp-title">${esc(it.title)}</h2>
      <div class="insp-meta">
        <span class="badge type">${esc(it.wallpaperType)}</span>
        <span class="badge">By ${esc(it.author || "Unknown")}</span>
        <span class="badge">${fmtSize(it.fileSizeBytes)}</span>
        <span class="badge">${scorePct}% (&uarr;${it.upvotes} / &darr;${it.downvotes})</span>
        ${it.resolution ? `<span class="badge">${esc(it.resolution)}</span>` : ""}
      </div>
      ${it.tags.length ? `<div class="insp-meta">${it.tags.slice(0, 8).map(t => `<span class="badge">${esc(t)}</span>`).join("")}</div>` : ""}
      ${it.description ? `<div style="font-size:12px;color:var(--muted);max-height:90px;overflow-y:auto;white-space:pre-wrap;">${esc(it.description)}</div>` : ""}
      ${isDownloading ? `
        <div class="progress-wrap">
          <div class="progress-fill" style="width:${pct}%"></div>
          <div class="progress-txt">${dl.total > 0 ? `Downloading ${pct}% (${fmtSize(dl.downloaded)} / ${fmtSize(dl.total)})` : "Starting download..."}</div>
        </div>` : ""}
      <div class="insp-actions">
        ${isInstalled && localWp
          ? `<button id="ugcApplyBtn" class="primary full">Apply Wallpaper</button>`
          : `<button id="ugcSubBtn" class="primary full" ${isDownloading ? "disabled" : ""}>${isDownloading ? "Downloading..." : "Subscribe"}</button>`}
        ${(isInstalled || it.subscribed) ? `<button id="ugcUnsubBtn" class="danger full">Unsubscribe</button>` : ""}
      </div>
      ${!isInstalled ? `<label class="check-row"><input id="autoApplyCb" type="checkbox" ${autoApplyOnFinish ? "checked" : ""} /> Auto-apply when downloaded</label>` : ""}
      <div class="vote-row">
        <button id="ugcLikeBtn">&uarr; Like</button>
        <button id="ugcDislikeBtn">&darr; Dislike</button>
        <button id="ugcFavBtn">&starf; Favorite</button>
      </div>`;

    if (document.getElementById("ugcApplyBtn") && localWp) {
      document.getElementById("ugcApplyBtn").onclick = () => send({ cmd: "apply", path: localWp.path, monitor: activeMonitorArg() });
    }
    if (document.getElementById("ugcSubBtn")) {
      document.getElementById("ugcSubBtn").onclick = () => {
        downloads[it.id] = { downloaded: 0, total: 0, installed: false };
        send({ cmd: "steamSubscribe", id: it.id, autoApply: autoApplyOnFinish, monitor: activeMonitorArg() });
        renderInspector();
      };
    }
    if (document.getElementById("ugcUnsubBtn")) {
      document.getElementById("ugcUnsubBtn").onclick = () => send({ cmd: "steamUnsubscribe", id: it.id });
    }
    if (document.getElementById("autoApplyCb")) {
      document.getElementById("autoApplyCb").onchange = (e) => { autoApplyOnFinish = e.target.checked; };
    }
    document.getElementById("ugcLikeBtn").onclick = () => send({ cmd: "steamVote", id: it.id, voteUp: true });
    document.getElementById("ugcDislikeBtn").onclick = () => send({ cmd: "steamVote", id: it.id, voteUp: false });
    document.getElementById("ugcFavBtn").onclick = () => send({ cmd: "steamFavorite", id: it.id });
    return;
  }

  const w = state.wallpapers.find(x => x.path === selectedPath);
  if (!w) {
    el.innerHTML = `<div class="inspector-empty">Please select a wallpaper</div>`;
    return;
  }

  const isRunning = state.activePath === w.path || Object.values(state.activeByMonitor || {}).includes(w.path);
  const inPl = (state.playlist.items || []).includes(w.path);
  const pb = w.playback || {};
  const vol = pb.volume ?? state.settings.masterVolume ?? 50;
  const rate = pb.playbackRate ?? 1.0;
  const align = pb.alignment ?? "fill";
  const fpsOv = pb.fpsOverride ?? 0;

  el.innerHTML = `
    <img class="insp-preview" src="${w.hasPreview ? "frameui://localhost/preview/" + w.idx : ""}" alt="" />
    <h2 class="insp-title">${esc(w.title)}</h2>
    <div class="insp-meta">
      <span class="badge type">${esc(w.type)}</span>
      <span class="badge">${esc(w.source === "WE Preset" ? "Built-in" : w.source)}</span>
      <span class="badge">ID: ${esc(w.id)}</span>
      <span class="badge">${fmtSize(w.sizeBytes)}</span>
    </div>
    ${w.tags.length ? `<div class="insp-meta">${w.tags.slice(0, 6).map(t => `<span class="badge">${esc(t)}</span>`).join("")}</div>` : ""}

    <div class="insp-actions">
      <button id="applyBtn" class="primary full">${isRunning ? "Reload Wallpaper" : "Apply Wallpaper"}</button>
      ${isRunning ? `<button id="stopBtn" class="danger">Stop</button>` : `<button id="plBtn">${inPl ? "Remove Playlist" : "+ Playlist"}</button>`}
      <button id="openDirBtn">Open Folder</button>
      <button id="unsubBtn" class="danger">${w.source === "Workshop" ? "Unsubscribe" : "Delete"}</button>
      ${isRunning ? `<button id="plBtn2">${inPl ? "Remove Playlist" : "+ Playlist"}</button>` : ""}
    </div>

    <div class="section">
      <div class="section-title">Playback</div>
      <div class="field"><label>Volume (<span id="iVolLbl">${vol}%</span>)</label>
        <input id="iVol" type="range" min="0" max="100" value="${vol}" />
      </div>
      <div class="field"><label>Playback Rate (<span id="iRateLbl">${Number(rate).toFixed(2)}x</span>)</label>
        <input id="iRate" type="range" min="0.25" max="2.0" step="0.05" value="${rate}" />
      </div>
      <div class="field"><label>Alignment / Fill</label>
        <select id="iAlign">
          <option value="fill">Fill (Cover)</option>
          <option value="fit">Fit (Center)</option>
          <option value="stretch">Stretch</option>
          <option value="center">Center (1:1)</option>
        </select>
      </div>
      <div class="field"><label>FPS Override</label>
        <select id="iFps">
          <option value="0">Global Default</option>
          <option value="15">15 FPS</option>
          <option value="24">24 FPS</option>
          <option value="30">30 FPS</option>
          <option value="60">60 FPS</option>
        </select>
      </div>
    </div>

    <div id="propsSec" class="section" style="display:none;">
      <div class="section-head">
        <span class="section-title">User Properties</span>
        <button id="resetPropsBtn" style="padding:2px 8px;font-size:11px;">Reset</button>
      </div>
      <div id="propsList" style="display:flex;flex-direction:column;gap:7px;"></div>
    </div>`;

  document.getElementById("iAlign").value = align;
  document.getElementById("iFps").value = String(fpsOv);

  document.getElementById("applyBtn").onclick = () => send({ cmd: "apply", path: w.path, monitor: activeMonitorArg() });
  const stopBtn = document.getElementById("stopBtn");
  if (stopBtn) stopBtn.onclick = () => send({ cmd: "stop" });
  const togglePl = () => send({ cmd: inPl ? "playlistRemove" : "playlistAdd", path: w.path });
  if (document.getElementById("plBtn")) document.getElementById("plBtn").onclick = togglePl;
  if (document.getElementById("plBtn2")) document.getElementById("plBtn2").onclick = togglePl;
  document.getElementById("openDirBtn").onclick = () => send({ cmd: "openFolder", path: w.path });
  document.getElementById("unsubBtn").onclick = () => send({ cmd: "unsubscribeOrDelete", path: w.path, id: w.id, isWorkshop: w.source === "Workshop" });

  const pushPlayback = () => send({
    cmd: "setPlayback",
    path: w.path,
    volume: Number(document.getElementById("iVol").value),
    playbackRate: Number(document.getElementById("iRate").value),
    alignment: document.getElementById("iAlign").value,
    fpsOverride: Number(document.getElementById("iFps").value) || null,
  });
  document.getElementById("iVol").oninput = (e) => { document.getElementById("iVolLbl").textContent = e.target.value + "%"; };
  document.getElementById("iRate").oninput = (e) => { document.getElementById("iRateLbl").textContent = Number(e.target.value).toFixed(2) + "x"; };
  for (const id of ["iVol", "iRate", "iAlign", "iFps"]) document.getElementById(id).onchange = pushPlayback;

  const props = w.properties || [];
  if (props.length > 0) {
    document.getElementById("propsSec").style.display = "flex";
    document.getElementById("resetPropsBtn").onclick = () => send({ cmd: "resetProperties", path: w.path });
    const listEl = document.getElementById("propsList");
    for (const p of props) {
      const row = document.createElement("div");
      row.className = "field";
      const lbl = document.createElement("label");
      lbl.textContent = p.label || p.key;
      lbl.title = p.label || p.key;
      row.appendChild(lbl);

      const sendProp = (val) => send({ cmd: "setProperty", path: w.path, key: p.key, value: val });
      if (p.kind === "bool") {
        const cb = document.createElement("input");
        cb.type = "checkbox";
        cb.checked = Boolean(p.value);
        cb.onchange = () => sendProp(cb.checked);
        row.appendChild(cb);
      } else if (p.kind === "color") {
        const col = document.createElement("input");
        col.type = "color";
        col.value = rgbFloatToHex(p.value);
        col.onchange = () => sendProp(hexToRgbFloat(col.value));
        row.appendChild(col);
      } else if (p.kind === "slider") {
        const rng = document.createElement("input");
        rng.type = "range";
        rng.min = p.min ?? 0;
        rng.max = p.max ?? 100;
        rng.step = (rng.max - rng.min) <= 2 ? "0.05" : "1";
        rng.value = Number(p.value ?? rng.min);
        rng.onchange = () => sendProp(Number(rng.value));
        row.appendChild(rng);
      } else if (p.kind === "combo" && p.options && p.options.length) {
        const sel = document.createElement("select");
        for (const opt of p.options) {
          const o = document.createElement("option");
          o.value = JSON.stringify(opt.value);
          o.textContent = opt.label || String(opt.value);
          if (JSON.stringify(opt.value) === JSON.stringify(p.value)) o.selected = true;
          sel.appendChild(o);
        }
        sel.onchange = () => { try { sendProp(JSON.parse(sel.value)); } catch {} };
        row.appendChild(sel);
      } else if (p.kind === "textinput") {
        const inp = document.createElement("input");
        inp.type = "text";
        inp.value = String(p.value ?? "");
        inp.onchange = () => sendProp(inp.value);
        row.appendChild(inp);
      } else {
        continue;
      }
      listEl.appendChild(row);
    }
  }
}

function renderPlaylistStrip() {
  const pl = state.playlist || { items: [] };
  document.getElementById("plCount").textContent = String(pl.items.length);
  const wrap = document.getElementById("plThumbs");
  wrap.innerHTML = "";
  for (const path of pl.items) {
    const w = state.wallpapers.find(x => x.path === path);
    const tile = document.createElement("div");
    tile.className = "pl-thumb";
    tile.title = w ? w.title : path.split("/").pop();
    tile.innerHTML = `<img src="${w && w.hasPreview ? "frameui://localhost/preview/" + w.idx : ""}" alt="" /><button class="rm">&times;</button>`;
    tile.onclick = (e) => {
      if (e.target.classList.contains("rm")) { send({ cmd: "playlistRemove", path }); return; }
      send({ cmd: "apply", path, monitor: activeMonitorArg() });
    };
    wrap.appendChild(tile);
  }
}

function renderDisplaysModal() {
  document.getElementById("displayModeSel").value = displayMode;
  const wrap = document.getElementById("monitorCards");
  wrap.innerHTML = "";
  for (const m of state.monitors) {
    const activeWp = state.activeByMonitor[m.name] || state.activeByMonitor["all"] || "";
    const wpTitle = state.wallpapers.find(x => x.path === activeWp)?.title || "None";
    const card = document.createElement("div");
    card.className = "mon-card" + (targetMonitor === m.name ? " active" : "");
    card.innerHTML = `<h4>${esc(m.name)}</h4><div>${m.width} &times; ${m.height}</div><div>Active: ${esc(wpTitle)}</div>`;
    card.onclick = () => {
      targetMonitor = m.name;
      displayMode = "per-monitor";
      renderDisplaysModal();
    };
    wrap.appendChild(card);
  }
}

let draftRules = [];
let draftBlocklist = [];
let draftPreset = "high";
let draftHighPrio = false;

function applyAppearanceClasses() {
  const lx = (state.settings && state.settings.linux) || {};
  document.body.classList.remove("theme-dark", "theme-light", "seasonal", "ui-low", "ui-medium");
  if (lx.uiTheme === "dark") document.body.classList.add("theme-dark");
  if (lx.uiTheme === "light") document.body.classList.add("theme-light");
  if (lx.seasonalTheming) document.body.classList.add("seasonal");
  if (lx.uiQuality === "low") document.body.classList.add("ui-low");
  if (lx.uiQuality === "medium") document.body.classList.add("ui-medium");
  const grid = document.getElementById("grid");
  grid.classList.remove("trans-fade", "trans-slide");
  if (lx.browserTransition === "fade") grid.classList.add("trans-fade");
  if (lx.browserTransition === "slide") grid.classList.add("trans-slide");
}

function renderRulesModal() {
  document.getElementById("sRuleCount").textContent = String(draftRules.length);
  const wrap = document.getElementById("rulesList");
  wrap.innerHTML = draftRules.length ? "" : '<div style="color:var(--muted);font-size:12px;">No application rules configured.</div>';
  draftRules.forEach((r, idx) => {
    const row = document.createElement("div");
    row.className = "rule-item";
    row.innerHTML = `<span><strong>${esc(r.pattern)}</strong> &mdash; ${esc(r.condition)} &rarr; <em>${esc(r.action)}</em></span><button class="danger" style="padding:2px 7px;">Remove</button>`;
    row.querySelector("button").onclick = () => { draftRules.splice(idx, 1); renderRulesModal(); };
    wrap.appendChild(row);
  });
}

function renderBlocklistModal() {
  document.getElementById("sBlockCount").textContent = String(draftBlocklist.length);
  const wrap = document.getElementById("blockList");
  wrap.innerHTML = draftBlocklist.length ? "" : '<div style="color:var(--muted);font-size:12px;">No blocked media players.</div>';
  draftBlocklist.forEach((app, idx) => {
    const row = document.createElement("div");
    row.className = "rule-item";
    row.innerHTML = `<span>${esc(app)}</span><button class="danger" style="padding:2px 7px;">Remove</button>`;
    row.querySelector("button").onclick = () => { draftBlocklist.splice(idx, 1); renderBlocklistModal(); };
    wrap.appendChild(row);
  });
}

function populateSettingsModal() {
  const s = state.settings || {};
  const lx = s.linux || {};
  draftRules = JSON.parse(JSON.stringify(lx.linuxAppRules || []));
  draftBlocklist = [...(lx.mediaBlocklist || [])];
  draftPreset = s.qualityPreset || "high";
  draftHighPrio = Boolean(lx.highPriorityStartup);

  document.getElementById("sOtherFocused").value = lx.onOtherFocused || "keep";
  document.getElementById("sOtherMax").value = lx.onOtherMaximized || (s.pauseOnMaximized ? "pause" : "keep");
  document.getElementById("sOtherFs").value = lx.onOtherFullscreen || (s.pauseOnFullscreen ? "pause" : "keep");
  document.getElementById("sOtherAudio").value = lx.onOtherAudio || (s.muteOnOtherAudio ? "mute" : "keep");
  document.getElementById("sDisplayAsleep").value = lx.onDisplayAsleep || "stop";
  renderRulesModal();

  document.querySelectorAll("[data-qpreset]").forEach(b => b.classList.toggle("active", b.dataset.qpreset === draftPreset));
  document.getElementById("sFps").value = String(s.targetFps || 30);
  document.getElementById("sFpsLbl").textContent = String(s.targetFps || 30);
  document.getElementById("sPostProc").value = lx.postProcessing || (s.bloomEnabled ? "enabled" : "disabled");
  document.getElementById("sMsaa").value = String(lx.msaaSamples || 1);
  document.getElementById("sTexRes").value = lx.textureResolution || "auto";
  document.getElementById("sShadows").value = s.shadowQuality || "high";
  document.getElementById("sPcss").checked = Boolean(lx.softShadowsPcss);
  document.getElementById("sSsao").value = s.ssaoEnabled ? "enabled" : "disabled";
  document.getElementById("sVolumetric").value = lx.volumetricLighting || "medium";
  document.getElementById("sReflections").checked = Boolean(s.reflectionsEnabled ?? true);
  document.getElementById("sPrefGpu").value = lx.preferredGpu || "igpu";
  document.getElementById("sAdaptiveFps").checked = Boolean(lx.adaptiveFpsEnabled ?? true);
  document.getElementById("sIdleFps").value = String(lx.adaptiveIdleFps || 15);
  document.getElementById("sIdleDelay").value = String(lx.adaptiveIdleDelaySecs || 10);
  document.getElementById("sGamingMode").checked = Boolean(lx.gamingModeEnabled ?? true);
  document.getElementById("sGamingProcs").value = (lx.gamingModeProcesses || ["gamescope","gamemoded","steam_app_*","wine64-preloader","reaper"]).join(", ");
  document.getElementById("sSyncKonsole").checked = Boolean(lx.syncKonsoleColors);
  document.getElementById("sPerDesktop").checked = Boolean(lx.perDesktopEnabled);
  document.getElementById("sTransMode").value = lx.transitionMode || "crossfade";
  document.getElementById("sTransMs").value = String(lx.transitionDurationMs ?? 400);
  document.getElementById("pTelemetry").checked = Boolean(lx.pluginHardwareTelemetry ?? true);

  document.getElementById("sAutostart").checked = Boolean(s.autostart);
  document.getElementById("sHighPrioBtn").classList.toggle("active-toggle", draftHighPrio);
  document.getElementById("sStartMin").checked = Boolean(s.startMinimized);
  document.getElementById("sCrashProt").checked = Boolean(lx.crashProtection ?? true);
  document.getElementById("sSafeHib").checked = Boolean(lx.safeStartAfterHibernation ?? true);

  document.getElementById("sLang").value = s.language || "en";
  document.getElementById("sTransition").value = lx.browserTransition || "fade";
  const hk = lx.hotkeys || {};
  document.getElementById("hkPause").value = hk.pauseResume || "Ctrl+Alt+P";
  document.getElementById("hkMute").value = hk.muteUnmute || "Ctrl+Alt+M";
  document.getElementById("hkNext").value = hk.nextWallpaper || "Ctrl+Alt+N";
  document.getElementById("hkUi").value = hk.toggleUi || "Ctrl+Alt+W";

  document.getElementById("sKdeAccent").value = lx.kdeAccentColor || "disabled";
  document.getElementById("sMonId").value = lx.monitorIdentification || "connector";
  document.getElementById("sResumeSwitch").checked = Boolean(lx.resumeWhileSwitchingWindows ?? true);
  document.getElementById("sOverrideDesk").checked = Boolean(lx.overrideDesktopWallpaper);
  document.getElementById("sOverrideLock").checked = Boolean(lx.overrideLockscreenImage);

  document.getElementById("sMediaEnabled").checked = Boolean(lx.mediaIntegrationEnabled ?? true);
  renderBlocklistModal();

  document.getElementById("sTheme").value = lx.uiTheme || "dark_old";
  document.getElementById("sSeasonal").checked = Boolean(lx.seasonalTheming);
  document.getElementById("sUiHwAccel").checked = Boolean(lx.uiHwAccel ?? true);
  document.getElementById("sUiQuality").value = lx.uiQuality || "high";

  document.getElementById("sAudioOutput").checked = !Boolean(s.muted);
  const devSel = document.getElementById("sRecDev");
  devSel.innerHTML = (state.audioSources || [{ id: "@DEFAULT_MONITOR@", label: "Default Output Monitor" }])
    .map(src => `<option value="${esc(src.id)}">${esc(src.label)}</option>`).join("");
  devSel.value = lx.recordingDevice || "@DEFAULT_MONITOR@";
  document.getElementById("sRecVol").value = String(lx.recordingVolume ?? 100);
  document.getElementById("sRecVolLbl").textContent = String(lx.recordingVolume ?? 100);
  document.getElementById("sRecThr").value = String(lx.recordingThreshold ?? 5);
  document.getElementById("sRecThrLbl").textContent = String(lx.recordingThreshold ?? 5);
  document.getElementById("sReloadOutput").checked = Boolean(lx.reloadOnOutputChange ?? true);

  document.getElementById("sVidFw").value = lx.videoFramework || "vulkan_egl";
  document.getElementById("sVidHw").checked = Boolean(lx.videoHwAccel ?? true);
  document.getElementById("sVidLoad").value = lx.videoLoading || "disk";
  document.getElementById("sVidLoop").value = lx.videoLoop || "default";
  document.getElementById("sWebmFw").value = lx.webmFramework || "libmpv";

  document.getElementById("sProcPrio").value = lx.processPriority || "below_normal";
  document.getElementById("sGfxBackend").value = lx.graphicsBackend || "vulkan";
  document.getElementById("sPauseVram").checked = Boolean(lx.pauseOnVramExhausted ?? true);
  document.getElementById("sHideMini").checked = Boolean(lx.hideOtherAppsMini);
  document.getElementById("sHiPrec").checked = Boolean(lx.highPrecisionTimers);
  document.getElementById("sRestartCrash").checked = Boolean(lx.restartAfterCrash ?? true);

  document.getElementById("sLogLevel").value = lx.logLevel || "info";
  document.getElementById("sWebkitFlags").value = lx.webkitFlags || "";
  document.getElementById("sWeOverride").value = s.weAssetsOverride || "";

  document.getElementById("pPipewire").checked = Boolean(lx.pluginPipewireAudio ?? true);
  document.getElementById("pMpris").checked = Boolean(lx.pluginMprisMedia ?? true);
  document.getElementById("pKwin").checked = Boolean(lx.pluginKwinPause ?? true);
  document.getElementById("pSteam").checked = Boolean(lx.pluginSteamUgc ?? true);
  document.getElementById("pOpenRgb").checked = Boolean(lx.pluginOpenrgb);

  const ab = state.about || {};
  document.getElementById("pOpenRgbStatus").textContent = ab.openrgbInstalled ? "openrgb CLI detected" : "Optional (openrgb not installed)";
  document.getElementById("abVer").textContent = "v" + (ab.version || "2.5.3");
  document.getElementById("abGpu").textContent = ab.gpu || "Vulkan GPU";
  document.getElementById("abVram").textContent = state.vram ? `${fmtSize(state.vram.used)} / ${fmtSize(state.vram.total)}` : "Unavailable";
  document.getElementById("abComp").textContent = ab.compositor || "Wayland";
  document.getElementById("abSteam").textContent = state.steamPath || "Not detected";
  document.getElementById("abSock").textContent = ab.socketPath || "-";
}

window.__onFrameState = (next) => {
  const wasConnected = state.steamConnected;
  state = next;
  const badge = document.getElementById("steamBadge");
  const online = Boolean(state.steamConnected);
  badge.className = "steam-pill" + (online ? "" : " offline");
  badge.innerHTML = online ? "&bull; Steam" : "&bull; Steam offline";
  applyAppearanceClasses();
  populateTagDropdown();
  if (online && !wasConnected && currentTab === "discover") loadDiscover();
  if (online && !wasConnected && currentTab === "workshop") fetchWorkshop();
  renderGrid();
  renderInspector();
  renderPlaylistStrip();
};

window.__onSteamEvent = (ev) => {
  if (ev.event === "queryResult") {
    if (ev.reqId === "disc:approved") {
      discoverSections.approved = { ...discoverSections.approved, loading: false, items: ev.items || [], error: ev.error };
    } else if (ev.reqId === "disc:popular") {
      discoverSections.popular = { ...discoverSections.popular, loading: false, items: ev.items || [], error: ev.error };
    } else if (ev.reqId === "disc:toprated") {
      discoverSections.toprated = { ...discoverSections.toprated, loading: false, items: ev.items || [], error: ev.error };
    } else if (ev.reqId === "ws:main") {
      wsLoading = false;
      wsItems = ev.items || [];
      wsTotalResults = ev.totalResults || 0;
      wsError = ev.error || null;
    }
    renderGrid();
  } else if (ev.event === "downloadProgress") {
    downloads[ev.id] = { downloaded: ev.downloaded, total: ev.total, installed: ev.installed };
    if (selectedUgc && selectedUgc.id === ev.id) {
      if (ev.installed) selectedUgc.installed = true;
      renderInspector();
    }
    if (ev.installed) renderGrid();
  } else if (ev.event === "unsubscribed") {
    delete downloads[ev.id];
    if (selectedUgc && selectedUgc.id === ev.id) {
      selectedUgc.subscribed = false;
      selectedUgc.installed = false;
      renderInspector();
    }
    renderGrid();
  }
};

// Event bindings
document.querySelectorAll(".tab").forEach(btn => {
  btn.onclick = () => {
    document.querySelectorAll(".tab").forEach(b => b.classList.remove("active"));
    btn.classList.add("active");
    currentTab = btn.dataset.tab;
    syncSortDropdown();
    if (currentTab === "discover" && !discoverLoaded && state.steamConnected) loadDiscover();
    else if (currentTab === "workshop" && !wsItems.length && state.steamConnected) fetchWorkshop();
    else renderGrid();
  };
});
document.getElementById("filterToggleBtn").onclick = (e) => {
  const open = document.getElementById("filterDrawer").classList.toggle("open");
  e.target.classList.toggle("active-toggle", open);
};
document.getElementById("searchInput").oninput = () => {
  if (currentTab === "installed") { renderGrid(); return; }
  clearTimeout(wsSearchTimer);
  wsSearchTimer = setTimeout(() => { wsPage = 1; fetchWorkshop(); }, 350);
};
document.getElementById("sortSelect").onchange = (e) => {
  if (currentTab === "installed") { sortField = e.target.value; renderGrid(); }
  else { wsSort = e.target.value; wsPage = 1; fetchWorkshop(); }
};
document.getElementById("sortDirBtn").onclick = (e) => {
  sortAsc = !sortAsc;
  e.target.innerHTML = sortAsc ? "&uarr; Asc" : "&darr; Desc";
  renderGrid();
};
document.querySelectorAll(".f-type, .f-src").forEach(cb => cb.onchange = () => {
  if (currentTab === "workshop") { wsPage = 1; fetchWorkshop(); } else renderGrid();
});
for (const id of ["tagFilterSel", "wsResSel", "wsAgeSel"]) {
  document.getElementById(id).onchange = () => {
    if (currentTab === "workshop") { wsPage = 1; fetchWorkshop(); } else renderGrid();
  };
}
document.getElementById("resetFiltersBtn").onclick = () => {
  document.querySelectorAll(".f-type, .f-src").forEach(cb => cb.checked = true);
  document.getElementById("tagFilterSel").value = "";
  document.getElementById("wsResSel").value = "";
  document.getElementById("wsAgeSel").value = "Everyone";
  document.getElementById("searchInput").value = "";
  if (currentTab === "workshop") { wsPage = 1; fetchWorkshop(); } else renderGrid();
};
document.getElementById("refreshBtn").onclick = () => {
  if (currentTab === "workshop") fetchWorkshop();
  else if (currentTab === "discover") loadDiscover();
  else send({ cmd: "refresh" });
};

document.getElementById("displaysBtn").onclick = () => { renderDisplaysModal(); document.getElementById("displaysModal").classList.add("open"); };
document.getElementById("displayModeSel").onchange = (e) => {
  displayMode = e.target.value;
  if (displayMode === "clone") targetMonitor = "All Monitors";
  else if (state.monitors.length) targetMonitor = state.monitors[0].name;
  renderDisplaysModal();
};

document.getElementById("settingsBtn").onclick = () => { populateSettingsModal(); document.getElementById("settingsModal").classList.add("open"); };
document.querySelectorAll(".modal-tab").forEach(btn => {
  btn.onclick = () => {
    document.querySelectorAll(".modal-tab").forEach(b => b.classList.remove("active"));
    btn.classList.add("active");
    for (const id of ["perf", "general", "plugins", "about"]) {
      document.getElementById("stab-" + id).style.display = btn.dataset.stab === id ? "flex" : "none";
    }
  };
});
document.querySelectorAll("[data-qpreset]").forEach(btn => {
  btn.onclick = () => {
    draftPreset = btn.dataset.qpreset;
    document.querySelectorAll("[data-qpreset]").forEach(b => b.classList.toggle("active", b === btn));
    const map = {
      low:    { fps: 24, post: "disabled", msaa: "1", tex: "performance", sh: "off",    pcss: false, ssao: "disabled", vol: "disabled", refl: false },
      medium: { fps: 30, post: "enabled",  msaa: "2", tex: "auto",        sh: "medium", pcss: false, ssao: "disabled", vol: "low",      refl: true  },
      high:   { fps: 30, post: "enabled",  msaa: "4", tex: "auto",        sh: "high",   pcss: false, ssao: "enabled",  vol: "medium",   refl: true  },
      ultra:  { fps: 60, post: "ultra",    msaa: "8", tex: "quality",     sh: "ultra",  pcss: true,  ssao: "enabled",  vol: "high",     refl: true  },
    }[draftPreset];
    document.getElementById("sFps").value = String(map.fps);
    document.getElementById("sFpsLbl").textContent = String(map.fps);
    document.getElementById("sPostProc").value = map.post;
    document.getElementById("sMsaa").value = map.msaa;
    document.getElementById("sTexRes").value = map.tex;
    document.getElementById("sShadows").value = map.sh;
    document.getElementById("sPcss").checked = map.pcss;
    document.getElementById("sSsao").value = map.ssao;
    document.getElementById("sVolumetric").value = map.vol;
    document.getElementById("sReflections").checked = map.refl;
  };
});
document.getElementById("sFps").oninput = (e) => { document.getElementById("sFpsLbl").textContent = e.target.value; };
document.getElementById("sRecVol").oninput = (e) => { document.getElementById("sRecVolLbl").textContent = e.target.value; };
document.getElementById("sRecThr").oninput = (e) => { document.getElementById("sRecThrLbl").textContent = e.target.value; };
document.getElementById("sHighPrioBtn").onclick = (e) => {
  draftHighPrio = !draftHighPrio;
  e.target.classList.toggle("active-toggle", draftHighPrio);
};
document.getElementById("openRulesBtn").onclick = () => { renderRulesModal(); document.getElementById("rulesModal").classList.add("open"); };
document.getElementById("addRuleBtn").onclick = () => {
  const pat = document.getElementById("newRulePat").value.trim();
  if (!pat) return;
  draftRules.push({ pattern: pat, condition: document.getElementById("newRuleCond").value, action: document.getElementById("newRuleAct").value });
  document.getElementById("newRulePat").value = "";
  renderRulesModal();
};
document.getElementById("openHotkeysBtn").onclick = () => document.getElementById("hotkeysModal").classList.add("open");
document.getElementById("openDisplaysFromSetBtn").onclick = () => { closeModals(); renderDisplaysModal(); document.getElementById("displaysModal").classList.add("open"); };
document.getElementById("openBlocklistBtn").onclick = () => { renderBlocklistModal(); document.getElementById("blocklistModal").classList.add("open"); };
document.getElementById("addBlockBtn").onclick = () => {
  const app = document.getElementById("newBlockApp").value.trim();
  if (!app || draftBlocklist.includes(app)) return;
  draftBlocklist.push(app);
  document.getElementById("newBlockApp").value = "";
  renderBlocklistModal();
};
document.getElementById("openDevtoolsBtn").onclick = () => send({ cmd: "openDevtools" });
let resetArmedUntil = 0;
document.getElementById("resetAllBtn").onclick = (e) => {
  const now = Date.now();
  if (now > resetArmedUntil) {
    resetArmedUntil = now + 4000;
    e.target.textContent = "Click again to confirm RESET";
    setTimeout(() => { if (Date.now() >= resetArmedUntil) e.target.textContent = "RESET"; }, 4100);
    return;
  }
  resetArmedUntil = 0;
  e.target.textContent = "RESET";
  send({ cmd: "resetAllSettings" });
  closeModals();
};
document.getElementById("abOpenConfigBtn").onclick = () => send({ cmd: "openConfigDir" });
document.getElementById("abOpenLogBtn").onclick = () => send({ cmd: "openLogFile" });

document.getElementById("saveSettingsBtn").onclick = () => {
  const maxAct = document.getElementById("sOtherMax").value;
  const fsAct = document.getElementById("sOtherFs").value;
  const audAct = document.getElementById("sOtherAudio").value;
  const texRes = document.getElementById("sTexRes").value;
  const renderScale = texRes === "performance" ? 50 : 100;
  send({
    cmd: "saveSettings",
    language: document.getElementById("sLang").value,
    qualityPreset: draftPreset,
    targetFps: Number(document.getElementById("sFps").value) || 30,
    renderScalePercent: renderScale,
    bloomEnabled: document.getElementById("sPostProc").value !== "disabled",
    shadowQuality: document.getElementById("sShadows").value,
    reflectionsEnabled: document.getElementById("sReflections").checked,
    ssaoEnabled: document.getElementById("sSsao").value === "enabled",
    pauseOnMaximized: maxAct === "pause" || maxAct === "stop",
    pauseOnFullscreen: fsAct === "pause" || fsAct === "stop",
    pauseFreeMemory: maxAct === "stop" || fsAct === "stop",
    muteOnOtherAudio: audAct === "mute",
    highPerfGpu: document.getElementById("sVidHw").checked,
    autostart: document.getElementById("sAutostart").checked,
    startMinimized: document.getElementById("sStartMin").checked,
    weAssetsOverride: document.getElementById("sWeOverride").value.trim(),
    muted: !document.getElementById("sAudioOutput").checked,
    linux: {
      onOtherFocused: document.getElementById("sOtherFocused").value,
      onOtherMaximized: maxAct,
      onOtherFullscreen: fsAct,
      onOtherAudio: audAct,
      onDisplayAsleep: document.getElementById("sDisplayAsleep").value,
      linuxAppRules: draftRules,
      postProcessing: document.getElementById("sPostProc").value,
      msaaSamples: Number(document.getElementById("sMsaa").value) || 1,
      textureResolution: texRes,
      softShadowsPcss: document.getElementById("sPcss").checked,
      volumetricLighting: document.getElementById("sVolumetric").value,
      highPriorityStartup: draftHighPrio,
      crashProtection: document.getElementById("sCrashProt").checked,
      safeStartAfterHibernation: document.getElementById("sSafeHib").checked,
      browserTransition: document.getElementById("sTransition").value,
      hotkeys: {
        pauseResume: document.getElementById("hkPause").value.trim() || "Ctrl+Alt+P",
        muteUnmute: document.getElementById("hkMute").value.trim() || "Ctrl+Alt+M",
        nextWallpaper: document.getElementById("hkNext").value.trim() || "Ctrl+Alt+N",
        toggleUi: document.getElementById("hkUi").value.trim() || "Ctrl+Alt+W",
      },
      kdeAccentColor: document.getElementById("sKdeAccent").value,
      monitorIdentification: document.getElementById("sMonId").value,
      resumeWhileSwitchingWindows: document.getElementById("sResumeSwitch").checked,
      overrideDesktopWallpaper: document.getElementById("sOverrideDesk").checked,
      overrideLockscreenImage: document.getElementById("sOverrideLock").checked,
      mediaIntegrationEnabled: document.getElementById("sMediaEnabled").checked,
      mediaBlocklist: draftBlocklist,
      uiTheme: document.getElementById("sTheme").value,
      seasonalTheming: document.getElementById("sSeasonal").checked,
      uiHwAccel: document.getElementById("sUiHwAccel").checked,
      uiQuality: document.getElementById("sUiQuality").value,
      recordingDevice: document.getElementById("sRecDev").value || "@DEFAULT_MONITOR@",
      recordingVolume: Number.isFinite(Number(document.getElementById("sRecVol").value)) ? Number(document.getElementById("sRecVol").value) : 100,
      recordingThreshold: Number.isFinite(Number(document.getElementById("sRecThr").value)) ? Number(document.getElementById("sRecThr").value) : 0,
      reloadOnOutputChange: document.getElementById("sReloadOutput").checked,
      videoFramework: document.getElementById("sVidFw").value,
      videoHwAccel: document.getElementById("sVidHw").checked,
      videoLoading: document.getElementById("sVidLoad").value,
      videoLoop: document.getElementById("sVidLoop").value,
      webmFramework: document.getElementById("sWebmFw").value,
      processPriority: document.getElementById("sProcPrio").value,
      graphicsBackend: document.getElementById("sGfxBackend").value,
      pauseOnVramExhausted: document.getElementById("sPauseVram").checked,
      hideOtherAppsMini: document.getElementById("sHideMini").checked,
      highPrecisionTimers: document.getElementById("sHiPrec").checked,
      restartAfterCrash: document.getElementById("sRestartCrash").checked,
      logLevel: document.getElementById("sLogLevel").value,
      webkitFlags: document.getElementById("sWebkitFlags").value.trim(),
      pluginPipewireAudio: document.getElementById("pPipewire").checked,
      pluginMprisMedia: document.getElementById("pMpris").checked,
      pluginKwinPause: document.getElementById("pKwin").checked,
      pluginSteamUgc: document.getElementById("pSteam").checked,
      pluginOpenrgb: document.getElementById("pOpenRgb").checked,
      pluginHardwareTelemetry: document.getElementById("pTelemetry").checked,
      preferredGpu: document.getElementById("sPrefGpu").value || "igpu",
      perDesktopEnabled: document.getElementById("sPerDesktop").checked,
      perDesktopWallpapers: (state.settings.linux && state.settings.linux.perDesktopWallpapers) || {},
      transitionMode: document.getElementById("sTransMode").value || "crossfade",
      transitionDurationMs: Math.max(0, Math.min(1000, Number(document.getElementById("sTransMs").value) || 0)),
      adaptiveFpsEnabled: document.getElementById("sAdaptiveFps").checked,
      adaptiveIdleFps: Math.max(1, Math.min(60, Number(document.getElementById("sIdleFps").value) || 15)),
      adaptiveIdleDelaySecs: Math.max(1, Math.min(300, Number(document.getElementById("sIdleDelay").value) || 10)),
      gamingModeEnabled: document.getElementById("sGamingMode").checked,
      gamingModeProcesses: document.getElementById("sGamingProcs").value.split(",").map(s => s.trim()).filter(Boolean),
      syncKonsoleColors: document.getElementById("sSyncKonsole").checked,
    },
  });
  closeModals();
};

document.getElementById("plConfigBtn").onclick = () => {
  document.getElementById("plCfgInterval").value = String(state.playlist.intervalMins || 0);
  document.getElementById("plCfgOrder").value = state.playlist.order || "sequential";
  document.getElementById("plCfgLogin").checked = Boolean(state.playlist.changeOnLogin);
  document.getElementById("plModal").classList.add("open");
};
document.getElementById("savePlCfgBtn").onclick = () => {
  send({
    cmd: "playlistConfigure",
    intervalMins: Number(document.getElementById("plCfgInterval").value) || 0,
    order: document.getElementById("plCfgOrder").value,
    changeOnLogin: document.getElementById("plCfgLogin").checked,
  });
  closeModals();
};
document.getElementById("plAddBtn").onclick = () => { if (selectedPath) send({ cmd: "playlistAdd", path: selectedPath }); };
document.getElementById("plNextBtn").onclick = () => send({ cmd: "nextWallpaper" });
document.getElementById("plSaveBtn").onclick = () => {
  const name = prompt("Save playlist as:", "Default");
  if (name) send({ cmd: "playlistSaveNamed", name });
};
document.getElementById("plLoadBtn").onclick = () => {
  const names = Object.keys(state.playlist.saved || {});
  if (!names.length) { alert("No saved playlists yet. Click Save first."); return; }
  const name = prompt("Load saved playlist (" + names.join(", ") + "):", names[0]);
  if (name) send({ cmd: "playlistLoadNamed", name });
};

document.getElementById("openFileBtn").onclick = () => send({ cmd: "openLocalFile" });
document.getElementById("okBtn").onclick = () => send({ cmd: "okAndHide", selectedPath, monitor: activeMonitorArg() });
document.getElementById("cancelBtn").onclick = () => send({ cmd: "hideToTray" });

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    const open = document.querySelectorAll(".modal-backdrop.open");
    if (open.length > 0) {
      open.forEach(m => m.classList.remove("open"));
    } else {
      send({ cmd: "hideToTray" });
    }
  }
});
document.querySelectorAll(".modal-backdrop").forEach(m => {
  m.addEventListener("click", (e) => { if (e.target === m) m.classList.remove("open"); });
});

send({ cmd: "ready" });
</script>
</body>
</html>
"##;
