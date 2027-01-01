# Issue triage

The Issue triage workflow fills missing metadata on new public bdesk issues.
It also scans open and closed issues at 06:23 UTC daily to catch missed events.
It skips complete issues and pull requests. It never comments, closes issues,
sets board status or replaces populated fields. If any labels exist it leaves
the label set alone. Maintainers can correct classifications directly.

## Setup and data

Enable Actions with GitHub-owned actions allowed. Set the repository Actions
secret BDESK_ISSUE_TRIAGE_OPENAI_KEY to a dedicated OpenAI project key.
The Ubuntu runner uses Python 3, gh and the job token with contents read and
issues write. Only the main branch runs. Keep workflow and script changes
under review. Disable Issue triage in Actions to pause it.

The workflow sends up to 300 title characters and 8,000 body characters plus
classification instructions and allowed public choices to the OpenAI Responses
API using gpt-6-luna with low reasoning and store disabled. Do not include
private information in issues. No comments, attachments or linked pages are
retrieved. The model has no tools. Each incomplete issue costs one request
per attempt, capped at 1,200 output tokens. The daily scan handles up to ten
incomplete issues per run, rotating batches by UTC day. New issue events are separate and can incur usage
for spam. Monitor project spend and use provider rate limits.

## Verification and recovery

Use Actions → Issue triage → Run workflow on main with an existing issue
number for a paid preview without writes. Run tests locally with
`uv run --with pytest python -m pytest -q .github/triage`.
Review warnings for uncertain choices and unsupported fields. The script
discovers public single-select fields, including Priority and Effort. Handle
restricted, free-form, multi-select and other fields manually. Only topic
labels in the script's allowlist can be applied.

The handler rereads before writing and checks the result. GitHub updates
are separate requests, so simultaneous edits can race and partial writes
can persist. Inspect the issue before rerunning a failed event. The daily
scan retries missing values. Correct mistaken assignments manually.
