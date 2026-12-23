# Release runbook

This is the human-operated release gate for mcp-lens. It applies first to
v1.0.0 and subsequently to every stable version. A successful unit test or
candidate build alone is not permission to publish a stable release.
All tag creation, pushes, package visibility changes and publication steps
below are **[HUMAN ACTION REQUIRED]**. Never run these instructions
unattended.

## 1. Prepare the release commit

Prerequisites: maintainer access to the repository and GitHub Actions,
authenticated Git and GitHub CLI, Bash, jq, Python 3.11 or later,
sha256sum (Linux) or shasum (macOS), file, and Docker with Buildx and a recent
engine that supports platform-specific image inspection. Use native AMD64
and ARM64 Linux workers (or explicitly configured, tested emulation)
for container smoke checks. Use a clean checkout and an isolated test
environment, never a production SQLite database.

Resolve the outstanding security and launch gates, including protected
main and version tags, security reporting instructions, and the changelog.
Merge the reviewed release preparation PR first. Make sure the workspace
version, Cargo.lock, and release notes describe 1.0.0. All required CI
checks and both Docker smoke jobs must pass on the exact merged commit,
not merely the PR head. Run the following in Bash from the repository root;
keep the variables and evidence files for the entire gate. Stop immediately
on any failed check.

```bash
set -euo pipefail
repo=ReyanshDixit/mcp-lens
version=1.0.0
rc=v1.0.0-rc1
stable=v1.0.0

gh auth status
test -z "$(git status --porcelain)"
git switch main
git pull --ff-only origin main
test -z "$(git status --porcelain)"
sha=$(git rev-parse HEAD)
test "$sha" = "$(git rev-parse origin/main)"
actual_version=$(cargo metadata --locked --no-deps --format-version 1 |
  jq -er '.packages[] | select(.name == "mcp-lens-gateway") | .version')
test "$actual_version" = "$version"
test "$(scripts/verify-release-tag.sh "$rc" "$version")" = prerelease
test "$(scripts/verify-release-tag.sh "$stable" "$version")" = stable

evidence=$(mktemp -d)
printf '%s\n' "$sha" > "$evidence/commit.txt"
printf 'Release commit: %s\nEvidence directory: %s\n' "$sha" "$evidence"

check_main_run() {
  local workflow=$1
  gh run list -R "$repo" --workflow "$workflow" --branch main \
    --event push --commit "$sha" --limit 100 \
    --json databaseId,headSha,headBranch,event,status,conclusion,url |
    jq -e --arg sha "$sha" '
      sort_by(.databaseId) | last |
      select(.headSha == $sha and .headBranch == "main" and
             .event == "push" and .status == "completed" and
             .conclusion == "success")'
}
check_main_run ci.yml | tee "$evidence/main-ci.json"
check_main_run docker-verify.yml | tee "$evidence/main-docker.json"
bash scripts/test-release-scripts.sh
```

Inspect the recorded workflow URLs and job results; no required job may
be skipped, cancelled or failed. A pending run is a stop condition:
wait for it and re-run these checks. If any code, documentation, version
or workflow is changed after the candidate is verified, the new commit
requires a new candidate.

## 2. Publish the release candidate only

**[HUMAN ACTION REQUIRED]**. Confirm both tags are unused locally and
remotely. A failed remote lookup is an error, not proof of absence.
Do not move or delete an existing tag, even if its release failed.

```bash
assert_unused_tag() {
  local tag=$1 remote
  if git show-ref --verify --quiet "refs/tags/$tag"; then
    printf 'Local tag already exists: %s\n' "$tag" >&2
    return 1
  fi
  remote=$(git ls-remote --tags origin "refs/tags/$tag")
  test -z "$remote"
}
assert_unused_tag "$rc"
assert_unused_tag "$stable"
test "$sha" = "$(git rev-parse HEAD)"
git tag "$rc" "$sha"
git push origin "refs/tags/$rc"
```

The tag triggers `.github/workflows/release.yml`. Preflight verifies
the workspace version, ancestry on main and successful main CI; the
native build matrix smoke-tests each binary's version and healthcheck
help on its target. The Docker job smoke-tests both architectures before
publishing the candidate tag to GHCR. Finally the release job attaches
the four native binaries and SHA256SUMS, marking the release prerelease.
An RC must not update the shared `latest` container alias.

Wait for the run matching the exact candidate tag and recorded SHA.
GitHub may take a short time to create the run; the following polls for
at most two minutes, then fails closed. Never select an unrelated run.

