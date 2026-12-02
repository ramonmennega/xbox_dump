"""Converts Bink 2 videos (.bk2) to MP4 with the RAD Video Tools on this PC.

Nothing open decodes Bink 2 (FFmpeg reports "Bink 2 video is not implemented";
NihAV stops at revision k, these files are revision n), so the conversion is
done by RAD's own converter, called on its command line:

    radvideo64.exe BinkConv <input.bk2> <output.mp4>

RAD Video Tools are not part of this project and are not redistributed; install
them from https://www.radgametools.com/bnkdown.htm. The tool is found through
the RADVIDEO_EXE environment variable, PATH, or the usual install folders.

  python tools/convert_bink.py                       intro movie 177 for menu_rebuild
  python tools/convert_bink.py <file.bk2> [...]      MP4 next to each input
  python tools/convert_bink.py --out <dir> <file.bk2> [...]
  add --force to convert again when the MP4 already exists
"""
import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_INPUT = ROOT / "movies_out" / "menu" / "menu_intro_movie_177.bk2"


def find_radvideo():
    candidates = [os.environ.get("RADVIDEO_EXE"), shutil.which("radvideo64")]
    for base in (os.environ.get("ProgramFiles(x86)"), os.environ.get("ProgramFiles"), "C:\\"):
        if base:
            candidates.append(os.path.join(base, "RADVideo", "radvideo64.exe"))
    for path in candidates:
        if path and os.path.isfile(path):
            return path
    return None


def main():
    args = sys.argv[1:]
    force = "--force" in args
    args = [a for a in args if a != "--force"]
    out_dir = None
    if "--out" in args:
        i = args.index("--out")
        out_dir = Path(args[i + 1])
        del args[i:i + 2]
        out_dir.mkdir(parents=True, exist_ok=True)
    inputs = [Path(a) for a in args] or [DEFAULT_INPUT]

    exe = find_radvideo()
    if exe is None:
        sys.exit("RAD Video Tools not found. Install them, or set RADVIDEO_EXE to the full path of radvideo64.exe.")
    print("using", exe)

    failed = 0
    for src in inputs:
        if not src.is_file():
            print(f"missing: {src}")
            failed += 1
            continue
        dst = (out_dir / src.name if out_dir else src).with_suffix(".mp4")
        if dst.exists() and dst.stat().st_size > 0 and not force:
            print(f"exists, skipped (use --force): {dst}")
            continue
        print(f"converting {src} -> {dst}")
        run = subprocess.run([exe, "BinkConv", str(src), str(dst)])
        if run.returncode != 0 or not dst.exists() or dst.stat().st_size == 0:
            print(f"  failed (exit code {run.returncode})")
            failed += 1
        else:
            print(f"  ok, {dst.stat().st_size:,} bytes")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
