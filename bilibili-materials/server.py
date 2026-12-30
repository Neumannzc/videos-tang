"""Read-only Bilibili library. Downloads run separately in dowloud-materials."""
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT.parent / "shared"))
from local_service import LocalService


class Library(LocalService):
    def __init__(self):
        super().__init__(ROOT, 18765, "B 站素材库",
                         {"index.html", "assets/style.css", "assets/app.js",
                          "assets/videos.js", "assets/notes.js"})

    def asset(self, name):
        if re.fullmatch(r"assets/(?:scenes|covers)/[A-Za-z0-9_:-]+\.jpg", name):
            return ROOT / name
        if name.startswith("视频/") and ".." not in Path(name).parts:
            data = (ROOT / "assets/videos.js").read_text(encoding="utf-8")
            catalog = json.loads(data.removeprefix("const catalog = ").strip().removesuffix(";"))
            if any(r["path"] == name for r in catalog):
                return ROOT / name
        return super().asset(name)


if __name__ == "__main__":
    Library().run()