```bash
find_release_run() {
  local tag=$1 run_id attempt
  for attempt in $(seq 1 60); do
    run_id=$(gh run list -R "$repo" --workflow release.yml \
      --branch "$tag" --event push --commit "$sha" --limit 100 \
      --json databaseId,headSha,headBranch,event |
      jq -r --arg tag "$tag" --arg sha "$sha" '
        map(select(.headSha == $sha and .headBranch == $tag and
                   .event == "push")) |
        sort_by(.databaseId) | last | .databaseId // empty')
    if [ -n "$run_id" ]; then
      printf '%s\n' "$run_id"
      return 0
    fi
    sleep 2
  done
  printf 'No matching Release run for %s at %s\n' "$tag" "$sha" >&2
  return 1
}
rc_run=$(find_release_run "$rc")
gh run watch "$rc_run" -R "$repo" --exit-status
gh run view "$rc_run" -R "$repo" \
  --json headSha,headBranch,status,conclusion,jobs,url |
  tee "$evidence/rc-run.json" |
  jq -e --arg sha "$sha" --arg tag "$rc" '
    .headSha == $sha and .headBranch == $tag and
    .status == "completed" and .conclusion == "success" and
    ([.jobs[] | select(.conclusion != "success")] | length == 0)'
gh release view "$rc" -R "$repo" \
  --json tagName,isPrerelease,isDraft,assets,url |
  tee "$evidence/rc-release.json" |
  jq -e --arg tag "$rc" '.tagName == $tag and .isPrerelease and (.isDraft | not)'
test "$(git ls-remote --tags origin "refs/tags/$rc" | cut -f1)" = "$sha"
```

Review the Release jobs and confirm all four matrix builds, image smoke
checks for both Linux platforms, and the release publication job succeeded.
The candidate tag uses a lightweight tag created by the command above;
therefore `ls-remote` must return the recorded commit directly. Do not
reuse a failed candidate or hand-upload replacement binaries.

## 3. Verify the release assets independently

The expected files (excluding GitHub's automatically generated source
archives) are:

| Asset | Platform |
| --- | --- |
| mcp-lens-x86_64-unknown-linux-gnu | Linux x86-64 |
| mcp-lens-aarch64-unknown-linux-gnu | Linux ARM64 |
| mcp-lens-x86_64-apple-darwin | macOS x86-64 |
| mcp-lens-aarch64-apple-darwin | macOS Apple Silicon |
| SHA256SUMS | Checksums of all four binaries |

Use a fresh directory for each download. The verifier downloads and
checks all four files and manifest, prints PASS or FAIL, and exits
non-zero on a missing, malformed, duplicate, unexpected or corrupt asset.
The independent manual checksum check below preserves the downloaded
files and verifies the exact manifest filenames before passing them to
the platform's checksum utility.

```bash
verify_native_assets() {
  local tag=$1 dir=$2 name
  scripts/verify-release-artifacts.sh "$tag" "$repo" |
    tee "$evidence/$tag-artifact-verifier.txt"
  mkdir "$dir"
  gh release download "$tag" -R "$repo" --dir "$dir"
  (
    cd "$dir"
    shopt -s nullglob dotglob
    files=(*)
    test "${#files[@]}" -eq 5
    for name in mcp-lens-x86_64-unknown-linux-gnu \
      mcp-lens-aarch64-unknown-linux-gnu \
      mcp-lens-x86_64-apple-darwin mcp-lens-aarch64-apple-darwin SHA256SUMS; do
      test -f "$name" && test ! -L "$name" && test -s "$name" || exit 1
    done
    # Validate local manifest paths and exact names before invoking checksum tools.
    LC_ALL=C awk '
      BEGIN {
        expected["mcp-lens-x86_64-unknown-linux-gnu"]=1
        expected["mcp-lens-aarch64-unknown-linux-gnu"]=1
        expected["mcp-lens-x86_64-apple-darwin"]=1
        expected["mcp-lens-aarch64-apple-darwin"]=1
      }
      {
        name=$2
        sub(/^\*/, "", name)
        if (NF!=2 || length($1)!=64 || $1 !~ /^[0-9a-fA-F]+$/ ||
            !(name in expected) || seen[name]++) bad=1
      }
      END { if (bad || NR!=4) exit 1 }
    ' SHA256SUMS
    case "$(uname -s)" in
      Linux) sha256sum -c SHA256SUMS ;;
      Darwin) shasum -a 256 -c SHA256SUMS ;;
      *) echo "Use Linux or macOS for checksum verification" >&2; exit 1 ;;
    esac
    file mcp-lens-*
  ) | tee "$evidence/$tag-checksums.txt"
}
verify_native_assets "$rc" "$evidence/$rc-assets"
```

