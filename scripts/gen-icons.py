#!/usr/bin/env python3
"""从 build/*.svg 生成 Arpeggio 的全部图标产物。

这是本项目唯一的图标生成入口（替代历史上散落在上游仓库里、已经失散的
gen_appicon.py / gen_tray_icon.py / gen_tray_icon_gray.py）。

依赖：
  - Inkscape 1.x 可执行文件（默认 C:/Program Files/Inkscape/bin/inkscape.com，
    可用环境变量 INKSCAPE 覆盖），仅用于 SVG → PNG 渲染；
  - Pillow（拼装 / 校验位图，写 .ico 时自绘 ICO 容器）。

产物：
  build/appicon.png                    1024  Wails 应用图标源
  build/appicon.src.png                 512  源图（macOS 彩色图标从此缩放）
  build/windows/icon.ico           16..256  Windows exe 图标
  frontend/public/appicon.png           512  关于页用的图标
  assets/images/icon.png                512  README 用的图标
  internal/tray/icons/tray.png          512  Windows 托盘（彩色）
  internal/tray/icons/tray.ico     16..256  Windows 托盘（彩色，多尺寸）
  internal/tray/icons/tray-color.png     44  macOS 菜单栏（彩色）
  internal/tray/icons/tray-gray.png      44  macOS 菜单栏（灰色）
  internal/tray/icons/tray-gray.ico 16..256 Windows 托盘（灰色）
  internal/tray/icons/tray-template.png  44  macOS 菜单栏模板图（黑色剪影）

尺寸策略：≤32px 用 build/arpeggio-mark-small.svg（两枚音符、笔画加粗），
更大尺寸用 build/arpeggio-logo.svg（三枚音符），避免小像素下糊成一团。

用法：
  python scripts/gen-icons.py            # 生成全部
  python scripts/gen-icons.py --check    # 只校验产物是否存在且尺寸正确
"""
from __future__ import annotations

import argparse
import os
import shutil
import struct
import subprocess
import sys
import tempfile
from io import BytesIO
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
LOGO_SVG = ROOT / "build" / "arpeggio-logo.svg"
MARK_SVG = ROOT / "build" / "arpeggio-mark.svg"
SMALL_SVG = ROOT / "build" / "arpeggio-mark-small.svg"
ICO_DIR = ROOT / "internal" / "tray" / "icons"

DEFAULT_INKSCAPE = r"C:\Program Files\Inkscape\bin\inkscape.com"
ICO_SIZES = (16, 32, 48, 64, 128, 256)
SMALL_VARIANT_MAX = 32
GRAY = "#8C8C8C"
BLACK = "#000000"


def inkscape() -> str:
    exe = os.environ.get("INKSCAPE", DEFAULT_INKSCAPE)
    if not Path(exe).exists():
        exe = shutil.which("inkscape") or shutil.which("inkscape.com") or ""
    if not exe:
        sys.exit("找不到 Inkscape，可设置环境变量 INKSCAPE 指向可执行文件")
    return exe


