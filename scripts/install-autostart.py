#!/usr/bin/env python3
"""Register the resident launcher for this user's graphical login."""

import argparse
import os
from pathlib import Path
from tempfile import NamedTemporaryFile


def exec_argument(path: Path) -> str:
    # Desktop entries parse string escapes before Exec argument quoting.
    value = str(path)
    for char in ('\\', '"', '`', '$'):
        value = value.replace(char, '\\' + char)
    return '"' + value.replace('\\', '\\\\').replace('%', '%%') + '"'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    options = parser.add_mutually_exclusive_group()
    options.add_argument("--launcher", type=Path, help="resident binary or environment wrapper")
    options.add_argument("--disable", action="store_true", help="remove the login entry")
    args = parser.parse_args()
    config = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config")
    entry = config / "autostart/io.github.yushun1990.seltrans.desktop"
    if args.disable:
        entry.unlink(missing_ok=True)
        print(f"Login startup disabled: {entry}")
        return

    repo_default = Path(__file__).resolve().parents[1] / "target/release/seltrans"
    system_default = Path("/usr/bin/seltrans")
    default = repo_default if repo_default.is_file() else system_default
    launcher = (args.launcher or default).expanduser().absolute()
    if not launcher.is_file() or not os.access(launcher, os.X_OK):
        parser.error(f"build seltrans or specify an executable with --launcher: {launcher}")
    if any(ord(char) < 32 for char in str(launcher)):
        parser.error("the launcher path contains a control character")
    entry.parent.mkdir(parents=True, exist_ok=True)
    contents = (
        "[Desktop Entry]\n"
        "Type=Application\n"
        "Name=Seltrans\n"
        "Comment=Start the resident reading assistant at login\n"
        f"Exec={exec_argument(launcher)}\n"
        "Terminal=false\n"
    )
    with NamedTemporaryFile(mode="w", encoding="utf-8", dir=entry.parent, delete=False) as tmp:
        try:
            tmp.write(contents)
            tmp.close()
            os.replace(tmp.name, entry)
        finally:
            Path(tmp.name).unlink(missing_ok=True)
    print(f"Login startup enabled: {entry}")


if __name__ == "__main__":
    main()