All four filenames must print OK in the checksum step, and `file` must
identify the expected ELF or Mach-O architecture. Review these outputs.
On each available native host, after independently verifying the
downloaded binary, run the corresponding file. Repeat for each target
using native workers if available; the matrix's native smoke checks for
all four targets are mandatory even when local hardware is limited.

```bash
case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) target=x86_64-unknown-linux-gnu ;;
  Linux-aarch64|Linux-arm64) target=aarch64-unknown-linux-gnu ;;
  Darwin-x86_64) target=x86_64-apple-darwin ;;
  Darwin-arm64) target=aarch64-apple-darwin ;;
  *) echo "Unsupported host" >&2; exit 1 ;;
esac
bin="$evidence/$rc-assets/mcp-lens-$target"
chmod +x "$bin"
test "$("$bin" --version)" = "mcp-lens-gateway $version"
"$bin" healthcheck --help
```

The checksum manifest verifies download integrity, not independently
signed provenance. Do not treat SHA256SUMS as a signature or execute a
binary with an unverified checksum.

## 4. Verify the candidate image from GHCR

Use the **tagged image pulled from the registry**, not a local source
build. If public distribution is intended, the owner must make the GHCR
package public and confirm anonymous pull access. Do not assume a public
source repo makes the first package public. Ensure the manifest contains
both required platforms and record its digest.

```bash
verify_image_index() {
  local tag=$1 image
  image=ghcr.io/reyanshdixit/mcp-lens:$tag
  docker buildx imagetools inspect "$image" | tee "$evidence/$tag-image.txt"
  docker buildx imagetools inspect --raw "$image" |
    tee "$evidence/$tag-image-index.json" |
    jq -e '
      any(.manifests[]?; .platform.os == "linux" and .platform.architecture == "amd64") and
      any(.manifests[]?; .platform.os == "linux" and .platform.architecture == "arm64")'
}
verify_image_index "$rc"
```

For each platform on a compatible native worker (or tested emulation),
run the following. If using two different machines, copy the exact release
SHA, tag, evidence instructions and these functions to each machine, then
run only the matching platform command and bring back its evidence. If the local Docker engine lacks platform inspect
support, upgrade it rather than accidentally inspecting the wrong image.

```bash
verify_container_platform() {
  local tag=$1 platform=$2 image size
  image=ghcr.io/reyanshdixit/mcp-lens:$tag
  docker pull --platform "$platform" "$image"
  size=$(docker image inspect --platform "$platform" --format '{{.Size}}' "$image")
  [[ "$size" =~ ^[0-9]+$ ]] && test "$size" -gt 0 &&
    test "$size" -lt 100000000 || return 1
  printf '%s: %s bytes\n' "$platform" "$size" |
    tee "$evidence/$tag-${platform#linux/}-size.txt"
  test "$(docker image inspect --platform "$platform" --format '{{.Config.User}}' "$image")" = "65532:65532"
  scripts/docker-smoke.sh "$image" "$platform" |
    tee "$evidence/$tag-${platform#linux/}-smoke.txt"
}
verify_container_platform "$rc" linux/amd64
verify_container_platform "$rc" linux/arm64
```

The smoke script creates an isolated network, starts the supplied mock HTTP
MCP server in a Python sidecar and launches the exact pulled image with
a loopback-only host port. It checks /healthz, /readyz with at least one
enabled downstream reporting up, and invokes the in-container healthcheck:

```bash
docker exec "$gateway" /usr/local/bin/mcp-lens-gateway healthcheck
```

Here `gateway` is the running container name created inside
`scripts/docker-smoke.sh`; that script executes this exact command before
cleaning up. For an already-running manual test container named
`mcp-lens-rc-smoke`, the equivalent command is
`docker exec mcp-lens-rc-smoke mcp-lens-gateway healthcheck`.
Do not run a standalone healthcheck container: without a running
gateway, connection failure is expected. No real tenant data, secrets
or production network are used during smoke verification.

