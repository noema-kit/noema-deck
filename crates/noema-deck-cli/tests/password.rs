//! `ssh` asks this program, started again, for a host's password, and is
//! answered from the Keychain, and only when a password is what it asks for.

use std::{fs, os::unix::fs::PermissionsExt, process::Command};

use anyhow::Result;

#[test]
fn ssh_is_answered_with_a_hosts_password_and_nothing_else() -> Result<()> {
    // The Keychain's stand-in, which keeps one password: `open sesame`, as hex.
    let room = tempfile::tempdir()?;
    let keychain = room.path().join("security");
    fs::write(&keychain, include_str!("../../../scripts/stand-ins/security"))?;
    fs::set_permissions(&keychain, fs::Permissions::from_mode(0o755))?;
    fs::create_dir(room.path().join("kept"))?;
    fs::write(room.path().join("kept/Vault"), "6f70656e20736573616d65")?;
    let asked = |host: &str, question: &str| {
        Command::new(env!("CARGO_BIN_EXE_noema-deck-cli"))
            .arg(question)
            .env("NOEMA_DECK_ASKED", host)
            .env("NOEMA_DECK_SECURITY", &keychain)
            .output()
    };

    let answer = asked("Vault", "me@vault.example's password: ")?;
    assert!(answer.status.success());
    assert_eq!(String::from_utf8_lossy(&answer.stdout), "open sesame\n");
    // A host with no password kept, and a question that is not for one, get no answer.
    for (host, question) in [
        ("Other", "me@other's password: "),
        ("Vault", "Enter passphrase for key '/Users/me/.ssh/id_ed25519': "),
        ("Vault", "Are you sure you want to continue connecting (yes/no/[fingerprint])? "),
    ] {
        let answer = asked(host, question)?;
        assert!(!answer.status.success() && answer.stdout.is_empty(), "{question:?} was answered");
    }
    Ok(())
}
