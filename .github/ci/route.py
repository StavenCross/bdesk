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


def check_links(path):
    # Inline links, images and reference definitions. Skip fenced examples.
    text = path.read_text(encoding="utf-8")
    text = re.sub(r"(?ms)^ {0,3}(`{3,}|~{3,})[^\n]*\n.*?^ {0,3}\1[ \t]*$", "", text)
    text = re.sub(r"(`+)[^`\n]+\1", "", text)
    for match in re.finditer(r"(?:\]\(\s*|^ {0,3}\[[^\]\n]+\]:\s*)(<[^>\n]+>|\S+)", text, re.M):
        url = match[1]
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
        subprocess.run(["git", "diff", "--check", base, "HEAD", "--"], check=True)
        for path in paths:
            if re.search(r"^(?:<{7}|={7}|>{7}|\|{7})(?:\s|$)", path.read_text(), re.M):
                raise SystemExit(f"Conflict marker in {path}")
            check_links(path)
    with open(os.environ["GITHUB_OUTPUT"], "a") as output:
        print(f"path={mode}", file=output)


if __name__ == "__main__":
    main()