Do not invoke platform commands on a machine incapable of running that
architecture; use the matching native worker instead. Both platform checks must report
`/healthz, /readyz (downstream up), and binary healthcheck: PASS`.
Record the actual platform-specific sizes (<100,000,000 bytes) and
successful smoke outputs. If only one platform can be executed locally,
perform the other on a native worker and retain its evidence before
continuing; do not silently skip it.

## 5. Stable release approval and publication

**[HUMAN ACTION REQUIRED]**. Promotion is prohibited until all of the
following are verified and recorded in a release issue/PR or separate
release record:

- The exact main commit SHA and its successful CI and Docker workflow runs.
- Successful Release workflow for the matching RC at that SHA, with
  all native jobs and Docker smoke checks successful.
- Five expected Release assets, four valid SHA256 entries, native
  CLI checks, both registry image architectures, sizes and smoke results.
- Candidate published as prerelease, stable/RC tag names correct,
  package visible to intended users, no security or release blockers.
- Human sign-off. A workflow success alone is not this human approval.

Confirm that the reviewed SHA is still the release checkout's main head,
that the RC still points to it, and that the latest applicable main runs
remain successful. If main changed, choose the new merged commit and
perform the entire gate with the next unused RC number. If any RC
fails, stop; see [rollback and withdrawal](rollback.md).

```bash
test -z "$(git status --porcelain)"
git fetch origin refs/heads/main:refs/remotes/origin/main
test "$sha" = "$(git rev-parse HEAD)"
test "$sha" = "$(git rev-parse origin/main)"
test "$sha" = "$(git ls-remote --tags origin "refs/tags/$rc" | cut -f1)"
check_main_run ci.yml
check_main_run docker-verify.yml
assert_unused_tag "$stable"
# Human: proceed only after completing the sign-off checklist above.
git tag "$stable" "$sha"
git push origin "refs/tags/$stable"
```

After the tag push, stable publication is also a gate; the workflow
rebuilds native binaries and images from the same SHA, so the stable
artifacts are not presumed byte-identical to the RC artifacts. Wait for
the exact stable run and repeat the independent asset and image checks
using the stable tag.

```bash
stable_run=$(find_release_run "$stable")
gh run watch "$stable_run" -R "$repo" --exit-status
gh run view "$stable_run" -R "$repo" --json headSha,headBranch,status,conclusion,jobs,url |
  tee "$evidence/stable-run.json" |
  jq -e --arg sha "$sha" --arg tag "$stable" '
    .headSha == $sha and .headBranch == $tag and
    .status == "completed" and .conclusion == "success" and
    ([.jobs[] | select(.conclusion != "success")] | length == 0)'
gh release view "$stable" -R "$repo" --json tagName,isPrerelease,isDraft,assets,url |
  tee "$evidence/stable-release.json" |
  jq -e --arg tag "$stable" '.tagName == $tag and (.isPrerelease | not) and (.isDraft | not)'
test "$sha" = "$(git ls-remote --tags origin "refs/tags/$stable" | cut -f1)"
verify_native_assets "$stable" "$evidence/$stable-assets"
verify_image_index "$stable"
verify_container_platform "$stable" linux/amd64
verify_container_platform "$stable" linux/arm64
docker buildx imagetools inspect ghcr.io/reyanshdixit/mcp-lens:latest |
  tee "$evidence/latest-image.txt"
stable_digest=$(awk '$1=="Digest:" {print $2; exit}' "$evidence/$stable-image.txt")
latest_digest=$(awk '$1=="Digest:" {print $2; exit}' "$evidence/latest-image.txt")
[[ "$stable_digest" =~ ^sha256:[0-9a-f]{64}$ ]]
test "$stable_digest" = "$latest_digest"
```

The same platform-specific checks above save stable evidence separately;
on separate native workers execute the corresponding platform command and
collect both outputs.
Run the stable binary's native CLI check as well, using
`bin="$evidence/$stable-assets/mcp-lens-$target"` and the commands in section 3.
Verify the Release UI shows the four binaries and SHA256SUMS, the GHCR
package enables intended consumers to pull both architectures, and the
latest image alias matches the stable image index. Only then announce
stable. If post-publication checks fail, follow the withdrawal runbook;
do not move, delete or overwrite the published version.

## References

- [GitHub CLI workflow watch](https://cli.github.com/manual/gh_run_watch)
- [GitHub CLI release download](https://cli.github.com/manual/gh_release_download)
- [GitHub Container registry](https://docs.github.com/en/packages/working-with-a-github-packages-registry/working-with-the-container-registry)
- [Semantic Versioning](https://semver.org/spec/v2.0.0.html)
