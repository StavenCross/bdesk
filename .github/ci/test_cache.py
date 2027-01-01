from pathlib import Path
import tempfile
import unittest
import hashlib

from downloads import valid_cargo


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
