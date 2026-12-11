//! The web pages a pane serves: the TCP ports that its process, and
//! everything started under it, listen on, as `ps` and `lsof` tell.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    process::Command,
};

/// The ports the processes under `root` listen on, lowest first.
pub(crate) fn ports(root: u32) -> Vec<u16> {
    let parents = run("/bin/ps", &["-A", "-o", "pid=,ppid="]);
    let under = descendants(root, &parents);
    let listening = run("/usr/sbin/lsof", &["-nP", "-iTCP", "-sTCP:LISTEN", "-Fpn"]);
    let found = listeners(&listening).into_iter().filter(|(pid, _)| under.contains(pid));
    found.map(|(_, port)| port).collect::<BTreeSet<_>>().into_iter().collect()
}

/// What `program` prints, or nothing when it cannot run.
fn run(program: &str, args: &[&str]) -> String {
    let output = Command::new(program).args(args).output();
    output.map(|output| String::from_utf8_lossy(&output.stdout).into_owned()).unwrap_or_default()
}

/// `root` and every process started under it, from lines of `ps` that give a
/// process and its parent.
fn descendants(root: u32, parents: &str) -> HashSet<u32> {
    let mut children = HashMap::<u32, Vec<u32>>::new();
    for line in parents.lines() {
        let mut numbers = line.split_whitespace().filter_map(|number| number.parse().ok());
        if let (Some(pid), Some(parent)) = (numbers.next(), numbers.next()) {
            children.entry(parent).or_default().push(pid);
        }
    }
    let (mut found, mut next) = (HashSet::from([root]), vec![root]);
    while let Some(pid) = next.pop() {
        for &child in children.get(&pid).into_iter().flatten() {
            if found.insert(child) {
                next.push(child);
            }
        }
    }
    found
}

/// Each process that listens, with a port, from `lsof`'s fields: a `p` line
/// names the process, and an `n` line each address it listens on.
fn listeners(fields: &str) -> Vec<(u32, u16)> {
    let (mut pid, mut found) = (None, Vec::new());
    for line in fields.lines() {
        match line.split_at_checked(1) {
            Some(("p", number)) => pid = number.parse().ok(),
            Some(("n", address)) => {
                let port = address.rsplit(':').next().and_then(|port| port.parse().ok());
                found.extend(pid.zip(port));
            }
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn the_ports_a_process_tree_listens_on_are_found_by_its_root() {
        let parents = "  1     0\n 10     1\n 11    10\n 12    11\n 20     1\n";
        assert_eq!(descendants(10, parents), HashSet::from([10, 11, 12]));
        let fields = "p11\nf5\nn*:5173\nf6\nn[::1]:5173\np20\nf3\nn127.0.0.1:8080\n";
        assert_eq!(listeners(fields), [(11, 5173), (11, 5173), (20, 8080)]);
    }

    #[test]
    fn this_process_is_seen_to_serve_the_port_it_listens_on() -> std::io::Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        assert!(ports(std::process::id()).contains(&port));
        Ok(())
    }
}
