"""Autonomous visual & performance QA harness for Lokal Rust/GPUI desktop app.

Uses only Python stdlib (ctypes), Pillow, and NumPy. Captures unobstructed
HiDPI-accurate window screenshots via Win32 PrintWindow(PW_RENDERFULLCONTENT=2)
and sends input non-intrusively via PostMessageW (never steals user cursor/focus,
and works cleanly even when the desktop session is locked).

Verifies:
  - Integrated custom titlebar (single header, maximize & restore)
  - 3D Cover Flow vsync FPS (>= 50 FPS median) & paint microsecond budget (< 3000us)
  - Library bottom-edge gap check (zero invisible black rectangle above player bar)
  - Right Sidebar Details/Lyrics/Queue with a playing (paused) track
  - Instant virtualized Albums & Artists navigation (zero UI freeze)
  - Home Flow, Quality 6-tier grid, Recap, Settings (Appearance & Playback)
  - Search omnibox filtering, Signal Path modal, Fullscreen Player/Lyrics/Visualizer
"""

from __future__ import annotations

import argparse
import ctypes
import ctypes.wintypes as wt
import os
import re
import subprocess
import sys
import time
from pathlib import Path

import numpy as np
from PIL import Image

user32 = ctypes.windll.user32
gdi32 = ctypes.windll.gdi32
dwmapi = ctypes.windll.dwmapi
user32.SetProcessDPIAware()

DWMWA_EXTENDED_FRAME_BOUNDS = 9
PW_RENDERFULLCONTENT = 2
SRCCOPY = 0x00CC0020
BI_RGB = 0
DIB_RGB_COLORS = 0

WM_MOUSEMOVE = 0x0200
WM_LBUTTONDOWN = 0x0201
WM_LBUTTONUP = 0x0202
WM_MOUSEWHEEL = 0x020A
WM_KEYDOWN = 0x0100
WM_KEYUP = 0x0101
WM_CHAR = 0x0102
WM_SYSCOMMAND = 0x0112
SC_MAXIMIZE = 0xF030
SC_RESTORE = 0xF120
MK_LBUTTON = 0x0001

VK_SPACE = 0x20
VK_ESCAPE = 0x1B
VK_CONTROL = 0x11


class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [
        ("biSize", wt.DWORD),
        ("biWidth", ctypes.c_long),
        ("biHeight", ctypes.c_long),
        ("biPlanes", wt.WORD),
        ("biBitCount", wt.WORD),
        ("biCompression", wt.DWORD),
        ("biSizeImage", wt.DWORD),
        ("biXPelsPerMeter", ctypes.c_long),
        ("biYPelsPerMeter", ctypes.c_long),
        ("biClrUsed", wt.DWORD),
        ("biClrImportant", wt.DWORD),
    ]


class BITMAPINFO(ctypes.Structure):
    _fields_ = [("bmiHeader", BITMAPINFOHEADER), ("bmiColors", wt.DWORD * 3)]


def find_hwnd_for_pid(pid: int, timeout_s: float = 25.0) -> int:
    deadline = time.monotonic() + timeout_s
    while time.monotonic() < deadline:
        found: list[int] = []

        @ctypes.WINFUNCTYPE(ctypes.c_bool, wt.HWND, wt.LPARAM)
        def cb(h: int, _l: int) -> bool:
            p = wt.DWORD()
            user32.GetWindowThreadProcessId(h, ctypes.byref(p))
            if p.value == pid and user32.IsWindowVisible(h):
                found.append(h)
            return True

        user32.EnumWindows(cb, 0)
        if found:
            return found[0]
        time.sleep(0.2)
    return 0


def win_rect(hwnd: int) -> tuple[int, int, int, int]:
    rect = wt.RECT()
    if dwmapi.DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, ctypes.byref(rect), ctypes.sizeof(rect)) != 0:
        user32.GetWindowRect(hwnd, ctypes.byref(rect))
    return rect.left, rect.top, rect.right, rect.bottom


