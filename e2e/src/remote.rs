//! THE BOX of the cli_ssh twins (#242; the owner's decision of 2026-12-02): a local Podman
//! container reached over ssh, CLEAN and TEAMLESS.
//!
//! The container is Linux with `sshd` and what the task needs: `git` and `python3` (the
//! fixture's toolchain). No fantastic, no team, no agent, no model and no key: every agent runs
//! on the host, and a worker runs its commands on the box with `ssh` from its own host exec.
//! Nothing here is a team or fantastic verb: it is the box a person would ssh into.
//!
//! - THE IMAGE (`image`): debian with those packages, its tag a hash of the image's own files, so
//!   a second run builds nothing; runs that start together build it once (`build_once`).
//! - START (`Remote::start`): a throwaway ed25519 key per run in the run folder, a container
//!   name of its own (`container_name`), the container's sshd on a 127.0.0.1 port podman picks,
//!   a login `team` that takes only that key, and an ssh config naming the box `box`
//!   (`ssh -F <config> box '<command>'`, the one form the agents are told).
//! - GATEWAY (`gateway_url`): a service of the test on the host's 127.0.0.1 (the fake forge) is
//!   reached from the container through Podman's host gateway, `host.containers.internal`; under
//!   local rootless Podman with pasta the container gets `--map-host-loopback` and the name is
//!   pinned to it (`network_args`).
//! - TEARDOWN (`Remote::stop`): the container removed, pass or fail.
//! - No Podman, or no running machine: `why_not` says why (the probe's SKIP).

use crate::Result;
use sha2::{Digest, Sha256};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

pub const IMAGE: &str = "localhost/fantastic-team-box";
pub const USER: &str = "team";
/// The box's name in the run's ssh config.
pub const HOST: &str = "box";
pub const GATEWAY: &str = "host.containers.internal";
pub const SSH_PORT: &str = "22/tcp";
pub const LOGIN: &str = "127.0.0.1";
/// In the container, the host's 127.0.0.1 under local rootless pasta.
pub const HOST_LOOPBACK: &str = "169.254.1.3";

