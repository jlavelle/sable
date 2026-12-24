# Independent drafts and delayed saves

In the Sable repo, run `nix develop -c cargo run -p sable-demo --example settings -- --manual`. See `crates/sable-demo/examples/settings.rs`. Edit one reminder, save with `,s` and open the other. Finish the first request with `,e` or fail it with `,f`. These commands target the open pending trip first, then the other one. Omit `--manual` for automatic success after six seconds. This demo writes only to memory.

**Which record?** Keep the open key separate from focus. Give each `ui.choice_card(id, title, detail, selected, badge, msg)` a unique ID. Show the saved value in the detail and the operation beside its owner. Put the live preview beside Save. Name the subject in the [local command](modes.md) and bind its key in the message.

**Which edit?** Use `ui.vim_editor` with a record-scoped ID. Route its final callback by the captured key even if navigation unmounts it. Derive Preview, Draft and Save from the same live values. Show Retry only while they still match the failed draft. Validate in `update`. Lock the submitted draft until completion, or snapshot it and track later changes separately.

**Which attempt?** Give each [worker](api.md) a key containing the record and a fresh request number. Match both on reply. Clear the pending number on cancellation or completion. Preserve the previous save for Undo while a new draft is dirty. Offer Undo again after a full revert.

```rust
#[derive(Default)]
struct Job { saved: u8, draft: u8, pending: Option<u64> }

fn reply(job: &mut Job, attempt: u64, ok: bool) {
    if job.pending != Some(attempt) { return; }
    job.pending = None;
    if ok { job.saved = job.draft; }
}

let mut jobs = [
    Job { saved: 2, draft: 5, pending: Some(8) },
    Job { saved: 4, draft: 6, pending: Some(9) },
];
reply(&mut jobs[0], 7, true);
assert_eq!(jobs[0].pending, Some(8));
reply(&mut jobs[1], 9, true);
reply(&mut jobs[0], 8, false);
reply(&mut jobs[0], 8, true);
assert_eq!((jobs[0].saved, jobs[0].draft, jobs[1].saved), (2, 5, 6));
```

In the [harness](testing.md), inject a reply between the two keys of a command, during Insert and under a picker. Compare both records, `h.target_label("basel:save")`, the visible preview and focus. Also run the real worker with [`wait_app`](driver.md). A simulated cancellation cannot roll back an external write.