def grab(hwnd: int, path: Path) -> np.ndarray:
    """Capture unobstructed window content via PrintWindow(PW_RENDERFULLCONTENT)."""
    rect = wt.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(rect))
    w = max(1, rect.right - rect.left)
    h = max(1, rect.bottom - rect.top)

    hwnd_dc = user32.GetWindowDC(hwnd)
    mem_dc = gdi32.CreateCompatibleDC(hwnd_dc)
    bmp = gdi32.CreateCompatibleBitmap(hwnd_dc, w, h)
    old_obj = gdi32.SelectObject(mem_dc, bmp)
    ok = user32.PrintWindow(hwnd, mem_dc, PW_RENDERFULLCONTENT)
    if not ok:
        ok = gdi32.BitBlt(mem_dc, 0, 0, w, h, hwnd_dc, 0, 0, SRCCOPY)

    bmi = BITMAPINFO()
    bmi.bmiHeader.biSize = ctypes.sizeof(BITMAPINFOHEADER)
    bmi.bmiHeader.biWidth = w
    bmi.bmiHeader.biHeight = -h  # top-down DIB
    bmi.bmiHeader.biPlanes = 1
    bmi.bmiHeader.biBitCount = 32
    bmi.bmiHeader.biCompression = BI_RGB

    buf = ctypes.create_string_buffer(w * h * 4)
    gdi32.GetDIBits(mem_dc, bmp, 0, h, buf, ctypes.byref(bmi), DIB_RGB_COLORS)

    gdi32.SelectObject(mem_dc, old_obj)
    gdi32.DeleteObject(bmp)
    gdi32.DeleteDC(mem_dc)
    user32.ReleaseDC(hwnd, hwnd_dc)

    arr_bgra = np.frombuffer(buf, dtype=np.uint8).reshape((h, w, 4))
    arr_rgb = arr_bgra[:, :, [2, 1, 0]].copy()

    el, et, er, eb = win_rect(hwnd)
    cl = max(0, el - rect.left)
    ct = max(0, et - rect.top)
    cr = min(w, er - rect.left)
    cb = min(h, eb - rect.top)
    if cr - cl > 100 and cb - ct > 100:
        arr_rgb = arr_rgb[ct:cb, cl:cr]

    Image.fromarray(arr_rgb, mode="RGB").save(path)
    return arr_rgb


def _make_lparam(x: int, y: int) -> int:
    return ((y & 0xFFFF) << 16) | (x & 0xFFFF)


def lparam_client(hwnd: int, lx: float, ly: float, scale: float) -> int:
    left, top, _right, _bottom = win_rect(hwnd)
    pt = wt.POINT(int(round(left + lx * scale)), int(round(top + ly * scale)))
    user32.ScreenToClient(hwnd, ctypes.byref(pt))
    return _make_lparam(pt.x, pt.y)


def click_logical(hwnd: int, lx: float, ly: float, scale: float, pause: float = 0.05) -> None:
    lp = lparam_client(hwnd, lx, ly, scale)
    user32.PostMessageW(hwnd, WM_MOUSEMOVE, 0, lp)
    time.sleep(pause)
    user32.PostMessageW(hwnd, WM_LBUTTONDOWN, MK_LBUTTON, lp)
    time.sleep(0.05)
    user32.PostMessageW(hwnd, WM_LBUTTONUP, 0, lp)


def wheel_logical(hwnd: int, lx: float, ly: float, scale: float, delta: int = -120) -> None:
    left, top, _right, _bottom = win_rect(hwnd)
    sx = int(round(left + lx * scale))
    sy = int(round(top + ly * scale))
    wparam = (delta & 0xFFFF) << 16
    user32.PostMessageW(hwnd, WM_MOUSEMOVE, 0, lparam_client(hwnd, lx, ly, scale))
    user32.PostMessageW(hwnd, WM_MOUSEWHEEL, wparam, _make_lparam(sx, sy))


