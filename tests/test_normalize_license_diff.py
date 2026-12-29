import tempfile
import unittest
from pathlib import Path

from scripts.normalize_license_diff import normalize


class NormalizeLicenseDiffTests(unittest.TestCase):
    def test_removes_crlf_trailing_whitespace_and_blank_lines(self):
        with tempfile.TemporaryDirectory() as temp_dir:
            path = Path(temp_dir) / "license.md"
            path.write_bytes(b"header  \r\nbody\t\r\n  \r\n\r\n")

            normalize(path)

            self.assertEqual(path.read_bytes(), b"header\nbody\n")

    def test_keeps_one_newline_for_empty_file(self):
        with tempfile.TemporaryDirectory() as temp_dir:
            path = Path(temp_dir) / "license.md"
            path.write_bytes(b"\r\n \n")

            normalize(path)

            self.assertEqual(path.read_bytes(), b"\n")


if __name__ == "__main__":
    unittest.main()
