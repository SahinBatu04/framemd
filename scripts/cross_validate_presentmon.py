"""
Cross-validates FrameMD's frame-time parser & metric engine directly against standalone
Intel PresentMon v2.6.0 CSV ground truth on a live DXGI stream (and optional Frame-Gen stream).
"""

import csv
import json
import math
import subprocess
import sys
import tempfile
import time
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PM_BIN = ROOT / "sidecar" / "PresentMon-2.6.0-x64.exe"
SVC_BIN_DEBUG = ROOT / "target" / "debug" / "framemd-service.exe"
SVC_BIN_REL = ROOT / "target" / "release" / "framemd-service.exe"


def percentile_nearest(values: list[float], p: float) -> float:
    s = sorted(values)
    idx = round((len(s) - 1) * max(0.0, min(1.0, p)))
    return s[idx]


def compute_raw_presentmon_reference(csv_path: Path, target_app: str | None = None) -> dict:
    by_app_sc: dict[tuple[str, str], list[float]] = defaultdict(list)
    total_rows = 0
    with csv_path.open("r", encoding="utf-8-sig", errors="replace", newline="") as f:
        reader = csv.DictReader(f)
        for row in reader:
            app = (row.get("Application") or "").strip()
            sc = (row.get("SwapChainAddress") or "0x0").strip()
            ft_raw = row.get("FrameTime") or row.get("MsBetweenPresents")
            if not ft_raw:
                continue
            try:
                ft = float(ft_raw.strip())
            except ValueError:
                continue
            if not math.isfinite(ft) or ft <= 0.1 or ft > 10000.0:
                continue
            if target_app and app.lower() != target_app.lower():
                continue
            total_rows += 1
            by_app_sc[(app, sc)].append(ft)

    if not by_app_sc:
        raise RuntimeError("No valid DXGI PresentMon rows captured in live window")

    (app, sc), fts = max(by_app_sc.items(), key=lambda kv: len(kv[1]))
    avg_ft = max(sum(fts) / len(fts), 0.1)
    p99_ft = max(percentile_nearest(fts, 0.99), 0.1)
    p999_ft = max(percentile_nearest(fts, 0.999), 0.1)
    return {
        "total_rows": total_rows,
        "selected_application": app,
        "selected_swap_chain": sc,
        "selected_frames": len(fts),
        "avg_frame_time_ms": round(avg_ft, 2),
        "avg_fps": round(1000.0 / avg_ft, 2),
        "p99_fps": round(1000.0 / p99_ft, 2),
        "p999_fps": round(1000.0 / p999_ft, 2),
    }


def capture_live_presentmon_csv(out_csv: Path, seconds: int = 8) -> None:
    session_name = "FrameMD_CrossVal"
    cmd = [
        str(PM_BIN),
        "--output_file",
        str(out_csv),
        "--v2_metrics",
        "--qpc_time_ms",
        "--exclude_dropped",
        "--no_console_stats",
        "--stop_existing_session",
        "--session_name",
        session_name,
    ]
    proc = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    # Drive a small animated Tkinter/DWM window or wait while active desktop DXGI presenters render
    time.sleep(seconds)
    subprocess.run(
        [str(PM_BIN), "--terminate_existing_session", "--session_name", session_name],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        check=False,
    )
    try:
        proc.wait(timeout=4)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait()


def main() -> None:
    svc = SVC_BIN_DEBUG if SVC_BIN_DEBUG.is_file() else SVC_BIN_REL
    if not svc.is_file():
        raise SystemExit("framemd-service.exe not built yet")
    if not PM_BIN.is_file():
        raise SystemExit("PresentMon-2.6.0-x64.exe missing in sidecar/")

    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = Path(tmp)
        csv_path = tmp_path / "live_presentmon.csv"
        capture_live_presentmon_csv(csv_path, seconds=7)

        ref = compute_raw_presentmon_reference(csv_path)
        proc = subprocess.run(
            [str(svc), "verify-presentmon-csv", "--csv", str(csv_path)],
            capture_output=True,
            text=True,
            check=True,
        )
        fmd = json.loads(proc.stdout)

        def rel_err(a: float, b: float) -> float:
            return round(abs(a - b) / max(abs(b), 1e-9) * 100.0, 4)

        result = {
            "capture_seconds": 7,
            "presentmon_raw_reference": ref,
            "framemd_parser_engine": fmd,
            "delta_pct": {
                "frame_count_diff": abs(fmd["selected_frames"] - ref["selected_frames"]),
                "avg_fps_err_pct": rel_err(fmd["avg_fps"], ref["avg_fps"]),
                "p99_fps_err_pct": rel_err(fmd["p99_fps"], ref["p99_fps"]),
                "p999_fps_err_pct": rel_err(fmd["p999_fps"], ref["p999_fps"]),
            },
        }
        print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
