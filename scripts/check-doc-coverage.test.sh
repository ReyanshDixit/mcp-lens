#!/usr/bin/env bash
set -euo pipefail
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
checker="$script_dir/check-doc-coverage.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
config="$tmp/crates/mcp-lens-gateway/src/config.rs"
mkdir -p "$(dirname "$config")"
cat > "$config" <<'RUST'
#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub listener: Listener,
    pub servers: Vec<Server>,
    pub pricing: Vec<Pricing>,
    #[serde(skip)]
    pub file: Option<PathBuf>,
    #[serde(skip_deserializing)]
    legacy: Option<Server>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listener {
    pub host: String,
    // pub wrong: bool,
    /* nested comment /* pub wrong2: bool, */ */
    pub port: u16,
    pub limits: Option<Limits>,
}
pub struct Limits {
    pub max: u32,
}
pub struct Server {
    #[serde(default = "enabled")]
    pub enabled: bool,
    pub name: String,
}
pub struct Pricing {
    pub cost_micro_cents: Option<i64>,
}
RUST
cat > "$tmp/README.md" <<'MARKDOWN'
### Complete configuration reference

| TOML key | Environment override | Default | Validation / meaning |
| --- | --- | --- | --- |
| `listener.host` | None | Unset | Host. |
| `listener.port` | None | Unset | Port. |
| `listener.limits.max` | None | Unset | Max. |

**Downstream array** (`[[servers]]`):

| Key | Environment override | Default | Validation / meaning |
| --- | --- | --- | --- |
| `name` | None | Required | Name. |
| `enabled` | None | true | Enabled. |

**Pricing array** (`[[pricing]]`):

| Key | Environment override | Default | Validation / meaning |
| --- | --- | --- | --- |
| `cost_micro_cents` | None | Unset | Price. |

### Unrelated prose
`listener.new_key` is only mentioned here.
MARKDOWN
cp "$config" "$tmp/config.original"
cp "$tmp/README.md" "$tmp/README.original"
expect_failure() {
    local expected="$1"
    if "$checker" --root "$tmp" > "$tmp/result" 2>&1; then
        printf 'Unexpected config coverage success: %s\n' "$expected" >&2
        exit 1
    fi
    grep -F "$expected" "$tmp/result"
}
"$checker" --root "$tmp"
printf 'Nested fields, commented fields and skipped runtime fields: PASS\n'
[[ "$("$checker" --list-fields "$config")" == $'listener.host\nlistener.limits.max\nlistener.port\npricing.cost_micro_cents\nservers.enabled\nservers.name' ]]
"$checker" --list-field-types "$config" > "$tmp/types"
grep -Fx $'servers\tVec<Server>' "$tmp/types"
grep -Fx $'listener.port\tu16' "$tmp/types"

# Add a field that is mentioned in prose but lacks its exact table row.
sed '/    pub port: u16,/a\    pub new_key: Option<String>,' "$tmp/config.original" > "$config"
expect_failure 'Undocumented configuration keys: listener.new_key'
sed '/| `listener.port` /a\| `listener.new_key` | None | Unset | Added key. |' "$tmp/README.original" > "$tmp/README.md"
"$checker" --root "$tmp"
printf 'Add field and matching table row: PASS\n'

# A documented key must not become stale after its field is removed.
sed '/    pub port: u16,/d' "$tmp/config.original" > "$config"
cp "$tmp/README.original" "$tmp/README.md"
expect_failure 'Removed or unknown configuration keys still documented: listener.port'

# A substring in prose or the wrong table cannot cover a missing key.
cp "$tmp/config.original" "$config"
sed '/| `listener.port` /d' "$tmp/README.original" > "$tmp/README.md"
printf '\nPort description: `listener.port`.\n' >> "$tmp/README.md"
expect_failure 'Undocumented configuration keys: listener.port'
sed 's/`listener.port`/`listener.port_suffix`/' "$tmp/README.original" > "$tmp/README.md"
expect_failure 'Undocumented configuration keys: listener.port'
grep -F 'Removed or unknown configuration keys still documented: listener.port_suffix' "$tmp/result"

# A Serde rename changes the public spelling; refuse unsupported attributes.
cp "$tmp/README.original" "$tmp/README.md"
sed '/    pub port: u16,/i\    #[serde(rename = "different")]' "$tmp/config.original" > "$config"
expect_failure 'Unsupported Serde field attribute'
sed 's/pub port: u16/pub port: u32/' "$tmp/config.original" > "$config"
"$checker" --list-field-types "$config" > "$tmp/types.changed"
grep -Fx $'listener.port\tu32' "$tmp/types.changed"
printf 'Type listing detects changed field type: PASS\n'
printf 'Config documentation coverage fixtures: PASS\n'
