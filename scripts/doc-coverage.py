#!/usr/bin/env python3
"""Check documented public configuration and Axum routes without building Rust.

This intentionally supports the repository's named-field Serde structs and
literal Axum route registrations, including its two configured MCP patterns.
Unsupported schema attributes or route expressions fail closed, not silently.
"""
import argparse
import json
import re
import sys
from pathlib import Path

CONFIG = Path("crates/mcp-lens-gateway/src/config.rs")
GATEWAY = Path("crates/mcp-lens-gateway/src")
ROUTES = [
    GATEWAY / "main.rs",
    GATEWAY / "routing.rs",
    GATEWAY / "operational.rs",
    Path("crates/mcp-lens-ui/src/lib.rs"),
]
IDENTIFIER = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
KEY = re.compile(r"[A-Za-z_][A-Za-z0-9_]*(?:\.[A-Za-z_][A-Za-z0-9_]*)*")
TOKEN = re.compile(
    r'r(?P<hash>\#*)".*?"(?P=hash)|"(?:\\.|[^"\\])*"|'
    r"'(?:\\.|[^'\\])'|[A-Za-z_][A-Za-z0-9_]*|\S",
    re.S,
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def tokens(source):
    """Skip Rust comments while preserving string literals as single tokens."""
    result = []
    pos = 0
    while pos < len(source):
        if source[pos].isspace():
            pos += 1
        elif source.startswith("//", pos):
            end = source.find("\n", pos)
            pos = len(source) if end == -1 else end + 1
        elif source.startswith("/*", pos):
            depth = 1
            pos += 2
            while depth and pos < len(source):
                if source.startswith("/*", pos):
                    depth += 1
                    pos += 2
                elif source.startswith("*/", pos):
                    depth -= 1
                    pos += 2
                else:
                    pos += 1
            require(not depth, "Unterminated Rust block comment")
        else:
            match = TOKEN.match(source, pos)
            require(match is not None, f"Cannot tokenize Rust near offset {pos}")
            require(match.group() != '"', f"Unsupported Rust string near offset {pos}")
            result.append(match.group())
            pos = match.end()
    return result


def matching(items, start, opening, closing):
    require(items[start] == opening, f"Expected {opening}")
    depth = 0
    for index in range(start, len(items)):
        if items[index] == opening:
            depth += 1
        elif items[index] == closing:
            depth -= 1
            if depth == 0:
                return index
    raise ValueError(f"Unbalanced Rust delimiter {opening}")


def structs(items):
    result = {}
    for i in range(len(items) - 3):
        if items[i] != "struct" or not IDENTIFIER.fullmatch(items[i + 1]):
            continue
        name = items[i + 1]
        if i == 0 or items[i - 1] != "pub":
            continue
        require(items[i + 2] == "{", f"Unsupported public struct declaration: {name}")
        end = matching(items, i + 2, "{", "}")
        require(name not in result, f"Duplicate struct: {name}")
        # Validate preceding serde container attributes, refusing renamed,
        # flattened or custom-deserialized schemas rather than guessing keys.
        attr_end = i - 2
        while attr_end >= 0 and items[attr_end] == "]":
            start = attr_end - 1
            depth = 1
            while start >= 0:
                if items[start] == "]":
                    depth += 1
                if items[start] == "[":
                    depth -= 1
                    if not depth:
                        break
                start -= 1
            require(start > 0 and items[start - 1] == "#", f"Unsupported container attribute: {name}")
            attr = items[start + 1:attr_end]
            if attr and attr[0] == "serde":
                require(attr in [
                    ["serde", "(", "default", ",", "deny_unknown_fields", ")"],
                    ["serde", "(", "deny_unknown_fields", ")"],
                    ["serde", "(", "default", ")"],
                    ["serde", "(", "deny_unknown_fields", ",", "default", ")"],
                ], f"Unsupported Serde container attribute on {name}: {' '.join(attr)}")
            elif attr and attr[0] in {"cfg", "cfg_attr"}:
                raise ValueError(f"Conditional public configuration struct: {name}")
            attr_end = start - 2
        result[name] = items[i + 3:end]
    return result


def config_fields(path, include_containers=False):
    definitions = structs(tokens(path.read_text()))
    require("Config" in definitions, f"No public Config struct in {path}")
    scalars = {"String", "bool", "u8", "u16", "u32", "u64", "u128",
               "usize", "i8", "i16", "i32", "i64", "i128", "isize",
               "f32", "f64"}

    def descend(name, prefix, seen):
        require(name not in seen, f"Recursive configuration struct {name}")
        body = definitions[name]
        index = 0
        found = {}
        while index < len(body):
            attrs = []
            while index + 1 < len(body) and body[index:index + 2] == ["#", "["]:
                end = matching(body, index + 1, "[", "]")
                attrs.append(body[index + 2:end])
                index = end + 1
            # Public TOML fields are the coverage surface. Config.file and
            # Config.legacy_server are runtime-only via #[serde(skip)].
            skip = False
            for attr in attrs:
                if attr in (["serde", "(", "skip", ")"],
                            ["serde", "(", "skip_deserializing", ")"]):
                    skip = True
                elif attr and attr[0] == "serde":
                    require(
                        attr == ["serde", "(", "default", ")"]
                        or (len(attr) == 6 and attr[:4] == ["serde", "(", "default", "="]
                            and attr[-1] == ")" and attr[4].startswith('"')),
                        f"Unsupported Serde field attribute on {name}: {' '.join(attr)}",
                    )
                elif attr and attr[0] in {"cfg", "cfg_attr"}:
                    raise ValueError(f"Conditional configuration field in {name}")

            public = index < len(body) and body[index] == "pub"
            require(public or skip,
                    f"Non-public or unsupported field in {name}: review its Serde coverage")
            if public:
                index += 1
            require(index + 1 < len(body) and IDENTIFIER.fullmatch(body[index])
                    and body[index + 1] == ":", f"Unsupported field in {name}")
            field = body[index]
            index += 2
            type_start = index
            depth = 0
            while index < len(body):
                token = body[index]
                if token == "," and depth == 0:
                    break
                if token in {"<", "(", "[", "{"}:
                    depth += 1
                elif token in {">", ")", "]", "}"}:
                    depth -= 1
                require(depth >= 0, f"Unbalanced field type {name}.{field}")
                index += 1
            require(depth == 0, f"Unbalanced field type {name}.{field}")
            ty = body[type_start:index]
            index += 1
            if skip:
                continue
            key = f"{prefix}.{field}" if prefix else field
            original_type = "".join(ty)
            while len(ty) >= 4 and ty[0] in {"Option", "Vec", "Box"} and ty[1] == "<" and ty[-1] == ">":
                ty = ty[2:-1]
            require(len(ty) == 1, f"Unsupported field type {key}: {' '.join(ty)}")
            if ty[0] in definitions:
                keys = descend(ty[0], key, seen | {name})
                if include_containers:
                    keys[key] = original_type
            else:
                require(ty[0] in scalars, f"Unknown configuration type {ty[0]} for {key}; update checker")
                keys = {key: original_type}
            require(not (found.keys() & keys.keys()), f"Duplicate configuration key {key}")
            found.update(keys)
        require(found, f"No deserializable configuration keys in {name}")
        return found

    return descend("Config", "", set())


def documented_config(readme):
    section = re.search(
        r"^### Complete configuration reference\s*\n(.*?)(?=^### |\Z)",
        readme, re.M | re.S,
    )
    require(section, "README missing Complete configuration reference section")
    prefix = ""
    keys = set()
    started = False
    for line in section.group(1).splitlines():
        if line.startswith("**Downstream array**"):
            prefix = "servers."
            started = False
        elif line.startswith("**Pricing array**"):
            prefix = "pricing."
            started = False
        elif re.match(r"^\|\s*(?:TOML key|Key)\s*\|", line):
            started = True
        elif started and line.startswith("|"):
            first = line.split("|")[1].strip()
            if re.fullmatch(r":?-+:?", first):
                continue
            match = re.fullmatch(r"`([^\x60]+)`", first)
            require(match and KEY.fullmatch(match.group(1)), f"Invalid configuration table row: {first}")
            key = prefix + match.group(1)
            require(key not in keys, f"Duplicate documented configuration key: {key}")
            keys.add(key)
        elif started and line.strip():
            started = False
    require(keys, "README configuration table contains no key rows")
    return keys


def mcp_default(path):
    items = tokens(path.read_text())
    pattern = ["impl", "Default", "for", "Listener", "{"]
    matches = [i for i in range(len(items)) if items[i:i + len(pattern)] == pattern]
    require(len(matches) == 1, "Cannot locate unique Listener default implementation")
    start = matches[0] + len(pattern) - 1
    end = matching(items, start, "{", "}")
    values = [items[i + 2] for i in range(start, end - 2)
              if items[i:i + 2] == ["mcp_path", ":"]]
    require(len(values) == 1 and values[0].startswith('"'), "Unsupported Listener.mcp_path default")
    base = json.loads(values[0])
    require(isinstance(base, str) and base.startswith("/") and not base.endswith("/"),
            "Invalid default MCP base path")
    return base


def endpoints(root):
    base = mcp_default(root / CONFIG)
    paths = set()
    required_dynamic = {base, base + "/{server}"}
    seen_dynamic = set()
    for path in ROUTES:
        items = tokens((root / path).read_text())
        for i in range(len(items) - 2):
            if items[i] != "." or items[i + 2] != "(":
                continue
            method = items[i + 1]
            if method in {"route_service", "nest", "nest_service"}:
                raise ValueError(f"Unsupported route registration .{method} in {path}; update checker")
            if method != "route":
                continue
            j = i + 3
            depth = 0
            while j < len(items):
                if items[j] == "," and depth == 0:
                    break
                if items[j] in {"(", "[", "{"}:
                    depth += 1
                elif items[j] in {")", "]", "}"}:
                    depth -= 1
                require(depth >= 0, f"Malformed route registration in {path}")
                j += 1
            require(j < len(items), f"Missing route handler separator in {path}")
            arg = items[i + 3:j]
            if len(arg) == 1 and arg[0].startswith('"'):
                value = json.loads(arg[0])
            elif path == GATEWAY / "routing.rs" and arg == ["base"]:
                value = base
                seen_dynamic.add(value)
            elif path == GATEWAY / "routing.rs" and arg == [
                    "&", "format", "!", "(", '"{base}/{{server}}"', ")"]:
                value = base + "/{server}"
                seen_dynamic.add(value)
            else:
                raise ValueError(f"Unknown route path expression in {path}: {' '.join(arg)}")
            require(isinstance(value, str) and value.startswith("/") and "?" not in value,
                    f"Invalid route path in {path}: {value}")
            paths.add(value)
    require(seen_dynamic == required_dynamic, "Missing expected configurable MCP route registrations")
    require(paths, "No endpoints located")
    return paths


def documented_endpoints(readme):
    paths = set()
    in_table = False
    for line in readme.splitlines():
        if re.match(r"^\|\s*(Request\s*\|\s*Behavior|Page\s*\|\s*Use|Endpoint\s*\|\s*Semantics)\s*\|", line):
            in_table = True
        elif in_table and line.startswith("|"):
            first = line.split("|")[1]
            for match in re.findall(r"`(?:GET |POST |DELETE |ANY )?(/[^\x60\s]*)`", first):
                paths.add(match)
        elif not line.strip() or not line.startswith("|"):
            in_table = False
    require(paths, "README contains no endpoint table paths")
    return paths


def check(missing, stale, label, count):
    if missing:
        print(f"Undocumented {label}: " + ", ".join(sorted(missing)), file=sys.stderr)
    if stale:
        print(f"Removed or unknown {label} still documented: " + ", ".join(sorted(stale)), file=sys.stderr)
    if missing or stale:
        return 1
    print(f"{count} {label} covered (PASS)")
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["config", "endpoints"])
    parser.add_argument("--root", type=Path, default=Path.cwd())
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--list-fields", nargs="?", const="", metavar="CONFIG_PATH")
    group.add_argument("--list-field-types", nargs="?", const="", metavar="CONFIG_PATH")
    group.add_argument("--list-endpoints", action="store_true")
    args = parser.parse_args()
    try:
        if args.mode == "config":
            require(not args.list_endpoints, "--list-endpoints is for endpoint checker")
            explicit_path = args.list_fields or args.list_field_types
            path = Path(explicit_path) if explicit_path else args.root / CONFIG
            fields = config_fields(path, include_containers=args.list_field_types is not None)
            if args.list_field_types is not None:
                for key, kind in sorted(fields.items()):
                    print(f"{key}\t{kind}")
                return 0
            expected = set(fields)
            if args.list_fields is not None:
                print("\n".join(sorted(expected)))
                return 0
            actual = documented_config((args.root / "README.md").read_text())
            return check(expected - actual, actual - expected, "configuration keys", len(expected))
        require(args.list_fields is None and args.list_field_types is None,
                "Field listing is for configuration checker")
        expected = endpoints(args.root)
        if args.list_endpoints:
            print("\n".join(sorted(expected)))
            return 0
        actual = documented_endpoints((args.root / "README.md").read_text())
        # The request table intentionally includes examples in addition to
        # canonical routes, e.g. /mcp/local-tools and /mcp/unknown.
        return check(expected - actual, set(), "endpoint paths", len(expected))
    except (OSError, ValueError) as error:
        print(f"Documentation coverage check failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
