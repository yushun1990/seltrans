#!/usr/bin/env python3
"""Register the resident launcher for this user's graphical login."""

import argparse
import os
import shutil
import subprocess
from pathlib import Path
from tempfile import NamedTemporaryFile

APP_ID = "io.github.yushun1990.seltrans"


def exec_argument(path: Path) -> str:
    # Desktop entries parse string escapes before Exec argument quoting.
    value = str(path)
    for char in ('\\', '"', '`', '$'):
        value = value.replace(char, '\\' + char)
    return '"' + value.replace('\\', '\\\\').replace('%', '%%') + '"'


def atomic_write(target: Path, contents: str) -> None:
    target.parent.mkdir(parents=True, exist_ok=True)
    with NamedTemporaryFile(mode="w", encoding="utf-8", dir=target.parent, delete=False) as tmp:
        try:
            tmp.write(contents)
            tmp.close()
            os.chmod(tmp.name, 0o644)
            os.replace(tmp.name, target)
        finally:
            Path(tmp.name).unlink(missing_ok=True)


def sync_local_desktop_assets(script_root: Path, launcher: Path, data_home: Path) -> None:
    """Install icons and launcher entry under ~/.local/share for non-RPM builds."""
    if Path(f"/usr/share/applications/{APP_ID}.desktop").is_file():
        return

    icon_sources = [
        script_root / "packaging/icons/hicolor",
        script_root / "share/icons/hicolor",
    ]
    icon_src = next((p for p in icon_sources if p.is_dir()), None)
    if icon_src is not None:
        icon_dst = data_home / "icons/hicolor"
        shutil.copytree(icon_src, icon_dst, dirs_exist_ok=True)
        cache_cmd = shutil.which("gtk4-update-icon-cache") or shutil.which("gtk-update-icon-cache")
        if cache_cmd:
            subprocess.run(
                [cache_cmd, "-q", "-f", "-t", str(icon_dst)],
                check=False,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )

    desktop_sources = [
        script_root / f"packaging/desktop/{APP_ID}.desktop",
        script_root / f"share/applications/{APP_ID}.desktop",
    ]
    desktop_src = next((p for p in desktop_sources if p.is_file()), None)
    if desktop_src is not None:
        quoted = exec_argument(launcher)
        template = desktop_src.read_text(encoding="utf-8")
        rendered = template.replace("Exec=/usr/bin/seltrans", f"Exec={quoted}")
        desktop_dst = data_home / f"applications/{APP_ID}.desktop"
        atomic_write(desktop_dst, rendered)
        update_db = shutil.which("update-desktop-database")
        if update_db:
            subprocess.run(
                [update_db, "-q", str(desktop_dst.parent)],
                check=False,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    options = parser.add_mutually_exclusive_group()
    options.add_argument("--launcher", type=Path, help="resident binary or environment wrapper")
    options.add_argument("--disable", action="store_true", help="remove the login entry")
    args = parser.parse_args()
    config = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config")
    data_home = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share")
    entry = config / f"autostart/{APP_ID}.desktop"
    if args.disable:
        entry.unlink(missing_ok=True)
        print(f"Login startup disabled: {entry}")
        return

    script_root = Path(__file__).resolve().parents[1]
    repo_default = script_root / "target/release/seltrans"
    system_default = Path("/usr/bin/seltrans")
    default = repo_default if repo_default.is_file() else system_default
    launcher = (args.launcher or default).expanduser().absolute()
    if not launcher.is_file() or not os.access(launcher, os.X_OK):
        parser.error(f"build seltrans or specify an executable with --launcher: {launcher}")
    if any(ord(char) < 32 for char in str(launcher)):
        parser.error("the launcher path contains a control character")
    contents = (
        "[Desktop Entry]\n"
        "Type=Application\n"
        "Name=Seltrans\n"
        "Comment=Start the resident reading assistant at login\n"
        f"Exec={exec_argument(launcher)}\n"
        f"Icon={APP_ID}\n"
        "Terminal=false\n"
    )
    atomic_write(entry, contents)
    sync_local_desktop_assets(script_root, launcher, data_home)
    print(f"Login startup enabled: {entry}")


if __name__ == "__main__":
    main()
