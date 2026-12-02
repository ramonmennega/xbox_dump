"""Exports UI screens from the decoded RBF0 dumps as data for menu_rebuild/ui_layout.js.

  python tools/ui_export.py SCRN_FinalizeOptions [more screen names ...]
  a name may carry the archive offset of one copy: SCRN_SDR@0011D5E000

Writes menu_rebuild/ui_screens.js (extracted game data, not in git) with, per screen,
the element tree (types, layout parameters, styles, texts) and the styles it uses.

Read from the files:
  - element trees and layout:    rpf_out/data_ui/*_UIScreen_<name>.txt (tools/rbf.py dumps)
  - texts:                       rpf_out/data_text/ui_labels.csv (tools/text_tables.py)
  - styles:                      rpf_out/data_styles/stylesheet_001C33F000.txt (tools/pso.py dump)

Style fields whose meaning is known only as a hypothesis are named in STYLE_FIELDS;
everything else in a style is kept raw under "unknown".
"""
import csv
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
UI = ROOT / "rpf_out" / "data_ui"
STYLES = ROOT / "rpf_out" / "data_styles" / "stylesheet_001C33F000.txt"
LABELS = ROOT / "rpf_out" / "data_text" / "ui_labels.csv"
OUT = ROOT / "menu_rebuild" / "ui_screens.js"

LINE = re.compile(r'^( *)(\S+)((?: [A-Za-z_]\w*="[^"]*")*)(?: = (.*))?$')
ATTR = re.compile(r' ([A-Za-z_]\w*)="([^"]*)"')


class Node:
    def __init__(self, name, attrs, value):
        self.name, self.attrs, self.value, self.kids = name, attrs, value, []

    def kid(self, name):
        return next((k for k in self.kids if k.name == name), None)


def parse_dump(path):
    root, stack = None, []
    for line in path.read_text(encoding="latin1").splitlines():
        m = LINE.match(line)
        if not m:
            raise ValueError(f"{path.name}: cannot read line {line!r}")
        depth = len(m.group(1)) // 2
        node = Node(m.group(2), dict(ATTR.findall(m.group(3) or "")), m.group(4))
        if depth == 0:
            root, stack = node, [node]
            continue
        stack = stack[:depth]
        stack[-1].kids.append(node)
        stack.append(node)
    return root


def num(v):
    try:
        return float(v)
    except (TypeError, ValueError):
        return v


def layout_params(node):
    """LayoutParams attributes (sizes, margins) and enums (content modes, alignment)."""
    lp = node.kid("LayoutParams")
    if lp is None:
        return {}
    out = {k: num(v) for k, v in lp.attrs.items()}
    for k in lp.kids:
        out[k.name] = k.value
    return out


def specialized(node):
    sp = node.kid("SpecializedLayoutParams")
    if sp is None:
        return None
    out = {"type": sp.attrs.get("type")}
    for k in sp.kids:
        if k.name in ("rows", "columns"):
            defs = []
            for item in k.kids:
                d = {a: num(v) for a, v in item.attrs.items()}
                for f in item.kids:
                    d[f.name] = f.value
                defs.append(d)
            out[k.name] = defs
        else:
            out[k.name] = num(k.value)
    return out


def element(node, labels, used_styles, used_texts):
    """One element (an Item with a type) as a plain dict, children included."""
    el = {"type": node.attrs.get("type", node.name)}
    for k, v in node.attrs.items():
        if k != "type":
            el.setdefault("attrs", {})[k] = num(v)
    lp = layout_params(node)
    if lp:
        el["layout"] = lp
    sp = specialized(node)
    if sp:
        el["specialized"] = sp
    dep = node.kid("DependencyLayoutParams")
    if dep is not None:
        el["grid"] = {k: num(v) for k, v in dep.attrs.items() if k != "type"}
    for field in ("Name", "Style", "Text", "Color", "HAlign", "VAlign", "ParagraphStyle", "TiledTextureId",
                  "Texture", "TextureDictionary", "CaseConversionType", "TruncationType", "RawText"):
        k = node.kid(field)
        if k is not None and k.value is not None:
            el[field[0].lower() + field[1:]] = k.value
    if "style" in el:
        used_styles.add(el["style"])
    if "text" in el:
        used_texts[el["text"]] = labels.get(el["text"])
    bindings = node.kid("BindingSet")
    if bindings is not None and bindings.kid("LinkRequests") is not None:
        el["bindings"] = [b for b in (binding(i, labels, used_styles, used_texts) for i in bindings.kid("LinkRequests").kids) if b]
    kids = node.kid("Children")
    if kids is not None:
        el["children"] = [element(k, labels, used_styles, used_texts) for k in kids.kids if "type" in k.attrs]
    return el


CONVERTER_VALUES = set()   # converter outputs: style names, colour names or text labels


