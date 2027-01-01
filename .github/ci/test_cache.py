from pathlib import Path
import tempfile
import unittest
import hashlib

from downloads import prepare, valid_cargo


class Cache(unittest.TestCase):
    def test_cargo_archive(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            archive = root / "crates" / "example-1.crate"
            archive.parent.mkdir()
            archive.write_bytes(b"ok")
            entry = dict(name="example", version="1", checksum=hashlib.sha256(b"ok").hexdigest())
            self.assertTrue(valid_cargo(root, [entry]))
            self.assertFalse(valid_cargo(root, [dict(entry, version="2")]))
            archive.write_bytes(b"invalid")
            self.assertFalse(valid_cargo(root, [entry]))

    def test_bad_restore(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "npm"
            root.write_bytes(b"bad")
            prepare(root, True)
            self.assertTrue(root.is_dir())

    def test_miss_or_partial_restore(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "npm"
            prepare(root, False)
            (root / "part").touch()
            prepare(root, False)
            self.assertEqual(list(root.iterdir()), [])
