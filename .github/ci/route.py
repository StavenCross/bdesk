"""Check known documentation locally or require the full Fedora job."""
import os
from pathlib import Path
import re
import subprocess
from urllib.parse import unquote

# Release notes, SECURITY.md, notices and packaged skill Markdown are build inputs.
PROSE = set("""
README.md CONTRIBUTING.md CODE_OF_CONDUCT.md SUPPORT.md
docs/README.md docs/accessibility.md docs/agent-guides.md docs/application-maps.md
docs/browser-tools.md docs/embedded-apps.md docs/java-accessibility.md
docs/native-controls.md docs/native-plans.md docs/plugins.md docs/recipes.md
docs/terminology.md
""".split())


def git(*args):
    return subprocess.check_output(["git", *args])


def prose(base, head):
    # Diff the entire proposed merge, including both sides of renames.
    try:
        if not re.fullmatch("[0-9a-f]{40}", base) or git("rev-parse", head + "^1").strip() != base.encode():
            return []
        raw = git("diff", "--raw", "-z", "--no-renames", base, head, "--")
        fields = raw.decode("utf-8").split("\0")
        if fields.pop() or len(fields) % 2:
            return []
        paths = []
        for meta, name in zip(fields[::2], fields[1::2]):
            old, new, _, _, status = meta.split()
            if (old, new, status) not in {(":100644", "100644", "M"), (":000000", "100644", "A")}:
                return []
            if name not in PROSE:
                return []
            path = Path(name)
            if "\0" in path.read_text(encoding="utf-8"):
                return []
            paths.append(path)
        return paths
    except (OSError, ValueError, subprocess.CalledProcessError):
        return []


def check_diff(base):
    # Git also calls a seven-character Markdown heading underline a conflict.
    # Excuse only that diagnostic and retain all whitespace and other errors.
    diff = subprocess.run(["git", "diff", "--check", "--no-color", base, "HEAD", "--"],
                          env=dict(os.environ, LC_ALL="C"), capture_output=True, text=True)
    if not diff.returncode:
        return
    if diff.returncode != 2 or not diff.stdout or diff.stderr:
        raise SystemExit(diff.stderr or diff.stdout or "git diff --check failed")
    for error in diff.stdout.splitlines():
        match = re.fullmatch(r"(.+):(\d+): leftover conflict marker", error)
        if match:
            lines = Path(match[1]).read_text().splitlines()
            index = int(match[2]) - 1
            if index > 0 and lines[index] == "=" * 7 and lines[index - 1].strip():
                continue
        raise SystemExit(error)


def prose_lines(text):
    # An example can contain dummy links. A closing fence may be longer.
    fence = None
    indented = True
    for line in text.splitlines():
        if fence:
            if fence.fullmatch(line):
                fence = None
            continue
        opener = re.match(r"^ {0,3}(`{3,}|~{3,})", line)
        if opener:
            run = opener[1]
            fence = re.compile(r" {0,3}" + run + run[0] + r"*[ \t]*")
            indented = True
            continue
        if indented and line.startswith(("    ", "\t")):
            continue
        indented = not line.strip()
        yield line


def check_links(path):
    text = "\n".join(prose_lines(path.read_text(encoding="utf-8")))
    text = re.sub(r"(`+)[^`\n]+\1", "", text)
    # Scan each opener independently so a badge or adjacent link can't hide the next one.
    destination = re.compile(r"<[^>\n]+>|\S+")
    for match in re.finditer(r"\]\(\s*|^ {0,3}\[[^\]\n]+\]:\s*", text, re.M):
        link = destination.match(text, match.end())
        if not link:
            continue
        url = link[0]
        if url.startswith("<"):
            url = url[1:-1]
        elif match[0].startswith("]("):
            depth = 0
            for index, char in enumerate(url):
                if char == ")" and not depth:
                    url = url[:index]
                    break
                depth += (char == "(") - (char == ")")
        if re.match(r"[a-zA-Z][\w+.-]*:|//", url):
            continue
        name = unquote(re.split(r"[?#]", url)[0])
        if not name:
            continue
        target = (Path.cwd() if name.startswith("/") else path.parent) / name.lstrip("/")
        if not target.resolve().is_relative_to(Path.cwd()) or not target.exists():
            raise SystemExit(f"{path} has a missing or out-of-tree link {name!r}")


def main():
    base = os.environ.get("BASE_SHA", "")
    paths = prose(base, "HEAD")
    mode = "docs" if paths else "full"
    reason = "only approved prose changed" if paths else "diff requires full verification"
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as summary:
        print(f"Bdesk PR checks — **{mode}** ({reason})", file=summary)
    if paths:
        check_diff(base)
        for path in paths:
            if re.search(r"^(?:<{7}|>{7}|\|{7})(?:\s|$)", path.read_text(), re.M):
                raise SystemExit(f"Conflict marker in {path}")
            check_links(path)
    with open(os.environ["GITHUB_OUTPUT"], "a") as output:
        print(f"path={mode}", file=output)


if __name__ == "__main__":
    main()
