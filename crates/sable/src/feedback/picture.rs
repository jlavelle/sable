//! A picture of this window from Sway. Another window over it is not in the picture.
use std::{
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};

/// The window waits this long, so that the picture shows it before the review bar opens.
const LONGEST_WAIT: Duration = Duration::from_millis(600);

pub(crate) fn of_this_window() -> Option<Vec<u8>> {
    std::env::var_os("SWAYSOCK")?;
    let (send, taken) = mpsc::channel();
    std::thread::spawn(move || send.send(take()));
    taken.recv_timeout(LONGEST_WAIT).ok().flatten()
}

fn take() -> Option<Vec<u8>> {
    let tree = output("swaymsg", &["-r", "-t", "get_tree"])?;
    let tree = serde_json::from_slice(&tree).ok()?;
    let window = window_of(&tree, std::process::id())?;
    output("grim", &["-T", window, "-"]).filter(|png| png.starts_with(b"\x89PNG"))
}

fn window_of(node: &serde_json::Value, pid: u32) -> Option<&str> {
    let id = node["foreign_toplevel_identifier"].as_str();
    if node["pid"] == pid && id.is_some() {
        return id;
    }
    let children = ["nodes", "floating_nodes"]
        .into_iter()
        .filter_map(|kind| node[kind].as_array());
    children.flatten().find_map(|child| window_of(child, pid))
}

fn output(program: &str, args: &[&str]) -> Option<Vec<u8>> {
    let mut command = Command::new(program);
    let done = command.args(args).stderr(Stdio::null()).output().ok()?;
    done.status.success().then_some(done.stdout)
}

#[cfg(test)]
mod tests {
    use super::window_of;
    use serde_json::json;

    #[test]
    fn the_window_of_this_process_is_found_among_tabs_and_floating_windows() {
        let window = |pid: u32, id: &str| json!({"pid": pid, "foreign_toplevel_identifier": id});
        let tree = json!({"nodes": [
            {"nodes": [window(1, "one")], "floating_nodes": [{"nodes": [window(2, "two")]}]},
        ]});
        assert_eq!(window_of(&tree, 2), Some("two"));
        assert_eq!(window_of(&tree, 3), None);
        assert_eq!(window_of(&json!({"pid": 3}), 3), None);
    }
}
