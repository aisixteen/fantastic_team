//! THE SSH REMOTE of the cli_ssh twins (#242): a local Podman container, reached over ssh.
//!
//! The container is Linux with `sshd`, `git`, `python3` (the box's own work program and relay
//! are scenario content, run IN the box) and the Linux `fantastic_team`. Nothing here is a team
//! or fantastic verb: it is the box a person would ssh into.
//!
//! - THE IMAGE (`image`): on Linux the launcher's own build of the team binary goes in (its
//!   glibc needs are older than the box's); elsewhere a builder image (the toolchain of
//!   `rust-toolchain.toml`) compiles it with the source mounted read-only and the cargo target
//!   under `build_dir()`. The runtime tag is a hash of the binary (Linux) or of the source, so a
//!   second run of the same tree builds nothing.
//! - START (`Remote::start`): a throwaway ed25519 key per run in the run folder, the container's
//!   sshd on a mapped 127.0.0.1 port, a login `team` that takes only that key.
//! - GATEWAY (`gateway_url`): a service of the test on the host's 127.0.0.1 (the fake forge) is
//!   reached from the container through Podman's host gateway, `host.containers.internal`; under
//!   local rootless Podman with pasta the container gets `--map-host-loopback` and the name is
//!   pinned to it (`network_args`).
//! - TEARDOWN (`Remote::stop`): the tunnels closed, the container removed, pass or fail.
//! - No Podman, or no running machine: `why_not` says why (the probe's SKIP).

use crate::Result;
use sha2::{Digest, Sha256};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};

pub const IMAGE: &str = "localhost/fantastic-team-ssh";
pub const BUILDER: &str = "localhost/fantastic-team-ssh-builder";
pub const USER: &str = "team";
pub const GATEWAY: &str = "host.containers.internal";
pub const SSH_PORT: &str = "22/tcp";
pub const LOGIN: &str = "127.0.0.1";
/// In the container, the host's 127.0.0.1 under local rootless pasta.
pub const HOST_LOOPBACK: &str = "169.254.1.3";

