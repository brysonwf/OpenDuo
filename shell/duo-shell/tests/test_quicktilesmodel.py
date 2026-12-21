import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from duoshell import quicktilesmodel as m  # noqa: E402


class T:
    def __init__(self, key):
        self.key = key


class Hidden(unittest.TestCase):
    def load(self, text):
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "quickmenu.json")
            with open(path, "w") as f:
                f.write(text)
            return m.load_hidden(path)

    def test_no_file_hides_nothing(self):
        self.assertEqual(m.load_hidden("/nonexistent/quickmenu.json"), set())

    def test_listed_keys(self):
        self.assertEqual(self.load(json.dumps({"hidden": ["laptop", "gap"]})), {"laptop", "gap"})

    def test_broken_files_hide_nothing(self):
        self.assertEqual(self.load("{"), set())
        self.assertEqual(self.load("[]"), set())
        self.assertEqual(self.load(json.dumps({"hidden": "laptop"})), set())
        self.assertEqual(self.load(json.dumps({"hidden": ["laptop", 3]})), {"laptop"})

    def test_shown_keeps_the_order(self):
        tiles = (T("wifi"), T("laptop"), T("windows"))
        self.assertEqual([t.key for t in m.shown(tiles, {"laptop"})], ["wifi", "windows"])
        self.assertEqual([t.key for t in m.shown(tiles, {"nope"})], ["wifi", "laptop", "windows"])


if __name__ == "__main__":
    unittest.main()