const IMAGE_FILE: &str = "FROM docker.io/library/debian:trixie
RUN apt-get update && apt-get install -y --no-install-recommends openssh-server git python3 \\
    ca-certificates && rm -rf /var/lib/apt/lists/* \\
    && useradd -m -s /bin/bash team && mkdir -p /run/sshd && ssh-keygen -A
COPY sshd_config /etc/ssh/sshd_config.d/remote.conf
COPY entrypoint.sh /entrypoint.sh
RUN chmod 755 /entrypoint.sh
EXPOSE 22
ENTRYPOINT [\"/entrypoint.sh\"]
";

const SSHD_CONFIG: &str = "PasswordAuthentication no
KbdInteractiveAuthentication no
PermitRootLogin no
PubkeyAuthentication yes
AllowUsers team
AllowTcpForwarding no
X11Forwarding no
PermitUserEnvironment no
";

const ENTRYPOINT: &str = "#!/bin/sh
set -eu
[ -n \"${AUTHORIZED_KEY:-}\" ] || { echo \"no AUTHORIZED_KEY\" >&2; exit 2; }
install -d -m 700 -o team -g team /home/team/.ssh
printf '%s\\n' \"$AUTHORIZED_KEY\" > /home/team/.ssh/authorized_keys
chown team:team /home/team/.ssh/authorized_keys
chmod 600 /home/team/.ssh/authorized_keys
unset AUTHORIZED_KEY
exec /usr/sbin/sshd -D -e
";

/// A single-quoted shell word.
#[must_use]
pub fn shq(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// The podman binary: `E2E_PODMAN`, else on PATH, else the macOS installer's place.
#[must_use]
pub fn podman() -> Option<PathBuf> {
    if let Some(g) = crate::env("E2E_PODMAN") {
        let p = PathBuf::from(g);
        return p.is_file().then_some(p);
    }
    fantastic_e2e::oslayer::which("podman").or_else(|| {
        let mac = PathBuf::from("/opt/podman/bin/podman");
        mac.is_file().then_some(mac)
    })
}

/// `podman <args>`, bounded by `timeout` seconds.
///
/// # Errors
/// No podman, a timeout, or (with `check`) a non-zero exit.
pub fn pm(args: &[&str], check: bool, timeout: u64) -> Result<Output> {
    let exe = podman().ok_or("no podman on this machine")?;
    let out = run_bounded(Command::new(exe).args(args), None, timeout)?;
    if check && !out.status.success() {
        return Err(format!(
            "podman {} failed ({}): {}",
            args.iter().take(3).copied().collect::<Vec<_>>().join(" "),
            out.status,
            crate::tail(&String::from_utf8_lossy(&out.stderr), 1500)
        )
        .into());
    }
    Ok(out)
}

/// Run `cmd` (stdin from `input`), killing it past `timeout` seconds.
///
/// # Errors
/// It could not start, or ran past its bound.
pub fn run_bounded(cmd: &mut Command, input: Option<&str>, timeout: u64) -> Result<Output> {
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let (Some(text), Some(mut i)) = (input, child.stdin.take()) {
        let _ = i.write_all(text.as_bytes());
    }
    // its exit is the event: a thread waits on it (and drains its output), this one takes the
    // outcome the moment it comes; `timeout` is a failure guard
    let pid = child.id();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    match rx.recv_timeout(std::time::Duration::from_secs(timeout)) {
        Ok(out) => Ok(out?),
        Err(_) => {
            fantastic_e2e::oslayer::kill_one(pid);
            // reap it if its pipes close; a grandchild may hold them open, so this is bounded
            let _ = rx.recv_timeout(std::time::Duration::from_secs(5));
            Err(format!("{cmd:?} ran past its {timeout}s bound").into())
        }
    }
}

/// Why the box cannot run here, or `None`.
#[must_use]
pub fn why_not() -> Option<String> {
    if podman().is_none() {
        return Some("no podman on this machine".into());
    }
    for tool in ["ssh", "ssh-keygen"] {
        if fantastic_e2e::oslayer::which(tool).is_none() {
            return Some(format!("no {tool} on this machine"));
        }
    }
    match pm(&["info", "--format", "{{.Host.Arch}}"], false, 60) {
        Ok(o) if o.status.success() => None,
        Ok(o) => Some(format!(
            "podman has no running machine: {}",
            String::from_utf8_lossy(&o.stderr)
                .trim()
                .lines()
                .last()
                .unwrap_or("podman info failed")
        )),
        Err(e) => Some(format!("podman does not answer: {e}")),
    }
}

/// The `podman run` network options that let `GATEWAY` reach the host's 127.0.0.1.
#[must_use]
pub fn network_args() -> Vec<String> {
    let ok = pm(
        &[
            "info",
            "--format",
            "{{.Host.ServiceIsRemote}} {{.Host.Security.Rootless}} {{.Host.RootlessNetworkCmd}}",
        ],
        false,
        60,
    )
    .is_ok_and(|o| {
        o.status.success()
            && String::from_utf8_lossy(&o.stdout)
                .split_whitespace()
                .collect::<Vec<_>>()
                == ["false", "true", "pasta"]
    });
    if ok {
        vec![
            "--network".into(),
            format!("pasta:--map-host-loopback,{HOST_LOOPBACK}"),
            "--add-host".into(),
            format!("{GATEWAY}:{HOST_LOOPBACK}"),
        ]
    } else {
        Vec::new()
    }
}

fn have_image(r: &str) -> bool {
    pm(&["image", "exists", r], false, 60).is_ok_and(|o| o.status.success())
}

fn hex(d: &[u8]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}

/// The box's image tag: a hash of its own files.
#[must_use]
pub fn image_tag() -> String {
    let mut h = Sha256::new();
    for f in [IMAGE_FILE, SSHD_CONFIG, ENTRYPOINT] {
        h.update(f.as_bytes());
        h.update([0]);
    }
    hex(&h.finalize())[..16].to_string()
}

/// `build` runs only when `have` says no, under an exclusive lock on the file `lock` (made when
/// missing): callers that start at once, in one process or several, build once, and the others
/// find it made once the lock is theirs. True when this call built.
///
/// # Errors
/// The lock cannot be taken, or `build` failed.
pub fn build_once(
    lock: &Path,
    have: impl Fn() -> bool,
    build: impl FnOnce() -> Result<()>,
) -> Result<bool> {
    if have() {
        return Ok(false);
    }
    let _held = fantastic_e2e::oslayer::exclusive_lock(lock)?;
    if have() {
        return Ok(false);
    }
    build()?;
    Ok(true)
}

/// The box's image, built when its tag is missing ([`build_once`]: one build for the runs that
/// start together, the lock in this user's temp folder, named by the tag). Returns its ref.
///
/// # Errors
/// A build that fails.
pub fn image() -> Result<String> {
    let tag = image_tag();
    let r = format!("{IMAGE}:{tag}");
    let lock = std::env::temp_dir().join(format!("fantastic-team-box-{tag}.lock"));
    if !build_once(&lock, || have_image(&r), || build_image(&r))? {
        println!("  box: image {r} is cached");
    }
    Ok(r)
}

/// `podman build` of the box's image as `r`.
///
/// # Errors
/// A build that fails.
fn build_image(r: &str) -> Result<()> {
    let started = crate::now();
    let ctx = fantastic_e2e::oslayer::mkdtemp("team-e2e-image-")?;
    std::fs::write(ctx.join("Containerfile"), IMAGE_FILE)?;
    std::fs::write(ctx.join("sshd_config"), SSHD_CONFIG)?;
    std::fs::write(ctx.join("entrypoint.sh"), ENTRYPOINT)?;
    let built = pm(
        &[
            "build",
            "-t",
            r,
            "-f",
            &ctx.join("Containerfile").display().to_string(),
            &ctx.display().to_string(),
        ],
        true,
        1800,
    );
    let _ = std::fs::remove_dir_all(&ctx);
    built?;
    println!("  box: built {r} in {:.0}s", crate::now() - started);
    Ok(())
}

/// A throwaway ed25519 key at `folder/id_remote` (no passphrase, 0600). Returns its path.
///
/// # Errors
/// ssh-keygen fails.
pub fn make_key(folder: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let key = folder.join("id_remote");
    let _ = std::fs::remove_file(&key);
    let _ = std::fs::remove_file(folder.join("id_remote.pub"));
    let ok = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "e2e-remote", "-f"])
        .arg(&key)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?
        .success();
    if !ok {
        return Err("ssh-keygen failed".into());
    }
    Ok(key)
}

/// A URL of a service on this host's 127.0.0.1 (or localhost), as the container dials it.
#[must_use]
pub fn gateway_url(url: &str) -> String {
    let mut u = url.to_string();
    for sep in ["//", "@"] {
        for host in ["127.0.0.1", "localhost"] {
            u = u.replace(&format!("{sep}{host}:"), &format!("{sep}{GATEWAY}:"));
        }
    }
    u
}

/// The run's ssh config: the box as `HOST`, the run's key only, no prompt, no host-key file.
#[must_use]
pub fn ssh_config(port: u16, key: &Path) -> String {
    format!(
        "Host {HOST}\n\tHostName {LOGIN}\n\tPort {port}\n\tUser {USER}\n\tIdentityFile {}\n\tIdentitiesOnly yes\n\tBatchMode yes\n\tStrictHostKeyChecking no\n\tUserKnownHostsFile /dev/null\n\tLogLevel ERROR\n\tConnectTimeout 10\n",
        key.display()
    )
}

/// `ssh -F <config> box [COMMAND]`: the one form of every ssh to the box.
#[must_use]
pub fn ssh_argv(config: &Path, command: Option<&str>) -> Vec<String> {
    let mut a = vec![
        "ssh".to_string(),
        "-F".to_string(),
        config.display().to_string(),
        HOST.to_string(),
    ];
    if let Some(c) = command {
        a.push(c.to_string());
    }
    a
}

/// A container name of its own for one run: `e2e-remote-<this process>-<random>`.
#[must_use]
pub fn container_name() -> String {
    format!(
        "e2e-remote-{}-{}",
        std::process::id(),
        fantastic_e2e::fixtures::token_hex(4)
    )
}

/// The `podman run` words of the box `name`: detached, `network`, sshd published on a host
/// port of `LOGIN` that podman picks (none fixed), the key's public half read from the
/// environment.
#[must_use]
pub fn run_args(name: &str, network: Vec<String>, image_ref: &str) -> Vec<String> {
    let mut args: Vec<String> = vec!["run".into(), "-d".into(), "--name".into(), name.into()];
    args.extend(network);
    args.extend([
        "-p".into(),
        format!("{LOGIN}::22"),
        "-e".into(),
        "AUTHORIZED_KEY".into(),
        image_ref.into(),
    ]);
    args
}

/// Did `podman run` fail because the host port it picked was taken meanwhile?
#[must_use]
pub fn port_taken(stderr: &str) -> bool {
    stderr.contains("Address already in use") || stderr.contains("address already in use")
}

/// One container for one run; [`Remote::stop`] removes it.
pub struct Remote {
    pub run_dir: PathBuf,
    pub name: String,
    pub key: PathBuf,
    pub port: u16,
    /// The run's ssh config (`ssh -F <config> box`).
    pub config: PathBuf,
    started: bool,
}

impl Remote {
    /// Start a container of `image_ref` for this run and wait for its sshd.
    ///
    /// # Errors
    /// A key, run or port step that fails, or no sshd in `wait_s`.
    pub fn start(run_dir: &Path, image_ref: &str, wait_s: f64) -> Result<Self> {
        let key = make_key(&run_dir.join("remote-key"))?;
        let public = std::fs::read_to_string(key.with_extension("pub"))?
            .trim()
            .to_string();
        let mut me = Self {
            run_dir: run_dir.to_path_buf(),
            name: container_name(),
            config: run_dir.join("remote-key").join("ssh_config"),
            key,
            port: 0,
            started: true,
        };
        let exe = podman().ok_or("no podman on this machine")?;
        let args = run_args(&me.name, network_args(), image_ref);
        // the key's public half goes in the environment, never in an argv
        let run = || {
            run_bounded(
                Command::new(&exe)
                    .args(&args)
                    .env("AUTHORIZED_KEY", &public),
                None,
                120,
            )
        };
        let mut out = run()?;
        // two boxes that start together can be given one port (podman picks it, then its network
        // helper binds it): the one that lost is removed and asks again
        for _ in 0..5 {
            if out.status.success() || !port_taken(&String::from_utf8_lossy(&out.stderr)) {
                break;
            }
            pm(&["rm", "-f", &me.name], false, 60)?;
            out = run()?;
        }
        if !out.status.success() {
            me.stop();
            return Err(format!(
                "podman run failed: {}",
                crate::tail(&String::from_utf8_lossy(&out.stderr), 800)
            )
            .into());
        }
        let port = pm(&["port", &me.name, SSH_PORT], true, 60)?;
        let line = String::from_utf8_lossy(&port.stdout)
            .lines()
            .next()
            .unwrap_or("")
            .to_string();
        me.port = line
            .rsplit(':')
            .next()
            .and_then(|p| p.trim().parse().ok())
            .ok_or_else(|| format!("{} maps no port for {SSH_PORT}", me.name))?;
        std::fs::write(&me.config, ssh_config(me.port, &me.key))?;
        // no event: the container's sshd is another process; a short try until it answers
        let end = crate::now() + wait_s;
        while crate::now() < end {
            if me.ssh("true", None, 20).is_ok_and(|o| o.status.success()) {
                println!("  box: {} answers ssh on {LOGIN}:{}", me.name, me.port);
                return Ok(me);
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        let logs = me.logs();
        me.stop();
        Err(format!(
            "the container's sshd did not answer in {wait_s}s: {}",
            crate::tail(&logs, 800)
        )
        .into())
    }

    /// The argv of an ssh to the box.
    #[must_use]
    pub fn argv(&self, command: Option<&str>) -> Vec<String> {
        ssh_argv(&self.config, command)
    }

    /// One command in the box (stdin from `input`).
    ///
    /// # Errors
    /// ssh could not run, or ran past its bound.
    pub fn ssh(&self, command: &str, input: Option<&str>, timeout: u64) -> Result<Output> {
        let a = self.argv(Some(command));
        run_bounded(Command::new(&a[0]).args(&a[1..]), input, timeout)
    }

    /// stdout of a command whose exit does not matter.
    #[must_use]
    pub fn ssh_out(&self, command: &str) -> String {
        self.ssh(command, None, 120)
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
            .unwrap_or_default()
    }

    /// The container's own output.
    #[must_use]
    pub fn logs(&self) -> String {
        pm(&["logs", &self.name], false, 60)
            .map(|o| {
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&o.stdout),
                    String::from_utf8_lossy(&o.stderr)
                )
            })
            .unwrap_or_default()
    }

    /// Does the container exist?
    #[must_use]
    pub fn exists(&self) -> bool {
        pm(&["container", "exists", &self.name], false, 60).is_ok_and(|o| o.status.success())
    }

    /// Remove the container (pass or fail). Safe to call twice.
    pub fn stop(&mut self) {
        if self.started {
            let _ = pm(&["rm", "-f", "-t", "5", &self.name], false, 120);
            self.started = false;
        }
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.stop();
    }
}