def binding(item, labels, used_styles, used_texts):
    """One LinkRequest: target member, source path (absolute or local) and converter."""
    member, setup = item.kid("MemberPath"), item.kid("BindingSetup")
    if member is None or setup is None or member.kid("Path") is None or setup.kid("Path") is None:
        return None
    b = {"member": member.kid("Path").value, "path": setup.kid("Path").value,
         "absolute": (setup.kid("PathType").value if setup.kid("PathType") else "") == "PATH_ABSOLUTE"}
    conv = item.kid("Converter")
    if conv is not None:
        c = {"type": conv.attrs.get("type")}
        c.update({k: num(v) for k, v in conv.attrs.items() if k != "type"})
        for k in conv.kids:
            if k.name == "Dictionary":
                c["dict"] = {i.attrs.get("key"): i.value for i in k.kids}
            elif k.name == "TargetValue":
                c["target"] = num(k.attrs.get("value", k.kid("value").value if k.kid("value") else None))
            elif k.value is not None:
                c[k.name] = num(k.value)
        for v in [c.get("OnTrue"), c.get("OnFalse"), c.get("Default")] + list(c.get("dict", {}).values()):
            if isinstance(v, str):
                CONVERTER_VALUES.add(v)
                if v in labels:
                    used_texts[v] = labels[v]
        b["converter"] = c
    return b


def walk(node):
    yield node
    for k in node.kids:
        yield from walk(k)


def screen_hotkeys(root, labels, used_texts):
    keys = []
    behaviors = root.kid("BehaviorSet")
    for b in (behaviors.kid("Behaviors").kids if behaviors is not None and behaviors.kid("Behaviors") else []):
        if b.attrs.get("type") != "uiScreenHotkeyBehavior":
            continue
        hint = b.kid("HintText")
        entry = {"name": (b.kid("Name").value if b.kid("Name") else None),
                 "message": (b.kid("Message").value if b.kid("Message") else None),
                 "hint": hint.value if hint is not None else None,
                 "enabled": b.attrs.get("Enabled", "true") != "false",
                 "hintVisible": b.attrs.get("HintVisible", "true") != "false"}
        if entry["hint"]:
            used_texts[entry["hint"]] = labels.get(entry["hint"])
        keys.append(entry)
    return keys


# Style sheet ---------------------------------------------------------------

STYLE_FIELDS = {
    "#4F77C288": "font",        # font alias, e.g. $font16 (confirmed: names hash to these)
    "#2A3F3AFD": "size",        # strong candidate: line height in the 2160-line design space
}
STYLE_START = re.compile(r"^( *)#9D86E860 = (\S+)$")
FIELD = re.compile(r"^ *(#[0-9A-F]{8}|\w+) = (.*)$")


def read_styles(wanted):
    """{style name: {font, size, color, gradient, unknown, variants}} for the wanted names."""
    lines = STYLES.read_text(encoding="latin1").splitlines()
    styles, i = {}, 0
    while i < len(lines):
        m = STYLE_START.match(lines[i])
        if not m:
            i += 1
            continue
        name, j = m.group(2), i + 1
        while j < len(lines) and not STYLE_START.match(lines[j]) and not lines[j].lstrip().startswith("- #EBBC845F"):
            j += 1
        if name in wanted:
            styles[name] = read_style(lines[i + 1:j])
        i = j
    return styles


# Layout block of a style ("params: #6FEC1103"): field names are stored as hashes. Mapping worked
# out from values (readme1.md, 2 December): same fields and order as LayoutParams in the screens.
LAYOUT_FIELDS = {"#5137B1BD": "leftMargin", "#21BB0C13": "topMargin", "#1B59899C": "rightMargin",
                 "#D3BCA472": "bottomMargin", "#DACCF529": "maxWidth", "#11510DCB": "maxHeight",
                 "width": "width", "height": "height", "#756E09E3": "minWidth", "#7C4AC5F2": "minHeight"}
CONTENT_MODES = {"0": "CONTENT_MODE_RAW", "1": "CONTENT_MODE_AUTO"}            # 2 = not set
HALIGN = {"0": "HALIGN_LEFT", "1": "HALIGN_CENTER", "2": "HALIGN_RIGHT", "3": "HALIGN_STRETCH"}  # 4 = not set
VALIGN = {"0": "VALIGN_TOP", "1": "VALIGN_CENTER", "2": "VALIGN_BOTTOM", "3": "VALIGN_STRETCH"}
LAYOUT_ENUMS = {"#9B74E628": ("widthContentMode", CONTENT_MODES), "#001098C1": ("heightContentMode", CONTENT_MODES),
                "#C59856D1": ("horizontalAlignment", HALIGN), "#F9B3E658": ("verticalAlignment", VALIGN)}
TRACK_TYPES = {"0": "SIZING_TYPE_AUTO", "1": "SIZING_TYPE_PIXEL", "2": None}   # None = proportional
UNSET = 3.4e38


