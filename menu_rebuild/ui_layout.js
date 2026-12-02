// Lays out and draws a UI screen exported by tools/ui_export.py, the way the game's
// fwui system describes it: XAML-style measure and arrange in a 3840x2160 design space.
//
// Read from the files: element tree, sizes, margins, min/max, content modes, alignment,
// grid rows/columns, stack orientation, viewbox, texts, style font alias and size,
// colour names, gradient stops and angles, hotkeys.
// Not in the readable files, so stand-ins are used and listed in UILayout.standIns:
// colour values, which font each $font alias means, button picture per input token,
// how the game draws the hotkey hint row.
(function () {
  "use strict";
  const W = 3840, H = 2160, NS = "http://www.w3.org/2000/svg";
  const INF = 1e9;

  // ---- stand-ins (each one is listed on screen with the D key) ----
  const STAND_INS = [];
  const standIn = (what, why) => { if (!STAND_INS.some(s => s[0] === what)) STAND_INS.push([what, why]); };

  // Colour names have no values in the readable files. White for light text and lines
  // (the prompt text in the screenshot is white); emphasis levels as white with less opacity.
  const COLOURS = {
    COLOR_TEXT_LIGHT_EMPHASIS_XHIGH: [255, 255, 255, 1.0],
    COLOR_TEXT_LIGHT_EMPHASIS_HIGH: [255, 255, 255, 0.85],
    COLOR_TEXT_LIGHT_EMPHASIS_MEDIUM: [255, 255, 255, 0.7],
    COLOR_TEXT_LIGHT_EMPHASIS_LOW: [255, 255, 255, 0.5],
    COLOR_BACKGROUND_LIGHT: [255, 255, 255, 1.0],
  };
  const BACKGROUND = [32, 32, 44, 1]; // measured from the owner's screenshot
  function colour(name) {
    if (COLOURS[name]) { standIn(`colour ${name}`, "value not in the readable files; white stand-in"); return COLOURS[name]; }
    standIn(`colour ${name}`, "value not in the readable files; screenshot background colour used");
    return BACKGROUND;
  }
  const css = (c, extraAlpha = 1) => `rgba(${c[0]},${c[1]},${c[2]},${(c[3] * extraAlpha).toFixed(3)})`;

  // Button pictures for input tokens (input_icons movie: Button_30..33 = A B X Y, 34 LB, 36 RB, 38 Menu, 39 View).
  const INPUT_ICONS = {
    INPUT_FRONTEND_ACCEPT: "Main_Button_30", INPUT_FRONTEND_CANCEL: "Main_Button_31",
    INPUT_FRONTEND_X: "Main_Button_32", INPUT_FRONTEND_Y: "Main_Button_33",
    INPUT_FRONTEND_LB: "Main_Button_34", INPUT_FRONTEND_RB: "Main_Button_36",
    INPUT_FRONTEND_PAUSE: "Main_Button_38", INPUT_FRONTEND_SELECT: "Main_Button_39",
  };
  const MESSAGE_ICONS = {
    rage__fwuiInputMessageAccept: "Main_Button_30", rage__fwuiInputMessageBack: "Main_Button_31",
    rage__fwuiInputMessageExitMenu: "Main_Button_38", rage__fwuiInputMessageResetDefaults: "Main_Button_32",
    uiInputMessageToAccountPicker: "Main_Button_33",
  };

  // ---- fonts: glyph outlines from prompt_assets.js (gfxfontlib_efigs font 16) ----
  function fontFor(alias) {
    standIn(`font ${alias}`, "alias table not in the readable files; gta_art_deco_condensed_bold (font 16) stand-in");
    return window.PROMPT_ASSETS.font;
  }
  // Strong candidate: the style "size" is the line height (ascent + descent) in 2160-line units.
  function textMetrics(font, size) {
    const lineEm = (font.ascent + font.descent) / 20480;
    const scale = size / lineEm / 20480;
    return { scale, ascent: font.ascent * scale, line: size };
  }

  // ---- layout parameters ----
  const lp = el => el.layout || {};
  const margins = el => { const l = lp(el); return [l.leftMargin || 0, l.topMargin || 0, l.rightMargin || 0, l.bottomMargin || 0]; };
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  function explicitSize(el) {
    const l = lp(el);
    return [l.widthContentMode === "CONTENT_MODE_RAW" && l.width !== undefined ? l.width : null,
            l.heightContentMode === "CONTENT_MODE_RAW" && l.height !== undefined ? l.height : null];
  }
  const kids = el => el.children || [];
  const isHorizontalStack = el => (el.specialized || {}).orientation === "PANEL_ORIENT_HORIZONTAL";

  // ---- text ----
  function textRuns(el, data) {
    let raw = el.rawText || (el.text ? data.texts[el.text] : "") || "";
    if (el.text && data.texts[el.text] == null) standIn(`text ${el.text}`, "label not in the text table");
    // tokens: ~n~ new line, ~b~ bold on/off, ~INPUT_*~ button picture, others kept as text
    const runs = [];
    let bold = false;
    for (const part of raw.split(/(~[^~]*~)/)) {
      if (!part) continue;
      const tok = /^~([^~]*)~$/.exec(part);
      if (!tok) { for (const w of part.split(/( +)/)) if (w) runs.push({ text: w, bold }); continue; }
      const t = tok[1].split("|")[0];
      if (t === "n") runs.push({ newline: true });
      else if (t === "b") { bold = !bold; if (bold) standIn("~b~ (bold) text", "drawn with the same font: bold variant of the style not resolved"); }
      else if (t.startsWith("INPUT_")) runs.push({ icon: INPUT_ICONS[t] || null, token: t });
      else runs.push({ text: part, bold });
    }
    return runs;
  }
  function layoutText(el, data, maxW) {
    const st = data.styles[el.style] || {};
    if (!data.styles[el.style]) standIn(`style ${el.style}`, "not found in the style sheet");
    const font = fontFor(st.font || "$font16");
    const m = textMetrics(font, st.size || 84);
    const iconSize = m.line * 0.72;   // icon height relative to the line (prompt row: 30 px icon, 22 px capitals)
    const space = (font.glyphs[32] || { a: 0 }).a * m.scale;
    const lines = [[]];
    let x = 0, width = 0;
    const multiline = el.paragraphStyle === "MULTILINE";
    for (const r of textRuns(el, data)) {
      if (r.newline) { lines.push([]); x = 0; continue; }
      let w;
      if (r.icon !== undefined) {
        w = iconSize;
        if (!r.icon) standIn(`input ${r.token}`, "button for this input not known; drawn as an empty ring");
      } else w = [...r.text].reduce((s, ch) => s + ((font.glyphs[ch.codePointAt(0)] || {}).a || 0) * m.scale, 0);
      const isSpace = r.text !== undefined && !r.text.trim();
      if (multiline && !isSpace && x > 0 && x + w > maxW) { lines.push([]); x = 0; }
      if (isSpace && x === 0) continue;
      lines[lines.length - 1].push({ ...r, x, w });
      x += w + (r.icon !== undefined ? space * 0.5 : 0);
      width = Math.max(width, x);
    }
    return { font, m, iconSize, lines, width: Math.min(width, maxW), height: lines.length * m.line, color: st.color };
  }

  // ---- measure: desired size including margins ----
  function measure(el, availW, availH, data) {
    const [ml, mt, mr, mb] = margins(el), l = lp(el);
    const [ew, eh] = explicitSize(el);
    const innerW = (ew ?? clamp(availW - ml - mr, l.minWidth || 0, l.maxWidth ?? INF));
    const innerH = (eh ?? clamp(availH - mt - mb, l.minHeight || 0, l.maxHeight ?? INF));
    const content = measureContent(el, innerW, innerH, data);
    const w = clamp(ew ?? content[0], l.minWidth || 0, l.maxWidth ?? INF);
    const h = clamp(eh ?? content[1], l.minHeight || 0, l.maxHeight ?? INF);
    el._desired = [w + ml + mr, h + mt + mb];
    return el._desired;
  }

  function measureContent(el, w, h, data) {
    switch (el.type) {
      case "UIText": { el._text = layoutText(el, data, Math.min(w, lp(el).maxWidth ?? INF)); return [el._text.width, el._text.height]; }
      case "rage__fwuiStackPanel": {
        const horiz = isHorizontalStack(el);
        let a = 0, b = 0;
        for (const k of kids(el)) {
          const d = measure(k, horiz ? INF : w, horiz ? h : INF, data);
          a += horiz ? d[0] : d[1]; b = Math.max(b, horiz ? d[1] : d[0]);
        }
        return horiz ? [a, b] : [b, a];
      }
      case "rage__fwuiGrid": return gridMeasure(el, w, h, data);
      case "rage__fwuiViewbox": {
        let cw = 0, ch = 0;
        for (const k of kids(el)) { const d = measure(k, INF, INF, data); cw = Math.max(cw, d[0]); ch = Math.max(ch, d[1]); }
        el._child = [cw, ch];
        if (!cw || !ch) return [0, 0];
        const s = Math.min(w / cw, h / ch);
        return isFinite(s) ? [cw * s, ch * s] : [cw, ch];
      }
      default: {
        let cw = 0, ch = 0;
        for (const k of kids(el)) { const d = measure(k, w, h, data); cw = Math.max(cw, d[0]); ch = Math.max(ch, d[1]); }
        return [cw, ch];
      }
    }
  }

  // Grid tracks: PIXEL = fixed, AUTO = largest child, no type = proportional share of what is left.
  function tracks(defs, avail, children, axis) {
    defs = defs && defs.length ? defs : [{}];
    const kind = d => d.type === "SIZING_TYPE_PIXEL" ? "px" : d.type === "SIZING_TYPE_AUTO" ? "auto" : "star";
    const sizes = defs.map(d => kind(d) === "px" ? (d.size || 0) : 0);
    for (const c of children) {
      const g = c.grid || {}, i = Math.min(g[axis] || 0, defs.length - 1);
      const span = g[axis === "row" ? "rowSpan" : "columnSpan"] || 1;
      if (span === 1 && kind(defs[i]) === "auto") sizes[i] = Math.max(sizes[i], c._desired[axis === "row" ? 1 : 0]);
    }
    defs.forEach((d, i) => { if (d.minSize) sizes[i] = Math.max(sizes[i], d.minSize); });
    const fixed = sizes.reduce((s, v, i) => s + (kind(defs[i]) === "star" ? 0 : v), 0);
    const stars = defs.map(d => kind(d) === "star" ? (d.size || 1) : 0), total = stars.reduce((a, b) => a + b, 0);
    const left = Math.max(0, (isFinite(avail) && avail < INF / 2 ? avail : fixed) - fixed);
    return defs.map((d, i) => kind(d) === "star" ? left * stars[i] / (total || 1) : sizes[i]);
  }
  function gridMeasure(el, w, h, data) {
    const sp = el.specialized || {};
    for (const k of kids(el)) measure(k, w, h, data);
    const cols = tracks(sp.columns, w, kids(el), "column"), rows = tracks(sp.rows, h, kids(el), "row");
    el._cols = cols; el._rows = rows;
    // a grid with only proportional tracks and unbounded space takes its children's size
    const sw = cols.reduce((a, b) => a + b, 0), sh = rows.reduce((a, b) => a + b, 0);
    const maxKid = i => Math.max(0, ...kids(el).map(k => k._desired[i]));
    return [sw || maxKid(0), sh || maxKid(1)];
  }

  // ---- arrange: final rectangle of each element ----
  function arrange(el, x, y, w, h, data) {
    const [ml, mt, mr, mb] = margins(el), l = lp(el);
    const [ew, eh] = explicitSize(el);
    const slotW = Math.max(0, w - ml - mr), slotH = Math.max(0, h - mt - mb);
    const dw = el._desired[0] - ml - mr, dh = el._desired[1] - mt - mb;
    const ha = l.horizontalAlignment || "HALIGN_STRETCH", va = l.verticalAlignment || "VALIGN_STRETCH";
    let fw = ew ?? (ha === "HALIGN_STRETCH" ? slotW : Math.min(dw, slotW));
    let fh = eh ?? (va === "VALIGN_STRETCH" ? slotH : Math.min(dh, slotH));
    fw = clamp(fw, l.minWidth || 0, l.maxWidth ?? INF); fh = clamp(fh, l.minHeight || 0, l.maxHeight ?? INF);
    let fx = x + ml, fy = y + mt;
    if (ha === "HALIGN_CENTER") fx += (slotW - fw) / 2; else if (ha === "HALIGN_RIGHT") fx += slotW - fw;
    if (va === "VALIGN_CENTER") fy += (slotH - fh) / 2; else if (va === "VALIGN_BOTTOM") fy += slotH - fh;
    el._rect = [fx, fy, fw, fh];
    arrangeContent(el, fx, fy, fw, fh, data);
  }

  function arrangeContent(el, x, y, w, h, data) {
    switch (el.type) {
      case "rage__fwuiStackPanel": {
        const horiz = isHorizontalStack(el);
        let p = horiz ? x : y;
        for (const k of kids(el)) {
          if (horiz) { arrange(k, p, y, k._desired[0], h, data); p += k._desired[0]; }
          else { arrange(k, x, p, w, k._desired[1], data); p += k._desired[1]; }
        }
        return;
      }
      case "rage__fwuiGrid": {
        const sp = el.specialized || {};
        const cols = tracks(sp.columns, w, kids(el), "column"), rows = tracks(sp.rows, h, kids(el), "row");
        const off = t => t.reduce((acc, v) => (acc.push(acc[acc.length - 1] + v), acc), [0]);
        const cx = off(cols), cy = off(rows);
        for (const k of kids(el)) {
          const g = k.grid || {};
          const c = Math.min(g.column || 0, cols.length - 1), r = Math.min(g.row || 0, rows.length - 1);
          const c2 = Math.min(c + (g.columnSpan || 1), cols.length), r2 = Math.min(r + (g.rowSpan || 1), rows.length);
          arrange(k, x + cx[c], y + cy[r], cx[c2] - cx[c], cy[r2] - cy[r], data);
        }
        return;
      }
      case "rage__fwuiViewbox": {
        const [cw, ch] = el._child || [0, 0];
        if (!cw || !ch) return;
        const s = Math.min(w / cw, h / ch);
        el._viewbox = { s, ox: x + (w - cw * s) / 2, oy: y + (h - ch * s) / 2 };
        for (const k of kids(el)) arrange(k, 0, 0, cw, ch, data);   // children in unscaled space
        return;
      }
      case "uiSafezone": {
        // SafeframeConfig: "default" profile 0.9 (FILE). Which profile a uiSafezone uses is not known.
        standIn("uiSafezone profile", "the default safe frame (0.9) is used for every safe zone");
        const ix = w * 0.05, iy = h * 0.05;
        for (const k of kids(el)) arrange(k, x + ix, y + iy, w - 2 * ix, h - 2 * iy, data);
        return;
      }
      default:
        for (const k of kids(el)) arrange(k, x, y, w, h, data);
    }
  }

  // ---- drawing ----
  function svg(tag, attrs, parent) {
    const e = document.createElementNS(NS, tag);
    for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, v);
    if (parent) parent.appendChild(e);
    return e;
  }
  let gradientCount = 0;
  function fillFor(style, defs, rect) {
    if (!style) return null;
    if (style.gradient) {
      const id = "g" + (++gradientCount), a = (style.gradient.angle || 0) * Math.PI / 180;
      // Angle in degrees. -90 runs left to right: DIVIDER_LIGHT_GRADIENT_FADE_LEFT and _FADE_RIGHT
      // both use -90 and are transparent at stop 0 and stop 1 respectively. Other angles follow the
      // same rotation (hypothesis): direction (-sin a, cos a), so 0 runs top to bottom.
      const dx = -Math.sin(a), dy = Math.cos(a);
      if (style.gradient.angle !== -90) standIn(`gradient angle ${style.gradient.angle}`, "only -90 (left to right) is confirmed");
      const g = svg("linearGradient", { id, x1: 0.5 - dx / 2, y1: 0.5 - dy / 2, x2: 0.5 + dx / 2, y2: 0.5 + dy / 2 }, defs);
      for (const st of style.gradient.stops) {
        const c = colour(st.color);
        svg("stop", { offset: st.pos, "stop-color": `rgb(${c[0]},${c[1]},${c[2]})`, "stop-opacity": c[3] * (st.opacity ?? 100) / 100 }, g);
      }
      return `url(#${id})`;
    }
    if (style.color) return css(colour(style.color.name), (style.color.opacity ?? 100) / 100);
    return null;
  }

  function draw(el, parent, defs, data, debug) {
    let g = parent;
    if (el._viewbox) {
      const v = el._viewbox;
      g = svg("g", { transform: `translate(${v.ox} ${v.oy}) scale(${v.s})` }, parent);
    }
    const [x, y, w, h] = el._rect || [0, 0, 0, 0];
    const alpha = el.attrs && el.attrs.Alpha !== undefined ? el.attrs.Alpha : 1;
    const style = data.styles[el.style];
    if (el.type === "UIRectangle" || (el.type === "UIImage" && style && !style.gradient && !style.color)) {
      if (el.type === "UIImage") standIn(`image ${el.style || el.texture || el.tiledTextureId}`, "picture not resolved to a texture yet; not drawn");
      const f = el.type === "UIRectangle" ? (el.color ? css(colour(el.color)) : fillFor(style, defs)) : null;
      if (f) svg("rect", { x, y, width: w, height: h, fill: f }, g);
    } else if (el.type === "UIText" && el._text) {
      const t = el._text, c = t.color ? colour(t.color.name) : [255, 255, 255, 1];
      const fill = css(c, (t.color ? (t.color.opacity ?? 100) / 100 : 1));
      const valign = el.vAlign || "TOP";
      const top = y + (valign === "CENTER" ? (h - t.height) / 2 : valign === "BOTTOM" ? h - t.height : 0);
      const halign = el.hAlign || "LEFT";
      t.lines.forEach((line, i) => {
        const base = top + i * t.m.line + t.m.ascent;
        const lineW = line.length ? line[line.length - 1].x + line[line.length - 1].w : 0;
        const dx = halign === "CENTER" ? (w - lineW) / 2 : halign === "RIGHT" ? w - lineW : 0;
        for (const r0 of line) {
          const r = { ...r0, x: r0.x + dx };
          if (r.icon !== undefined) {
            const cy = base - t.m.ascent * 0.35;
            if (r.icon && window.PROMPT_ASSETS.icons[r.icon]) {
              const s = t.iconSize / window.PROMPT_ASSETS.icon_size;
              for (const p of window.PROMPT_ASSETS.icons[r.icon])
                svg("path", { d: p.d, fill: `rgb(${p.rgba.slice(0, 3)})`, "fill-rule": "evenodd", transform: `translate(${x + r.x} ${cy - t.iconSize / 2}) scale(${s})` }, g);
            } else svg("circle", { cx: x + r.x + t.iconSize / 2, cy, r: t.iconSize * 0.42, fill: "none", stroke: fill, "stroke-width": t.iconSize * 0.08 }, g);
            continue;
          }
          let gx = x + r.x;
          for (const ch of r.text) {
            const gl = t.font.glyphs[ch.codePointAt(0)];
            if (gl && gl.d) svg("path", { d: gl.d, fill, "fill-rule": "evenodd", transform: `translate(${gx} ${base}) scale(${t.m.scale})` }, g);
            gx += ((gl || {}).a || 0) * t.m.scale;
          }
        }
      });
    }
    if (debug && el._rect) {
      svg("rect", { x, y, width: w, height: h, fill: "none", stroke: "#3cf", "stroke-width": 2, "stroke-dasharray": "8 6" }, g);
      if (el.name) svg("text", { x: x + 6, y: y + 26, fill: "#3cf", "font-size": 24, "font-family": "monospace" }, g).textContent = el.name;
    }
    for (const k of kids(el)) draw(k, g, defs, data, debug);
    if (alpha === 0) standIn(`${el.name || el.type} Alpha 0`, "starts invisible in the file (faded in by an animation); drawn visible");
  }

  // Hotkey hints: the screen lists them; how the game draws the hint row is not in the
  // screen files. Drawn like the account picker row (bottom right, label then button).
  function hotkeyRow(screen, data) {
    const shown = (screen.hotkeys || []).filter(k => k.hint && k.enabled && k.hintVisible);
    if (shown.length) standIn("hotkey hint row", "placed like the account picker prompt row, in the order the screen lists the hotkeys");
    return shown.map(k => ({ label: data.texts[k.hint] || k.hint, icon: MESSAGE_ICONS[k.message] }));
  }

  window.UILayout = {
    standIns: STAND_INS,
    render(svgRoot, name, data, debug) {
      const screen = data.screens[name];
      if (!screen) throw new Error(`screen ${name} not in ui_screens.js`);
      const ctx = { styles: data.styles, texts: screen.texts || {} };
      svgRoot.replaceChildren();
      svgRoot.setAttribute("viewBox", `0 0 ${W} ${H}`);
      const defs = svg("defs", {}, svgRoot);
      svg("rect", { x: 0, y: 0, width: W, height: H, fill: css(BACKGROUND) }, svgRoot);
      measure(screen, W, H, ctx);
      arrange(screen, 0, 0, W, H, ctx);
      draw(screen, svgRoot, defs, ctx, debug);
      return { hotkeys: hotkeyRow(screen, ctx), source: screen.source };
    },
  };
})();
