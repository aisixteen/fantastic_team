# team-agentic-resources selftest

> scopes: kernel, bundles
> requires: `cargo build --release --bin fantastic_kernel`
> out-of-scope: a live model — the bundles are exercised against any bundle

> Moved from fantastic (team#245) as it was there: the steps use fantastic's one-shot
> CLI. In team the bundle runs inside `fantastic_team` (registered by `register_team`,
> no env var needed); send the same verbs with
> `fantastic_team send '{"target": "<id>", "payload": {"type": "<verb>", ...}}'`.

A generic bundles registry. A card is a meta bundle (`.fantastic/bundles/<name>/bundle.yaml`:
a `base`, no program, `record.post_system_prompt` and `record.can`). One-shot CLI: `fantastic <id> <verb> [k=v ...]`; JSON-valued
args are coerced.

## Pre-flight

All test state lives under `/tmp/ar_test/`.

```bash
rm -rf /tmp/ar_test && mkdir -p /tmp/ar_test/.fantastic/bundles/writer && cd /tmp/ar_test
FANTASTIC=/path/to/rust/target/release/fantastic_kernel
cat > .fantastic/bundles/writer/bundle.yaml <<'BUNDLE'
base: scheduler.tools
sentence: Writes the first draft of a text.
record:
  post_system_prompt: You write clearly and briefly.
BUNDLE
AR=$($FANTASTIC kernel_state create_agent handler_module=agentic_resources.tools | jq -r .id)
```

## Tests

### Test 1: the kernel lists the bundles the caller may create (none is built in)

The list is the base's filtered `reflect`, not a verb of the registry, asked of the root (the
operator is ungated):

```bash
$FANTASTIC kernel_state reflect bundles=all tree=none | jq -e '[.bundles[].name] | index("writer") != null'
```

### Test 2: the kernel's reflect shows a bundle's own card; an unknown name lists nothing

```bash
$FANTASTIC kernel_state reflect bundles=all tree=none 'bundle_names=["writer"]' | jq -e '.bundles[0].record.post_system_prompt == "You write clearly and briefly."'
$FANTASTIC kernel_state reflect bundles=all tree=none 'bundle_names=["ghost"]' | jq -e '.bundles | length == 0'
```

### Test 3: create makes an agent on the bundle and the root's reflect lists it

```bash
$FANTASTIC $AR create bundle=writer provider=prov model=m | jq -e '.id'
$FANTASTIC kernel_state reflect tree=ids 'handler_modules=["writer"]' | jq -e '.tree | length == 1'
```

### Test 4: nothing is cleaned up on done; delete is the only way out

```bash
$FANTASTIC kernel_state reflect tree=ids 'handler_modules=["writer"]' | jq -e '.tree | length == 1'
```

## Cleanup

```bash
$FANTASTIC kernel_state delete_agent id=$AR
rm -rf /tmp/ar_test
```

## Summary table

| Test | Pass / Fail | Notes |
|---|---|---|
| 1. reflect lists the bundle | | |
| 2. reflect card / unknown name | | |
| 3. create and the root's reflect | | |
| 4. the tree keeps finished | | |
