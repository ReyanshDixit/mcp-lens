# Security policy

## Reporting a vulnerability

Please report suspected vulnerabilities privately rather than opening a
public issue. Private vulnerability reporting is enabled for this
repository. Use GitHub's [Report a vulnerability](https://github.com/ReyanshDixit/mcp-lens/security/advisories/new)
form, which sends a private report to the maintainers. You can also open the
repository's Security tab and select Report a vulnerability. If the form
is unavailable, request a private reporting channel from a maintainer
without disclosing exploit details or sensitive information publicly.

Include the affected version or commit, a minimal reproducible example,
the security impact, and any relevant non-sensitive diagnostics. Remove
credentials, caller identity information, database contents, and other
secrets from reports. Avoid testing against systems you do not own or
have permission to test.

The maintainers will assess reports and coordinate responsible disclosure.
No response-time or remediation-time guarantee is made.

## Deployment precautions

mcp-lens is not an authentication or authorization boundary. Run it behind
an authenticated TLS reverse proxy, restrict access to the MCP and operator
endpoints, and use trusted downstream servers and annotations. Protect
database files, configuration and logs from unauthorized access. Review
stdio downstream packages, skill files and scripts before installing or
executing them; unexpected install-time downloads are a warning sign. Pin
trusted sources and run with least privilege. The gateway does not sandbox
or audit those installs. See the
[README](README.md) for deployment guidance and known limitations.

## Supported release versions

Release candidates are verification artifacts, not stable supported
production releases. Only use stable releases that have completed the
release verification process. See [VERSIONING.md](VERSIONING.md) and the
[release runbook](docs/release-runbook.md).
