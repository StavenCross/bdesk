"""Exercise the same merge diff and exit statuses as the required job."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import route


class Check(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.addCleanup(os.chdir, Path.cwd())
        os.chdir(self.temp.name)
        self.git("init", "-q")
        Path("README.md").write_text("Hello\n")
        Path("old.rs").write_text("example\n")
        self.base = self.commit()
        self.env = dict(os.environ, BASE_SHA=self.base, GITHUB_OUTPUT="output",
                        GITHUB_STEP_SUMMARY="summary")

    def git(self, *args):
        return subprocess.check_output(["git", "-c", "user.name=Fixture",
            "-c", "user.email=fixture@example.invalid", *args], text=True).strip()

    def commit(self):
        self.git("add", ".")
        self.git("commit", "-qm", "fixture", "--allow-empty")
        return self.git("rev-parse", "HEAD")

    def run_check(self, expected):
        self.commit()
        result = subprocess.run(["python3", "-B", route.__file__], env=self.env,
                                capture_output=True, text=True)
        if expected == "failure":
            self.assertNotEqual(result.returncode, 0, result.stdout)
        else:
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(Path("output").read_text().strip(), f"path={expected}")
            self.assertIn(expected, Path("summary").read_text())

    def test_prose(self):
        Path("docs").mkdir()
        Path("docs/README.md").write_text("[Home](../README.md#intro) [Web](https://example.org)\n")
        self.run_check("docs")

    def test_linked_badge_destination(self):
        Path("README.md").write_text("[![CI](https://example.org/badge.svg)](missing.md)\n")
        self.run_check("failure")

    def test_adjacent_links(self):
        Path("README.md").write_text("[Good](README.md)[Bad](missing.md)\n")
        self.run_check("failure")

    def test_broken_link(self):
        Path("README.md").write_text("[missing](absent.md)\n")
        self.run_check("failure")

    def test_whitespace(self):
        Path("README.md").write_text("bad  \n")
        self.run_check("failure")

    def test_underlined_heading(self):
        Path("README.md").write_text("Example\n=======\n")
        self.run_check("docs")

    def test_heading_does_not_mask_whitespace(self):
        Path("README.md").write_text("Example\n=======\nbad  \n")
        self.run_check("failure")

    def test_real_conflict_block(self):
        Path("README.md").write_text("<<<<<<< ours\none\n=======\ntwo\n>>>>>>> theirs\n")
        self.run_check("failure")

    def test_indented_example(self):
        Path("README.md").write_text("Examples\n\n    [example](missing.md)\n")
        self.run_check("docs")

    def test_long_closing_fence(self):
        Path("README.md").write_text("```md\n[example](missing.md)\n````\n")
        self.run_check("docs")

    def test_after_long_closing_fence(self):
        Path("README.md").write_text("~~~\nexample\n~~~~\n[missing](missing.md)\n")
        self.run_check("failure")

    def test_conflict(self):
        Path("README.md").write_text("<<<<<<< ours\n")
        self.run_check("failure")

    def test_empty(self):
        self.run_check("full")

    def test_unknown_base(self):
        self.env["BASE_SHA"] = "0" * 40
        Path("README.md").write_text("changed\n")
        self.run_check("full")

    def test_mixed(self):
        Path("README.md").write_text("changed\n")
        Path("new.rs").touch()
        self.run_check("full")

    def test_earlier_code_commit(self):
        self.git("checkout", "-qb", "topic")
        Path("new.rs").touch()
        self.commit()
        Path("README.md").write_text("changed\n")
        self.commit()
        self.git("checkout", "-q", "--detach", self.base)
        self.git("merge", "--no-ff", "--no-commit", "topic")
        self.run_check("full")

    def test_renamed_code(self):
        Path("old.rs").rename("SUPPORT.md")
        self.run_check("full")

    def test_deletion(self):
        Path("README.md").unlink()
        self.run_check("full")

    def test_mode(self):
        Path("README.md").chmod(0o755)
        self.run_check("full")

    def test_symlink(self):
        Path("README.md").unlink()
        Path("README.md").symlink_to("old.rs")
        self.run_check("full")

    def test_exclusions(self):
        for name in ["SECURITY.md", "Cargo.lock", "docs/release.md", "docs/build.md", "docs/candidates.md",
                     "docs/diagnostics.md", "THIRD_PARTY_NOTICES.md", ".github/workflows/pr.yml",
                     "docs/new.md", "README.md\nSUPPORT.md", "packaging/skills/bdesk/SKILL.md"]:
            with self.subTest(name=name):
                Path(name).parent.mkdir(parents=True, exist_ok=True)
                Path(name).touch()
                self.assertFalse(route.prose(self.base, self.commit()))
                self.git("reset", "--hard", self.base)

    def test_example_and_parentheses(self):
        Path("Example_(test).md").touch()
        self.base = self.commit()
        self.env["BASE_SHA"] = self.base
        Path("README.md").write_text("`[sample](missing.md)` [guide](Example_(test).md)\n")
        self.run_check("docs")

    def test_broken_reference(self):
        Path("README.md").write_text("[guide][ref]\n\n[ref]: missing.md\n")
        self.run_check("failure")

    def test_text_in_fence(self):
        Path("README.md").write_text("~~~md\n[missing](absent.md)\n~~~\n")
        self.run_check("docs")
