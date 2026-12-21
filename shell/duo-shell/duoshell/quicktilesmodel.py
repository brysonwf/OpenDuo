"""Which quick menu tiles to leave out (pure; quickmenu.py builds the grid).

~/.config/duo-shell/quickmenu.json: {"hidden": ["laptop", ...]}, the tiles'
keys (Tile.key: wifi, data, hotspot, bluetooth, airplane, location, vibration,
dnd, torch, rotate, keyboard, gap, panels, laptop, windows, display). No file,
a broken file or an unknown key: every tile, as before.
"""

import json
import os


def config_path():
    base = os.environ.get("XDG_CONFIG_HOME") or os.path.join(os.path.expanduser("~"), ".config")
    return os.path.join(base, "duo-shell", "quickmenu.json")


def load_hidden(path=None):
    """The hidden tiles' keys (a set; empty when nothing is configured)."""
    try:
        with open(path or config_path()) as f:
            hidden = json.load(f).get("hidden", [])
    except (OSError, ValueError, AttributeError):
        return set()
    if not isinstance(hidden, list):
        return set()
    return {k for k in hidden if isinstance(k, str)}


def shown(tiles, hidden):
    """The tiles in their order, without the hidden ones (by key)."""
    return tuple(t for t in tiles if getattr(t, "key", None) not in hidden)