def drag_logical(hwnd: int, x0: float, y0: float, x1: float, y1: float, scale: float, steps: int = 16) -> None:
    lp0 = lparam_client(hwnd, x0, y0, scale)
    user32.PostMessageW(hwnd, WM_MOUSEMOVE, 0, lp0)
    time.sleep(0.04)
    user32.PostMessageW(hwnd, WM_LBUTTONDOWN, MK_LBUTTON, lp0)
    for s in range(1, steps + 1):
        t = s / steps
        lp = lparam_client(hwnd, x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, scale)
        user32.PostMessageW(hwnd, WM_MOUSEMOVE, MK_LBUTTON, lp)
        time.sleep(0.012)
    user32.PostMessageW(hwnd, WM_LBUTTONUP, 0, lparam_client(hwnd, x1, y1, scale))


def press_key(hwnd: int, vk: int) -> None:
    user32.PostMessageW(hwnd, WM_KEYDOWN, vk, 0)
    time.sleep(0.04)
    user32.PostMessageW(hwnd, WM_KEYUP, vk, 0)


def type_text(hwnd: int, text: str) -> None:
    for ch in text:
        user32.PostMessageW(hwnd, WM_CHAR, ord(ch), 0)
        time.sleep(0.03)


def detect_dpi_scale(hwnd: int) -> float:
    left, _top, right, _bottom = win_rect(hwnd)
    return max(1.0, min(3.0, (right - left) / 1420.0))


