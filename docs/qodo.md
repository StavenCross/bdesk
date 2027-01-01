# Qodo review requests

Bdesk uses the GitHub Marketplace app for open-source projects as an advisory
reviewer. Its [eligibility requirements](https://docs.qodo.ai/open-source-program)
apply even when GitHub shows the app as installed. Qodo is not a merge gate.

The [repository settings](../.pr_agent.toml) request a review when a PR is
published, deferring drafts until ready. Later pushes do not request a review.
To ask for a follow-up, post `/review` as a standalone PR comment. Check for
Qodo feedback on the current commit before treating the change as reviewed.

The policy requests a summary with inline comments for medium and high severity
findings. Bdesk manages its own labels. Qodo should leave approvals to maintainers.
The repository configuration takes effect from the default branch on supported
installations. Revert the file to restore provider defaults.
