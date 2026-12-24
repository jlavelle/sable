# sable-drive and headless Sway

`--check` validates structure. The app parses keys. `Enter` and `enter` work. `G` differs from `g`.

```sh
nix develop -c cargo build -p sable-demo --example settings
nix develop -c ./scripts/sable-drive --example settings --check
nix develop -c ./scripts/headless-sway ./scripts/sable-drive \
  --example settings --arg=--manual --resolution 400x520 --out screenshots/replay
```

`--example NAME` supplies `target/debug/examples/NAME`, app ID `sable-NAME` and `scripts/NAME-scenario.json`. For another build or app, pass `--bin PATH --app-id ID --scenario FILE --out DIR`. Repeat with `--light` in a fresh directory.

```json
[
  {"name":"draft","keys":"enter 0 shift-c 1 0 escape escape ,",
   "expect":{"local_commands":{"s":"Save Basel","f":null},"app":{"basel.draft.at":"07:08"}}},
  {"name":"submit","keys":"s","expect":{"focused_id":"basel:cancel","local_commands":null,
   "regions_in_view":["progress"],"app":{"basel.phase":"saving","basel.saved.at":"07:13"}}}
]
```

- Order is `run` (trusted argv), gesture, `keys`, `hint_for`, `after_hint_keys`, `wait_app`, `expect`. `{"hint_for":"name","after_hint_keys":"a"}` enters a field and types a. `"activate":false` only focuses. `wait_app` polls app paths. Assert `viewport` on resize and `zoom_percent` after `ctrl-+`.
- Use one gesture per step in `scripts/headless-sway`. Points are fully visible IDs or logical coordinates. Try `"click_at":"save"`, `"double_click_at":[170,296]`, `"drag":[[12,149],[211,148],[58,174]]` or `"wheel":{"at":[135,184],"steps":-8}` (negative up).
- For a real clipboard check, use `wtype -s 120 -M ctrl -k c -m ctrl -s 140` in `run`, then compare `wl-paste --no-newline` bytes. A socket yank can miss Wayland.
- Check `mode_badge`. Try `$` for end of line. Change one digit and verify the test fails. Check labels by key in `local_commands` or by ID in `active_hints`. `null` requires absence. `local_commands:null` requires a closed guide.
- `targets_in_view` and `regions_in_view` check whole blocks against clips. `targets_include` accepts visible prefixes. `table_rows` counts all matches. Inspect the PNG for overflow.
- `report.json` updates after each step. Check the exit code. Add `--report-targets` for geometry and hints. Repeat `--report-app PATH` for app fields or `--report-region NAME` for bounds. For live counts, read the PNG or use `h.region_text(name)`. Keep private text out.

See [tests](testing.md), [Settings](settings.md) and [review](review.md).