def render(svg: Path, size: int, out: Path, color: str | None = None) -> None:
    """把 SVG 渲染成 size×size 的 PNG；color 用于替换 SVG 里的 currentColor。"""
    out.parent.mkdir(parents=True, exist_ok=True)
    src = svg
    tmp: Path | None = None
    if color:
        text = svg.read_text(encoding="utf-8").replace("currentColor", color)
        fd, name = tempfile.mkstemp(suffix=".svg")
        os.close(fd)
        tmp = Path(name)
        tmp.write_text(text, encoding="utf-8")
        src = tmp
    try:
        subprocess.run(
            [
                inkscape(),
                "--export-type=png",
                f"--export-filename={out}",
                f"--export-width={size}",
                f"--export-height={size}",
                str(src),
            ],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
    finally:
        if tmp:
            # Inkscape 通过 inkscape.com 包装器启动时偶尔还会短暂占用临时文件句柄，
            # 删不掉不是错误。
            try:
                tmp.unlink(missing_ok=True)
            except OSError:
                pass


def build_ico(frames: list[tuple[int, Path]], out: Path) -> None:
    """按 ICO 规范手写多尺寸图标（Vista+ 支持 PNG 压缩帧）。

    不用 Pillow 的 ICO 写入是因为它只接受"单张图 + sizes 列表"，
    无法给 16/32px 指定简化版母版、给 48px 以上指定完整版母版。
    """
    entries = b""
    payload = b""
    offset = 6 + 16 * len(frames)
    for size, png in frames:
        data = png.read_bytes()
        dim = 0 if size >= 256 else size  # 0 表示 256
        entries += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
        payload += data
    header = struct.pack("<HHH", 0, 1, len(frames))
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_bytes(header + entries + payload)


def make_ico(out: Path, tmpdir: Path, svg_for_size, color: str | None = None) -> Path:
    """按 ICO_SIZES 逐档原生渲染（不靠放大），再打包。"""
    frames = []
    for size in ICO_SIZES:
        png = tmpdir / f"{out.stem}-{size}-{color or 'color'}.png".replace("#", "")
        render(svg_for_size(size), size, png, color)
        frames.append((size, png))
    build_ico(frames, out)
    return out


def logo_for(size: int) -> Path:
    return SMALL_SVG if size <= SMALL_VARIANT_MAX else LOGO_SVG


def generate() -> list[Path]:
    written: list[Path] = []

    def put(svg: Path, size: int, out: Path, color: str | None = None) -> None:
        render(svg, size, out, color)
        written.append(out)

    # 应用图标
    put(LOGO_SVG, 1024, ROOT / "build" / "appicon.png")
    put(LOGO_SVG, 512, ROOT / "build" / "appicon.src.png")
    put(LOGO_SVG, 512, ROOT / "frontend" / "public" / "appicon.png")
    put(LOGO_SVG, 512, ROOT / "assets" / "images" / "icon.png")
    put(LOGO_SVG, 512, ICO_DIR / "tray.png")
    # macOS 菜单栏：彩色 22pt@2x / 灰色 / 模板（黑色剪影，系统自动反色）
    put(LOGO_SVG, 44, ICO_DIR / "tray-color.png")
    put(MARK_SVG, 44, ICO_DIR / "tray-gray.png", GRAY)
    put(MARK_SVG, 44, ICO_DIR / "tray-template.png", BLACK)

    tmpdir = Path(tempfile.mkdtemp(prefix="arpeggio-ico-"))
    try:
        written.append(make_ico(ROOT / "build" / "windows" / "icon.ico", tmpdir, logo_for))
        written.append(make_ico(ICO_DIR / "tray.ico", tmpdir, logo_for))
        written.append(make_ico(ICO_DIR / "tray-gray.ico", tmpdir, lambda _s: MARK_SVG, GRAY))
    finally:
        shutil.rmtree(tmpdir, ignore_errors=True)
    return written


def check() -> int:
    expect = [
        (ROOT / "build" / "appicon.png", 1024),
        (ROOT / "build" / "appicon.src.png", 512),
        (ROOT / "frontend" / "public" / "appicon.png", 512),
        (ROOT / "assets" / "images" / "icon.png", 512),
        (ICO_DIR / "tray.png", 512),
        (ICO_DIR / "tray-color.png", 44),
        (ICO_DIR / "tray-gray.png", 44),
        (ICO_DIR / "tray-template.png", 44),
    ]
    ok = True
    for path, size in expect:
        if not path.exists():
            print(f"MISSING {path.relative_to(ROOT)}")
            ok = False
            continue
        got = Image.open(path).size
        if got != (size, size):
            print(f"BAD SIZE {path.relative_to(ROOT)}: {got} != {(size, size)}")
            ok = False
    for path in (ROOT / "build" / "windows" / "icon.ico", ICO_DIR / "tray.ico", ICO_DIR / "tray-gray.ico"):
        if not path.exists():
            print(f"MISSING {path.relative_to(ROOT)}")
            ok = False
            continue
        got = sorted(Image.open(path).info.get("sizes", []))
        if got != [(s, s) for s in ICO_SIZES]:
            print(f"BAD FRAMES {path.relative_to(ROOT)}: {got}")
            ok = False
    return 0 if ok else 1


def main() -> None:
    ap = argparse.ArgumentParser(description="生成 Arpeggio 的全部图标资源")
    ap.add_argument("--check", action="store_true", help="只校验产物是否存在且尺寸正确")
    args = ap.parse_args()
    if args.check:
        sys.exit(check())
    for path in generate():
        print(f"wrote {path.relative_to(ROOT)}  ({path.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
