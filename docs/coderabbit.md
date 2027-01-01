# Request a CodeRabbit review

On an open, ready PR targeting main, StavenCross or the Bdesk Review Bot
can add `coderabbit-review` to request an incremental review. The workflow
posts `@coderabbitai review` with a hidden commit marker. Check the PR for
a CodeRabbit reply or a review on that commit. A green run alone does not
confirm acceptance. CodeRabbit may also respond directly to the label.
Its own settings govern requests outside this workflow.

The job uses GitHub-hosted Bash, gh and jq. It reads PR metadata and comments
without checking out code. It skips stale requests and existing marked
comments from the same identity on that commit. To request a review after
a push, remove and reapply the label. Workflow reruns skip the request.

By default GitHub Actions posts the comment. If CodeRabbit ignores that
account, a maintainer can set the Actions secret `BDESK_CODERABBIT_TOKEN`
to a short-lived fine-grained StavenCross token restricted to this repository
with pull requests read and write. This switches future requests to the owner.
Trusted workflows can access repository secrets. Remove the secret and revoke
the token to return to the default. Disable Request CodeRabbit review to stop
the bridge. Neither step changes CodeRabbit's native label handling.

Run `bash .github/triage/test_coderabbit.sh` from the repository root to
exercise the job with a simulated GitHub API.
