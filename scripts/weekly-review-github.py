"""Read-only public GitHub review endpoints; requires Python 3.11 or newer."""

import json
import re
import sys
import tomllib
from datetime import datetime, timedelta, timezone
from pathlib import Path
from urllib.error import URLError
from urllib.parse import urlencode, urlsplit
from urllib.request import Request, urlopen

API = "https://api.github.com"


def fetch_page(request):
    for attempt in range(2):
        try:
            with urlopen(request, timeout=20) as response:
                return json.load(response), response.headers.get("Link", "")
        except (TimeoutError, URLError) as error:
            reason = error.reason if isinstance(error, URLError) else error
            if attempt or not isinstance(reason, TimeoutError):
                raise
            print("GitHub request timed out; retrying once.", file=sys.stderr)


def rows(path, **params):
    """Yield all items, including cursor-paginated global advisory results."""
    url = f"{API}{path}?{urlencode(params)}"
    seen = set()
    while url:
        target = urlsplit(url)
        if (target.scheme, target.netloc, target.path) != ("https", "api.github.com", path):
            raise ValueError("unexpected GitHub pagination target")
        if url in seen:
            raise ValueError("GitHub repeated a pagination cursor")
        seen.add(url)
        request = Request(url, headers={
            "Accept": "application/vnd.github+json",
            "User-Agent": "mcp-lens-weekly-review",
            "X-GitHub-Api-Version": "2022-11-28",
        })
        data, link = fetch_page(request)
        if not isinstance(data, list) or not all(isinstance(item, dict) for item in data):
            raise ValueError("expected a GitHub JSON array of objects")
        yield from data
        match = re.search(r'<([^>]+)>;\s*rel="next"', link)
        url = match[1] if match else ""


def show_threads(repo, view):
    count = 0
    for item in rows(f"/repos/{repo}/{view}", state="open", per_page=100):
        if view == "issues" and "pull_request" in item:
            continue
        if view == "pulls" and item["user"]["login"].lower() != "dependabot[bot]":
            continue
        print(f'#{item["number"]} {safe(item["title"])} {safe(item["html_url"])}')
        count += 1
        if view == "issues" and count == 50:
            break
    if not count:
        print("None.")


def safe(value):
    return "".join(character if character.isprintable() else " " for character in value)


def show_advisories():
    with Path("Cargo.lock").open("rb") as lock:
        packages = tomllib.load(lock)["package"]
    versions = {}
    for package in packages:
        if package.get("source") in (
            "registry+https://github.com/rust-lang/crates.io-index",
            "sparse+https://index.crates.io/",
        ):
            versions.setdefault(package["name"], set()).add(package["version"])
    if not versions:
        raise ValueError("no crates.io packages found in Cargo.lock")
    since = (datetime.now(timezone.utc).date() - timedelta(days=7)).isoformat()
    print(f"Reviewed GitHub advisories modified since {since} UTC, matched by crates.io package name.")
    print("Version ranges are shown for review; cargo audit checks affected locked versions.")
    count = 0
    for item in rows("/advisories", ecosystem="rust", type="reviewed",
                     is_withdrawn="false", modified=f">={since}", per_page=100):
        for entry in item["vulnerabilities"]:
            package = entry["package"]
            name = package["name"]
            if package["ecosystem"] != "rust" or name not in versions:
                continue
            locked = ", ".join(sorted(versions[name]))
            affected = safe(entry["vulnerable_version_range"] or "not specified")
            print(f'{safe(item["ghsa_id"])} {safe(name)} (locked: {locked}; affected: {affected}) '
                  f'{safe(item["html_url"])}')
            count += 1
    if not count:
        print("No package-name matches.")


def main():
    view, repo = sys.argv[1:]
    if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repo):
        raise ValueError("expected GitHub owner/repo")
    if view == "advisories":
        show_advisories()
    elif view in ("pulls", "issues"):
        show_threads(repo, view)
    else:
        raise ValueError(f"unknown review view: {view}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError) as error:
        print(f"GitHub review unavailable: {error}", file=sys.stderr)
        sys.exit(1)
