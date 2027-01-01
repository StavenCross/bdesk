# Pull request triage

PR triage labels public bdesk pull requests so maintainers can filter changes
by type, component, size and risk. It runs on opening (including drafts) and
each transition from draft to ready for review. Each eligible run makes at most
one OpenAI request. Pushing commits, editing, reopening and scheduled scans
do not trigger it. Labels can become stale after these changes. Adjust them
manually. There is no backfill, review, comment or merge step.

## How it works

The Ubuntu job runs Python and gh from a GitHub-hosted runner. Only trusted
scripts from main run. It reads the PR through the GitHub API without checking
out submitted code. It uses contents and issues read plus pull requests write
for labels. It shares the BDESK_ISSUE_TRIAGE_OPENAI_KEY Actions secret with
issue triage. Keep workflow changes under review.

GPT-6 Luna uses low reasoning, storage disabled and an 800-token output limit.
Inputs include excerpts of the public title, body, up to three local issue
titles referenced by closing keywords or refs, up to 60 paths and up to 5,400
characters of patch samples. Large inputs drop patches and shorten the file list.
Never include secrets in public contributions. Only allowed label names are
accepted. A partial file listing stops the run.

- Type is bug, enhancement, documentation, dependencies, refactor, testing or maintenance.
- Components use existing topic labels such as viewer, browser and mcp.
- Size counts additions plus deletions, excluding common lockfiles, minified JS/CSS
  and source maps. XS covers 0–10, S 11–50, M 51–200, L 201–500 and XL 501+.
- Risk is low, medium or high. Small changes to sensitive behavior can be high risk.

A ready event can replace managed labels last applied by github-actions[bot].
Keep this workflow the sole Actions writer for these labels. Human assignments
take precedence and individually removed labels stay removed. Concurrent edits
can race with writes. The job checks the resulting labels and reports failures. When gh supplies an HTTP status, the log shows the code without printing the response body.

## Checks and recovery

Run `uv run --with pytest python -m pytest -q .github/triage` from the repo root.
Check the Actions log and label history after the next eligible PR. Correct
incorrect labels manually. To pause only PR triage, disable PR triage under
Actions. Issue triage has its own schedule.

For example, a small typo fix in a guide is a documentation change.
