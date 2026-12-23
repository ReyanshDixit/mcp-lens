# Release withdrawal and rollback

A stable version is immutable after publication. Withdrawal is a notice
to users that an artifact is unsafe or broken, not an opportunity to
replace that version's contents. Keep Git tags, release assets,
checksum manifests, and versioned container tags unchanged. The
`latest` container tag is a mutable convenience alias, not a release
identity; do not use it as a rollback mechanism.

All remote operations in this document are **[HUMAN ACTION REQUIRED]**.
The maintainer must review the incident and execute the actions.

## 1. Stop rollout and record the incident

Stop new deployments of the affected version. Record:

- Affected release tag and exact Git commit.
- GitHub Release URL, workflow run URL, native asset checksums and
  GHCR manifest digest; retain logs and reproducible failure evidence.
- Impacted deployments, data/schema compatibility, severity, and
  immediate mitigations. Do not disclose secrets or exploitable
  vulnerability details in a public incident note.

If the issue is a security vulnerability, use the repository's private
security reporting channel and coordinate the public disclosure. Do
not assume a public issue is appropriate for sensitive information.

Pin deployments to a previously verified, unaffected version or
digest if one exists. Review SQLite migration compatibility and take
a consistent backup before switching binaries. Never simply downgrade
against a new schema without testing restoration of a database copy.
If no earlier safe stable version exists (which may be true for
v1.0.0), stop the affected deployment or use a separately verified
source build under operator control. Do not promote a failed release
candidate to production.

## 2. Mark the GitHub Release as broken

**[HUMAN ACTION REQUIRED]**. Preserve original release notes and prepend
a prominent withdrawal notice. This changes descriptive release
metadata only, not its tag, assets or checksum manifest. The following
commands are an example for v1.0.0; review and edit the notice with the
actual confirmed incident facts before publishing. Do not invent a
fixed version or claim an incident is resolved prematurely.

```bash
set -euo pipefail
repo=ReyanshDixit/mcp-lens
broken=v1.0.0
work=$(mktemp -d)
gh release view "$broken" -R "$repo" --json body --jq .body > "$work/original-notes.md"
gh release view "$broken" -R "$repo" --json tagName,url,assets,isPrerelease,isDraft
cat > "$work/withdrawn-notes.md" <<'NOTICE'
## WITHDRAWN - do not install

This release has been withdrawn from recommended use because a release
verification or production issue was identified. Stop new deployments
of this version while the maintainer investigates. Pin a previously
verified unaffected release if available.

A corrected version will be published under a new version tag.
The original assets and checksums are retained for reproducibility.
NOTICE
printf '\n---\n\nOriginal release notes:\n\n' >> "$work/withdrawn-notes.md"
cat "$work/original-notes.md" >> "$work/withdrawn-notes.md"
cat "$work/withdrawn-notes.md"
# Human: review the exact notice before executing the next command.
gh release edit "$broken" -R "$repo" \
  --verify-tag --title "$broken (WITHDRAWN - DO NOT INSTALL)" \
  --notes-file "$work/withdrawn-notes.md" --latest=false
gh release view "$broken" -R "$repo"
```

If GitHub's immutable release/settings policy prevents a metadata edit,
publish a separate, prominent maintainer notice linking to the broken
release instead; do not disable immutability just to edit it. Review the
repository's pinned notice and package description as appropriate.

GHCR does not automatically withdraw an image when its GitHub Release
is marked broken. Explicitly notify container consumers to pin an
unaffected digest or stop deployment, including any deployments that
track `latest`. Do not repush the broken version's tag or replace its
artifact bytes. Avoid treating cleanup of historical artifacts as a
routine rollback. If a security emergency legally or operationally
requires removal, coordinate with the repository owner and registry,
document why, and never reuse the version or tag.

## 3. Fix forward under a new patch version

A post-release number such as `v1.0.0.post1` is not a valid stable
Semantic Versioning tag for this Rust workspace. The release
validator deliberately rejects it. Use `v1.0.1` for a backwards-compatible
fix; if the change is breaking, choose the appropriate next major version.

**[HUMAN ACTION REQUIRED]**. Create a reviewed hotfix branch off main,
fix the confirmed issue and add regression tests. Update workspace
version to 1.0.1, regenerate the committed Cargo.lock without unrelated
dependency changes, and update CHANGELOG.md with the incident fix and
migration guidance. Run the full CI suite and Docker smoke checks, then
submit and merge a reviewed PR. Never perform an emergency force-push
to bypass release checks.

Open [the release runbook](release-runbook.md) on the merged main
commit, substituting:

```bash
version=1.0.1
rc=v1.0.1-rc1
stable=v1.0.1
```

Run the entire candidate gate on that SHA. Publish v1.0.1 only if its
candidate, all four native artifacts, SHA256SUMS, and both GHCR
architectures are verified. Run the stable post-publication checks,
then update the withdrawal notice with the verified replacement version
and any required operator migration steps. Announce the fixed version
only after verification.

## 4. Failed release candidate

Candidate tags are disposable test attempts, not production versions.
However, once pushed, the tag name and artifact identity are immutable.
Never force-update, delete to reuse, or retarget a published RC tag.
Record the failing workflow and candidate in the release record.
If a prerelease was already published, mark it failed with a notice
and keep it clearly classified as a prerelease. Do not update
`latest` to an RC.

Fix the problem on a branch, merge the reviewed change, and start
the complete runbook again from the resulting commit, using the
next unused candidate number (for example, `v1.0.0-rc2`). For a
transient failure without code changes, use the same commit and a
fresh unused candidate tag. Do not create the stable tag while any
check is missing or failing. A failure after pushing a stable tag
must be handled as a withdrawn version, even if its workflow failed
before all assets were published.

References: [GitHub CLI release edit](https://cli.github.com/manual/gh_release_edit),
[Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html).