def read_style(block):
    style = {"unknown": {}, "variants": 0}
    stops, stop, colour, angle, first_variant_done = [], None, None, None, False
    in_layout, tracks, track = False, None, None
    for line in block:
        stripped = line.strip()
        if stripped == "params: #6FEC1103":
            in_layout = True
            continue
        if stripped.startswith(("columns [", "rows [")) and not first_variant_done:
            tracks = style.setdefault("grid", {}).setdefault(stripped.split()[0], [])
            in_layout = False
            continue
        if tracks is not None and stripped.startswith("- #"):
            track = {}
            tracks.append(track)
            continue
        m = FIELD.match(line)
        if not m:
            continue
        key, value = m.group(1), m.group(2)
        if first_variant_done:
            if key == "#7C3938A2":
                style["variants"] += 1
            continue
        if track is not None and key in ("size", "#EBB52731", "#DF03D633", "type"):
            v = value.split(" ")[0]
            if key == "type":
                track["type"] = TRACK_TYPES.get(v)
            elif key == "size":
                track["size"] = num(v)
            elif key == "#EBB52731" and num(v):
                track["minSize"] = num(v)
            elif key == "#DF03D633" and num(v) < 32000:
                track["maxSize"] = num(v)
            continue
        if tracks is not None and track is not None and key not in ("size", "#EBB52731", "#DF03D633", "type"):
            tracks, track = None, None
        if in_layout:
            v = value.split(" ")[0]
            if key in LAYOUT_FIELDS:
                if abs(float(v)) < UNSET:
                    style.setdefault("layout", {})[LAYOUT_FIELDS[key]] = num(v)
                continue
            if key in LAYOUT_ENUMS:
                name, table = LAYOUT_ENUMS[key]
                if v in table:
                    style.setdefault("layout", {})[name] = table[v]
                continue
            in_layout = False
        if key == "#7C3938A2":          # closes one variant (state id); keep the first only
            style["variants"] += 1
            first_variant_done = True
            continue
        if first_variant_done:
            continue
        if key in STYLE_FIELDS:
            style.setdefault(STYLE_FIELDS[key], num(value))
        elif key == "#38A05778":        # gradient stop position
            stop = {"pos": num(value)}
            stops.append(stop)
        elif key == "#4E036667":        # colour reference (name, or hash when unnamed)
            if stop is not None and "color" not in stop:
                stop["color"] = value
            else:
                colour = {"name": value}
        elif key == "#BE14289F":        # opacity in percent (hypothesis) of the colour just named
            if stop is not None and "opacity" not in stop:
                stop["opacity"] = num(value)
            elif colour is not None:
                colour["opacity"] = num(value)
        elif key == "#8D559FAF":
            angle = num(value)
        elif key.startswith("#") and re.match(r"^-?[\d.]+(e[+-]?\d+)?$", value) and abs(float(value)) < 1e30:
            style["unknown"].setdefault(key, num(value))
    if colour:
        style["color"] = colour
    if stops:
        style["gradient"] = {"stops": stops, "angle": angle}
    return style


def main():
    names = sys.argv[1:] or ["SCRN_FinalizeOptions"]
    labels = {}
    with open(LABELS, newline="", encoding="utf-8") as f:
        for row in csv.DictReader(f):
            labels[row["label"]] = row["english"]
    screens, used_styles = {}, set()
    for name in names:
        name, _, offset = name.partition("@")
        matches = sorted(UI.glob(f"{offset or '*'}_UIScreen_{name}.txt"))
        if not matches:
            sys.exit(f"no dump for {name} in {UI}")
        if len(matches) > 1:
            print(f"{name}: {len(matches)} copies, using {matches[0].name}")
        root = parse_dump(matches[0])
        used_texts = {}
        tree = element(root, labels, used_styles, used_texts)
        tree["hotkeys"] = screen_hotkeys(root, labels, used_texts)
        tree["source"] = matches[0].name
        tree["texts"] = used_texts
        screens[name] = tree
        missing = [k for k, v in used_texts.items() if v is None]
        print(f"{name}: {sum(1 for _ in walk(root))} nodes, {len(used_texts)} texts"
              + (f", not in the text table: {missing}" if missing else ""))
    styles = read_styles(used_styles | CONVERTER_VALUES)
    for s in sorted(used_styles - set(styles)):
        print(f"style not found in the style sheet: {s}")
    OUT.write_text("// Written by tools/ui_export.py from the game files. Extracted data, not in git.\n"
                   "window.UI_DATA = " + json.dumps({"screens": screens, "styles": styles}, ensure_ascii=False) + ";\n",
                   encoding="utf-8")
    print(OUT, f"{len(screens)} screens, {len(styles)} styles")


if __name__ == "__main__":
    main()