const BUILDER_FILE: &str = "FROM docker.io/library/rust:{toolchain}-slim-trixie
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config libdbus-1-dev git golang-go \\
    zip unzip ca-certificates && rm -rf /var/lib/apt/lists/*
ENV RUSTUP_TOOLCHAIN={toolchain}
";

const IMAGE_FILE: &str = "FROM docker.io/library/debian:trixie
RUN apt-get update && apt-get install -y --no-install-recommends openssh-server git python3 \\
    libdbus-1-3 ca-certificates && rm -rf /var/lib/apt/lists/* \\
    && useradd -m -s /bin/bash team && mkdir -p /run/sshd && ssh-keygen -A
COPY sshd_config /etc/ssh/sshd_config.d/remote.conf
COPY entrypoint.sh /entrypoint.sh
COPY fantastic_team /usr/local/bin/fantastic_team
RUN chmod 755 /entrypoint.sh /usr/local/bin/fantastic_team
EXPOSE 22
ENTRYPOINT [\"/entrypoint.sh\"]
";

const SSHD_CONFIG: &str = "PasswordAuthentication no
KbdInteractiveAuthentication no
PermitRootLogin no
PubkeyAuthentication yes
AllowUsers team
AllowTcpForwarding local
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
    let end = std::time::Instant::now() + std::time::Duration::from_secs(timeout);
    loop {
        if child.try_wait()?.is_some() {
            return Ok(child.wait_with_output()?);
        }
        if std::time::Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{cmd:?} ran past its {timeout}s bound").into());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Why the remote cannot run here, or `None`.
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

/// The channel `rust-toolchain.toml` names.
///
/// # Errors
/// No channel there.
pub fn toolchain(root: &Path) -> Result<String> {
    let text = std::fs::read_to_string(root.join("rust-toolchain.toml"))?;
    text.lines()
        .find_map(|l| {
            l.split_once('=')
                .filter(|(k, _)| k.trim() == "channel")
                .map(|(_, v)| v.trim().trim_matches('"').to_string())
        })
        .ok_or_else(|| "rust-toolchain.toml names no channel".into())
}

fn hex(d: &[u8]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}

/// A hash of the source the binary is built from (every file outside `e2e/`, `target/`, `.git/`).
#[must_use]
pub fn source_tag(root: &Path) -> String {
    let mut h = Sha256::new();
    for p in fantastic_e2e::oslayer::walk(root) {
        let rel = p
            .strip_prefix(root)
            .unwrap_or(&p)
            .to_string_lossy()
            .replace('\\', "/");
        if rel.starts_with("e2e")
            || rel.starts_with("target")
            || rel.starts_with(".git")
            || !p.is_file()
        {
            continue;
        }
        h.update(rel.as_bytes());
        h.update([0]);
        if let Ok(b) = std::fs::read(&p) {
            h.update(Sha256::digest(&b));
        }
    }
    hex(&h.finalize())[..16].to_string()
}

/// Where the Linux cargo target lives for the builder: `E2E_PODMAN_BUILD_DIR`, else
/// `<target>/podman-linux`.
#[must_use]
pub fn build_dir() -> PathBuf {
    crate::env("E2E_PODMAN_BUILD_DIR")
        .map_or_else(|| crate::target_dir().join("podman-linux"), PathBuf::from)
}

fn builder_tag(tool: &str) -> String {
    format!(
        "{tool}-{}",
        &hex(&Sha256::digest(
            BUILDER_FILE.replace("{toolchain}", tool).as_bytes()
        ))[..8]
    )
}

/// The runtime image of this tree, built when its tag is missing. Returns its ref.
///
/// # Errors
/// A build that fails.
pub fn image(team_bin: &Path) -> Result<String> {
    let linux = cfg!(target_os = "linux");
    let tag = if linux {
        hex(&Sha256::digest(std::fs::read(team_bin)?))[..16].to_string()
    } else {
        source_tag(&crate::repo())
    };
    let r = format!("{IMAGE}:{tag}");
    if have_image(&r) {
        println!("  remote: image {r} is cached");
        return Ok(r);
    }
    let started = crate::now();
    std::fs::create_dir_all(build_dir())?;
    let ctx = fantastic_e2e::oslayer::mkdtemp("team-e2e-image-")?;
    let binary = if linux {
        team_bin.to_path_buf()
    } else {
        let tool = toolchain(&crate::repo())?;
        let builder = format!("{BUILDER}:{}", builder_tag(&tool));
        if !have_image(&builder) {
            println!("  remote: building the builder image {builder}");
            std::fs::write(
                ctx.join("Containerfile"),
                BUILDER_FILE.replace("{toolchain}", &tool),
            )?;
            pm(
                &[
                    "build",
                    "-t",
                    &builder,
                    "-f",
                    &ctx.join("Containerfile").display().to_string(),
                    &ctx.display().to_string(),
                ],
                true,
                1800,
            )?;
        }
        println!("  remote: compiling the Linux fantastic_team (cargo, in the builder)");
        let (src, build) = (
            format!("{}:/src:ro", crate::repo().display()),
            format!("{}:/build", build_dir().display()),
        );
        pm(
            &[
                "run",
                "--rm",
                "-v",
                &src,
                "-v",
                &build,
                "-e",
                "CARGO_HOME=/build/cargo-home",
                "-e",
                "CARGO_TARGET_DIR=/build/target",
                "-e",
                "GOPATH=/build/go",
                "-e",
                "GOCACHE=/build/go-cache",
                "-e",
                "CARGO_PROFILE_DEV_DEBUG=0",
                "-w",
                "/src",
                &builder,
                "cargo",
                "build",
                "--locked",
                "-p",
                "fantastic-team",
                "--bin",
                "fantastic_team",
            ],
            true,
            5400,
        )?;
        build_dir()
            .join("target")
            .join("debug")
            .join("fantastic_team")
    };
    if !binary.is_file() {
        return Err(format!("no Linux binary at {}", binary.display()).into());
    }
    std::fs::copy(&binary, ctx.join("fantastic_team"))?;
    std::fs::write(ctx.join("Containerfile"), IMAGE_FILE)?;
    std::fs::write(ctx.join("sshd_config"), SSHD_CONFIG)?;
    std::fs::write(ctx.join("entrypoint.sh"), ENTRYPOINT)?;
    pm(
        &[
            "build",
            "-t",
            &r,
            "-f",
            &ctx.join("Containerfile").display().to_string(),
            &ctx.display().to_string(),
        ],
        true,
        1800,
    )?;
    let _ = std::fs::remove_dir_all(&ctx);
    println!("  remote: built {r} in {:.0}s", crate::now() - started);
    Ok(r)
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

/// The options of every ssh to the box: the run's key only, no prompt, no host-key file.
#[must_use]
pub fn ssh_options(port: &str, key: &str) -> Vec<String> {
    [
        "-p",
        port,
        "-i",
        key,
        "-o",
        "IdentitiesOnly=yes",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=no",
        "-o",
        "UserKnownHostsFile=/dev/null",
        "-o",
        "LogLevel=ERROR",
        "-o",
        "ConnectTimeout=10",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect()
}

/// `ssh … [-L local:127.0.0.1:remote] team@127.0.0.1 [COMMAND]`; with a forward and no command, `-N`.
#[must_use]
pub fn ssh_argv(
    port: &str,
    key: &str,
    command: Option<&str>,
    forward: Option<(&str, &str)>,
) -> Vec<String> {
    let mut a = vec!["ssh".to_string()];
    a.extend(ssh_options(port, key));
    if let Some((l, r)) = forward {
        a.extend([
            "-o".into(),
            "ExitOnForwardFailure=yes".into(),
            "-L".into(),
            format!("{l}:127.0.0.1:{r}"),
        ]);
        if command.is_none() {
            a.push("-N".into());
        }
    }
    a.push(format!("{USER}@{LOGIN}"));
    if let Some(c) = command {
        a.push(c.to_string());
    }
    a
}

/// The shell line that SIGTERMs the kernel whose pid is in `dir/pid` and waits, `wait_s` at most.
#[must_use]
pub fn stop_line(dir: &str, pid: &str, wait_s: u64) -> String {
    format!("cd {dir} && p=$(cat {pid}) && kill -TERM $p && for i in $(seq {}); do kill -0 $p 2>/dev/null || exit 0; sleep 0.2; done; exit 1", wait_s * 5)
}

/// One container for one run; [`Remote::stop`] removes it.
pub struct Remote {
    pub run_dir: PathBuf,
    pub name: String,
    pub key: PathBuf,
    pub port: u16,
    tunnels: Vec<Child>,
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
            name: format!("e2e-remote-{}", fantastic_e2e::fixtures::token_hex(4)),
            key,
            port: 0,
            tunnels: Vec::new(),
            started: true,
        };
        let exe = podman().ok_or("no podman on this machine")?;
        let mut args: Vec<String> =
            vec!["run".into(), "-d".into(), "--name".into(), me.name.clone()];
        args.extend(network_args());
        args.extend([
            "-p".into(),
            format!("{LOGIN}::22"),
            "-e".into(),
            "AUTHORIZED_KEY".into(),
            image_ref.into(),
        ]);
        // the key's public half goes in the environment, never in an argv
        let out = run_bounded(
            Command::new(exe).args(&args).env("AUTHORIZED_KEY", &public),
            None,
            120,
        )?;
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
        let end = crate::now() + wait_s;
        while crate::now() < end {
            if me.ssh("true", None, 20).is_ok_and(|o| o.status.success()) {
                println!("  remote: {} answers ssh on {LOGIN}:{}", me.name, me.port);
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

    /// The argv of a raw ssh to the box.
    #[must_use]
    pub fn argv(&self, command: Option<&str>, forward: Option<(u16, u16)>) -> Vec<String> {
        let f = forward.map(|(l, r)| (l.to_string(), r.to_string()));
        ssh_argv(
            &self.port.to_string(),
            &self.key.display().to_string(),
            command,
            f.as_ref().map(|(l, r)| (l.as_str(), r.as_str())),
        )
    }

    /// One command in the box (stdin from `input`).
    ///
    /// # Errors
    /// ssh could not run, or ran past its bound.
    pub fn ssh(&self, command: &str, input: Option<&str>, timeout: u64) -> Result<Output> {
        let a = self.argv(Some(command), None);
        run_bounded(Command::new(&a[0]).args(&a[1..]), input, timeout)
    }

    /// [`Remote::ssh`], failing on a non-zero exit; its stdout.
    ///
    /// # Errors
    /// The command failed.
    pub fn ssh_ok(&self, command: &str, timeout: u64) -> Result<String> {
        let o = self.ssh(command, None, timeout)?;
        if !o.status.success() {
            return Err(format!(
                "ssh {command:?} failed ({}): {}",
                o.status,
                crate::tail(&String::from_utf8_lossy(&o.stderr), 800)
            )
            .into());
        }
        Ok(String::from_utf8_lossy(&o.stdout).to_string())
    }

    /// stdout of a command whose exit does not matter.
    #[must_use]
    pub fn ssh_out(&self, command: &str) -> String {
        self.ssh(command, None, 120)
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
            .unwrap_or_default()
    }

    /// `ssh -N -L local:127.0.0.1:remote`, kept until `stop`; returns once the local end listens.
    ///
    /// # Errors
    /// The tunnel exited or never listened.
    pub fn tunnel(&mut self, local: u16, remote: u16) -> Result<()> {
        let a = self.argv(None, Some((local, remote)));
        let mut p = Command::new(&a[0])
            .args(&a[1..])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        let end = crate::now() + 20.0;
        while crate::now() < end {
            if p.try_wait()?.is_some() {
                return Err("the tunnel exited".into());
            }
            if std::net::TcpStream::connect(("127.0.0.1", local)).is_ok() {
                self.tunnels.push(p);
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        let _ = p.kill();
        Err(format!("the tunnel's local end {local} did not listen in 20s").into())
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

    /// Close the tunnels, remove the container (pass or fail). Safe to call twice.
    pub fn stop(&mut self) {
        for mut p in self.tunnels.drain(..) {
            let _ = p.kill();
            let _ = p.wait();
        }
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