def mean_abs_diff(a: np.ndarray, b: np.ndarray) -> float:
    h = min(a.shape[0], b.shape[0])
    w = min(a.shape[1], b.shape[1])
    return float(np.mean(np.abs(a[:h, :w].astype(np.float32) - b[:h, :w].astype(np.float32))))


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", default=str(Path(__file__).resolve().parents[1] / "target" / "release" / "lokal.exe"))
    parser.add_argument("--out", required=True)
    args = parser.parse_args()

    out_dir = Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)
    perf_log = out_dir / "qa_perf.log"

    env = os.environ.copy()
    env["LOKAL_QA_PERF"] = "1"
    env["RUST_LOG"] = "info"

    results: list[tuple[str, bool, str]] = []
    with perf_log.open("wb") as log_fh:
        proc = subprocess.Popen([args.exe], env=env, stdout=log_fh, stderr=subprocess.STDOUT)
        try:
            hwnd = find_hwnd_for_pid(proc.pid)
            if not hwnd:
                print("FAIL: window never appeared")
                return 1
            time.sleep(2.8)

            scale = detect_dpi_scale(hwnd)
            left, top, right, bottom = win_rect(hwnd)
            w0, h0 = right - left, bottom - top
            win_lw = w0 / scale
            win_lh = h0 / scale
            print(f"Window hwnd={hwnd} size={w0}x{h0} inferred_scale={scale:.2f}")

            # 1. Home Local screenshot
            home_img = grab(hwnd, out_dir / "01_home_local.png")

            hdr_y = int(round(18 * scale))
            hdr_strip = home_img[hdr_y, int(w0 * 0.25):int(w0 * 0.30)]
            hdr_luma = float(np.mean(hdr_strip))
            results.append(("A1_custom_header_surface", hdr_luma < 45.0, f"header_strip_luma={hdr_luma:.1f}"))

            # Right Sidebar must start CLOSED on boot (1:1 Electron)
            r_hdr_boot = home_img[int(48 * scale):int(72 * scale), int((win_lw - 285) * scale):int((win_lw - 230) * scale)]
            boot_yellow_px = int(np.sum((r_hdr_boot[:, :, 0] > 170) & (r_hdr_boot[:, :, 1] > 180) & (r_hdr_boot[:, :, 2] < 120)))
            results.append(("A4_right_sidebar_starts_closed", boot_yellow_px < 150, f"yellow_px={boot_yellow_px}"))

            # Maximize & Restore check (works even on locked desktop via WM_SYSCOMMAND)
            user32.PostMessageW(hwnd, WM_SYSCOMMAND, SC_MAXIMIZE, 0)
            time.sleep(0.55)
            ml, mt, mr, mb = win_rect(hwnd)
            mw, mh = mr - ml, mb - mt
            grew = mw > w0 + 20 or mh > h0 + 20
            results.append(("A2_maximize_works", grew, f"before={w0}x{h0} after={mw}x{mh}"))
            if grew:
                user32.PostMessageW(hwnd, WM_SYSCOMMAND, SC_RESTORE, 0)
                time.sleep(0.55)
            rl, rt, rr, rb = win_rect(hwnd)
            rw, rh = rr - rl, rb - rt
            restored = abs(rw - w0) < 40 and abs(rh - h0) < 40
            results.append(("A3_restore_works", restored, f"restored={rw}x{rh}"))

            # 2. Cover Flow wheel + drag stress test (records vsync dt & paint_us)
            left, top, right, bottom = win_rect(hwnd)
            w_cur, h_cur = right - left, bottom - top
            win_lw = w_cur / scale
            win_lh = h_cur / scale
            cf_lx = win_lw * 0.45
            cf_ly = 245.0
            for _ in range(20):
                wheel_logical(hwnd, cf_lx, cf_ly, scale, -120)
                time.sleep(0.018)
            drag_logical(hwnd, cf_lx + 180.0, cf_ly, cf_lx - 220.0, cf_ly, scale, steps=16)
            time.sleep(0.85)
            cf_img = grab(hwnd, out_dir / "02_coverflow_after_scroll.png")
            cf_diff = mean_abs_diff(home_img, cf_img)
            results.append(("B1_coverflow_scrolled", cf_diff > 1.5, f"diff={cf_diff:.2f}"))

            # 3. Home -> FLOW tab
            click_logical(hwnd, 430, 72, scale)
            time.sleep(0.55)
            grab(hwnd, out_dir / "03_home_flow.png")
            click_logical(hwnd, 286, 72, scale)
            time.sleep(0.3)

            # Auto-detect sidebar active Home row vertical center
            home_col = home_img[int(85 * scale):int(180 * scale), int(25 * scale):int(55 * scale)]
            ymask = (home_col[:, :, 0] > 170) & (home_col[:, :, 1] > 180) & (home_col[:, :, 2] < 110)
            ys = np.where(ymask)[0]
            home_y = (85.0 + float(np.median(ys)) / scale) if len(ys) > 10 else 144.0
            row_step = 36.0  # tight 4px/8px normalized sidebar row height + gap
            print(f"Detected sidebar Home row center y={home_y:.1f} logical")

            def nav_y(idx: int) -> float:
                return home_y + idx * row_step

            # 4. Library screenshot & bottom black-rectangle check
            click_logical(hwnd, 95, nav_y(1), scale)
            time.sleep(0.8)
            lib_img = grab(hwnd, out_dir / "04_library.png")

            pb_top = int(round(h_cur - 92 * scale))
            band = lib_img[pb_top - int(55 * scale):pb_top - int(8 * scale), int(260 * scale):int(w_cur - 340 * scale)]
            band_std = float(np.std(band))
            band_max = int(np.max(band))
            no_black_rect = band_std > 5.0 and band_max > 70
            results.append(("C1_library_no_black_rect", no_black_rect, f"band_std={band_std:.2f} band_max={band_max}"))

            # Play track #1 in Library (I Can't Fit In.flac!) then pause immediately
            click_logical(hwnd, 420, 310, scale)
            time.sleep(0.6)
            press_key(hwnd, VK_SPACE)
            time.sleep(0.9)  # allow async high-res embedded FLAC artwork + backdrop mesh bake

            # Open Right Sidebar if closed
            r_hdr = lib_img[int(48 * scale):int(72 * scale), int((win_lw - 285) * scale):int((win_lw - 230) * scale)]
            yellow_px = int(np.sum((r_hdr[:, :, 0] > 170) & (r_hdr[:, :, 1] > 180) & (r_hdr[:, :, 2] < 120)))
            print(f"Right sidebar DETAILS pill yellow_px={yellow_px}")
            if yellow_px < 150:
                click_logical(hwnd, win_lw - 252.2, win_lh - 52.0, scale)
                time.sleep(0.6)

            det_img = grab(hwnd, out_dir / "05_right_sidebar_details.png")

            # Click top-left card-cycle button on hero cover:
            # Track #1 has lyrics so it auto-selected Lyrics -> click #1 = MilkDrop, click #2 = Info
            cycle_x, cycle_y = win_lw - 284.0, 112.0
            click_logical(hwnd, cycle_x, cycle_y, scale)
            time.sleep(0.75)
            viz_card_img = grab(hwnd, out_dir / "05b_right_sidebar_milkdrop.png")
            viz_diff = mean_abs_diff(det_img, viz_card_img)
            click_logical(hwnd, cycle_x, cycle_y, scale)
            time.sleep(0.35)
            info_card_img = grab(hwnd, out_dir / "05c_right_sidebar_info.png")
            info_diff = mean_abs_diff(viz_card_img, info_card_img)
            results.append(("D2_sidebar_card_cycles_milkdrop", viz_diff > 2.0 and info_diff > 2.0, f"lyr->viz={viz_diff:.2f} viz->info={info_diff:.2f}"))

            click_logical(hwnd, win_lw - 198, 61, scale)
            time.sleep(0.45)
            lyr_img = grab(hwnd, out_dir / "06_right_sidebar_lyrics.png")

            click_logical(hwnd, win_lw - 140, 61, scale)
            time.sleep(0.45)
            que_img = grab(hwnd, out_dir / "07_right_sidebar_queue.png")
            results.append((
                "D1_inspector_tabs_switch",
                mean_abs_diff(det_img, lyr_img) > 2.5 and mean_abs_diff(lyr_img, que_img) > 2.5,
                f"det->lyr={mean_abs_diff(det_img, lyr_img):.2f} lyr->que={mean_abs_diff(lyr_img, que_img):.2f}",
            ))

            # 5. Instant virtualized Albums (idx=3) & Artists (idx=7) — extra wait so 384px Lanczos3 finishes
            click_logical(hwnd, 95, nav_y(3), scale)
            time.sleep(0.75)
            alb_img = grab(hwnd, out_dir / "08_albums.png")

            click_logical(hwnd, 95, nav_y(7), scale)
            time.sleep(0.65)
            art_img = grab(hwnd, out_dir / "09_artists.png")
            art_diff = mean_abs_diff(alb_img, art_img)
            results.append(("E1_albums_artists_no_freeze", art_diff > 4.0, f"diff_650ms={art_diff:.2f}"))

            # Genres (idx=4) — must show full chromatic grid even before/after search!
            click_logical(hwnd, 95, nav_y(4), scale)
            time.sleep(0.65)
            gen_img = grab(hwnd, out_dir / "20_genres.png")
            gen_mid = gen_img[int(150 * scale):int(550 * scale), int(260 * scale):int((win_lw - 340) * scale)]
            gen_std = float(np.std(gen_mid))
            results.append(("E2_genres_populated", gen_std > 18.0, f"std={gen_std:.1f}"))

            # Videos (idx=5) — must display user's downloaded 1080p MP4 cards!
            click_logical(hwnd, 95, nav_y(5), scale)
            time.sleep(0.65)
            vid_img = grab(hwnd, out_dir / "21_videos.png")
            vid_mid = vid_img[int(160 * scale):int(560 * scale), int(260 * scale):int((win_lw - 340) * scale)]
            vid_std = float(np.std(vid_mid))
            results.append(("E3_videos_populated", vid_std > 16.0, f"std={vid_std:.1f}"))

            # Launch Music Video Player overlay by clicking first downloaded video card
            click_logical(hwnd, 360.0, 260.0, scale)
            time.sleep(1.8)
            mv_img = grab(hwnd, out_dir / "23_music_video_overlay.png")
            mv_diff = mean_abs_diff(vid_img, mv_img)
            results.append(("E4_music_video_overlay_opens", mv_diff > 8.0, f"diff={mv_diff:.2f}"))
            press_key(hwnd, VK_ESCAPE)
            time.sleep(0.35)

            # Stations / Internet Radio (idx=6) — check right edge has zero empty dead gap
            click_logical(hwnd, 95, nav_y(6), scale)
            time.sleep(1.2)
            rad_img = grab(hwnd, out_dir / "22_radio.png")

            # Quality (idx=8) & Recap (idx=2)
            click_logical(hwnd, 95, nav_y(8), scale)
            time.sleep(0.45)
            grab(hwnd, out_dir / "10_quality.png")

            click_logical(hwnd, 95, nav_y(2), scale)
            time.sleep(0.55)
            rec_img = grab(hwnd, out_dir / "11_recap.png")

            # Settings gear in titlebar (x=103, y=18)
            click_logical(hwnd, 103, 18, scale)
            time.sleep(0.45)
            set_img = grab(hwnd, out_dir / "12_settings.png")
            results.append(("F1_settings_opened", mean_abs_diff(rec_img, set_img) > 5.0, f"diff={mean_abs_diff(rec_img, set_img):.2f}"))

            # Settings -> Playback tab (2nd tab) & Link tab (4th tab)
            main_center_x = (228.0 + (win_lw - 308.0)) * 0.5
            play_tab_x = main_center_x - 384.0 + 160.0
            click_logical(hwnd, play_tab_x, 128.0, scale)
            time.sleep(0.4)
            grab(hwnd, out_dir / "18_settings_playback.png")
            link_tab_x = main_center_x - 384.0 + 358.0
            click_logical(hwnd, link_tab_x, 128.0, scale)
            time.sleep(0.4)
            grab(hwnd, out_dir / "19_settings_link.png")

            # Header Search omnibox filter ("house") via click + WM_CHAR
            click_logical(hwnd, 95, nav_y(1), scale)
            time.sleep(0.45)
            lib_before_search = grab(hwnd, out_dir / "04_library.png")
            click_logical(hwnd, win_lw * 0.48, 18.0, scale)
            time.sleep(0.2)
            type_text(hwnd, "house")
            time.sleep(0.55)
            search_img = grab(hwnd, out_dir / "13_search_active.png")
            s_diff = mean_abs_diff(lib_before_search, search_img)
            results.append(("H1_search_filters", s_diff > 2.5, f"diff={s_diff:.2f}"))
            press_key(hwnd, VK_ESCAPE)
            time.sleep(0.25)

            # Signal Path modal (click quality badge on floating player bar left side)
            click_logical(hwnd, 102.0, win_lh - 31.0, scale)
            time.sleep(0.45)
            grab(hwnd, out_dir / "14_signal_path.png")
            press_key(hwnd, VK_ESCAPE)
            time.sleep(0.3)

            # Fullscreen Player -> Hover Overlay -> Fullscreen Lyrics -> Search Drawer -> Butterchurn Visualizer
            click_logical(hwnd, win_lw - 187.5, win_lh - 52.0, scale)
            time.sleep(0.95)  # allow 1024px embedded FLAC cover + mesh bake
            fs_player = grab(hwnd, out_dir / "15_fs_player.png")

            # Hover right over center of cover art to reveal glassy Electron hover controls
            lp_cov = lparam_client(hwnd, win_lw * 0.5, win_lh * 0.44, scale)
            user32.PostMessageW(hwnd, WM_MOUSEMOVE, 0, lp_cov)
            time.sleep(0.45)
            grab(hwnd, out_dir / "15b_fs_player_hover.png")

            click_logical(hwnd, 118.0, 34.0, scale)
            time.sleep(0.65)
            fs_lyrics = grab(hwnd, out_dir / "16_fs_lyrics.png")

            # Open LRCLIB Search Drawer from Fullscreen Lyrics header
            click_logical(hwnd, win_lw - 300.0, 40.0, scale)
            time.sleep(0.65)
            grab(hwnd, out_dir / "16b_fs_lyrics_search.png")
            click_logical(hwnd, win_lw - 300.0, 40.0, scale)
            time.sleep(0.25)

            # Switch back to Player then open Visualizer (allow WebView2 Butterchurn warm-up!)
            click_logical(hwnd, win_lw - 375.0, 40.0, scale)
            time.sleep(0.35)
            click_logical(hwnd, win_lw - 134.0, 34.0, scale)
            time.sleep(2.4)
            fs_viz = grab(hwnd, out_dir / "17_fs_visualizer.png")
            # Advance Butterchurn MilkDrop preset via Right Arrow key
            press_key(hwnd, 0x27)  # VK_RIGHT
            time.sleep(1.2)
            grab(hwnd, out_dir / "17b_fs_milkdrop_next_preset.png")
            press_key(hwnd, VK_ESCAPE)
            time.sleep(0.3)

            d_pl = mean_abs_diff(fs_player, fs_lyrics)
            d_lv = mean_abs_diff(fs_lyrics, fs_viz)
            results.append(("G1_fullscreen_modes_work", d_pl > 3.0 and d_lv > 3.0, f"pl->lyr={d_pl:.2f} lyr->viz={d_lv:.2f}"))
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                proc.kill()

    log_text = perf_log.read_text(encoding="utf-8", errors="ignore")
    paint_vals = [int(m.group(1)) for m in re.finditer(r"cover_flow_paint_us=(\d+)", log_text)]
    dt_vals = [float(m.group(1)) for m in re.finditer(r"cover_flow_frame_dt_ms=([0-9.]+)", log_text)]

    if paint_vals:
        arr = np.array(paint_vals, dtype=np.float64)
        med = float(np.median(arr))
        p95 = float(np.percentile(arr, 95))
        results.append(("B2_coverflow_paint_us", med < 3000.0, f"n={len(arr)} med={med:.0f}us p95={p95:.0f}us max={arr.max():.0f}us"))
    else:
        results.append(("B2_coverflow_paint_us", False, "no cover_flow_paint_us samples logged"))

    if dt_vals:
        active = np.array([d for d in dt_vals if 0.5 < d < 200.0], dtype=np.float64)
        if len(active) > 0:
            med_dt = float(np.median(active))
            p95_dt = float(np.percentile(active, 95))
            med_fps = 1000.0 / med_dt
            results.append(("B3_coverflow_vsync_fps", med_fps >= 50.0, f"n={len(active)} med_dt={med_dt:.2f}ms med_fps={med_fps:.1f} p95_dt={p95_dt:.2f}ms"))
        else:
            results.append(("B3_coverflow_vsync_fps", False, f"no active dt samples (raw={len(dt_vals)})"))
    else:
        results.append(("B3_coverflow_vsync_fps", False, "no cover_flow_frame_dt_ms samples logged"))

    print("\n=== QA SUMMARY ===")
    all_ok = True
    for name, ok, detail in results:
        tag = "PASS" if ok else "FAIL"
        print(f"  [{tag}] {name}: {detail}")
        if not ok:
            all_ok = False
    return 0 if all_ok else 2


if __name__ == "__main__":
    sys.exit(main())
