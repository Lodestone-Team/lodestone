use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::atomic::Ordering;
use std::time::Duration;

use color_eyre::eyre::{eyre, Context};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::{broadcast, mpsc};

use crate::error::{Error, ErrorKind};
use crate::events::{CausedBy, Event, EventInner, InstanceEvent, InstanceEventInner};
use crate::images::{ImageService, InstanceContext};
use crate::implementations::minecraft::line_parser::{
    parse_player_joined, parse_player_left, parse_player_msg, parse_server_started,
    parse_system_msg, PlayerMessage,
};
use crate::implementations::minecraft::player::MinecraftPlayer;
use crate::implementations::minecraft::util::name_to_uuid;
use crate::traits::t_configurable::TConfigurable;
use crate::traits::t_server::{MonitorReport, State, StateAction, TServer};

use crate::types::Snowflake;
use crate::util::{dont_spawn_terminal, list_dir, local_port_available};

use super::properties::PropertiesDocument;
use super::{
    java_binary, Flavour, ForgeBuildVersion, MinecraftInstance, NeoForgeBuildVersion, RestoreConfig,
};
use tracing::{error, info, warn};

/// Minecraft's default port, used when server.properties has no `server-port`
const DEFAULT_PORT: u16 = 25565;

/// How long the restart after a crash waits for a change, backup or restore that holds off
/// starts (one that began between the crash and the restart) before giving up.
const CRASH_RESTART_LOCK_WAIT: Duration = Duration::from_secs(60);

/// What start() reads from server.properties
struct LaunchSettings {
    port: u16,
    server_ip: String,
    online_mode: bool,
    rcon: Option<(String, u16)>,
}

impl LaunchSettings {
    fn from_properties(doc: &PropertiesDocument) -> Result<Self, Error> {
        // as Minecraft reads a flag: its default when the key is missing, otherwise on only
        // when the value is exactly `true` in any letter case (`Boolean.valueOf`, which
        // trims nothing: `online-mode= true` with an escaped space, or empty, is off)
        let flag = |key: &str, default: bool| {
            doc.get(key)
                .map_or(default, |v| v.eq_ignore_ascii_case("true"))
        };
        let port = match doc.get("server-port").map(str::trim) {
            None | Some("") => DEFAULT_PORT,
            Some(raw) => raw
                .parse::<u16>()
                .ok()
                .filter(|p| *p != 0)
                .ok_or_else(|| Error {
                    kind: ErrorKind::BadRequest,
                    source: eyre!(
                        "server-port in server.properties is \"{raw}\", which is not a valid port"
                    ),
                })?,
        };
        let rcon_password = doc.get("rcon.password").unwrap_or("").to_string();
        let rcon_port = doc
            .get("rcon.port")
            .and_then(|p| p.trim().parse::<u16>().ok())
            .unwrap_or(25575);
        let rcon = (flag("enable-rcon", false) && !rcon_password.is_empty())
            .then_some((rcon_password, rcon_port));
        Ok(Self {
            port,
            server_ip: doc.get("server-ip").unwrap_or("").trim().to_string(),
            online_mode: flag("online-mode", true),
            rcon,
        })
    }
}

/// True if nothing is listening on the port. Checks the address the server binds to as
/// well as 127.0.0.1, because some systems allow binding a wildcard address next to a
/// more specific one. Another program can still take the port before the server starts.
fn port_available(server_ip: &str, port: u16) -> bool {
    let bind_ip = if server_ip.is_empty() {
        "0.0.0.0"
    } else {
        server_ip
    };
    local_port_available(port) && std::net::TcpListener::bind((bind_ip, port)).is_ok()
}

enum PlayerEvent {
    Joined(String),
    Left(String),
}

/// Reads lines from one stream into the channel until it ends. Runs in its own task, so a
/// partially read line is never dropped.
async fn forward_lines(
    stream: impl AsyncRead + Unpin,
    is_stdout: bool,
    tx: mpsc::Sender<(String, bool)>,
    name: String,
) {
    let mut reader = BufReader::new(stream);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf).await {
            Ok(0) => break,
            Ok(_) => {
                let line = String::from_utf8_lossy(&buf).into_owned();
                if tx.send((line, is_stdout)).await.is_err() {
                    break;
                }
            }
            Err(e) => {
                error!("[{}] Failed to read from stdout/stderr: {}", name, e);
                break;
            }
        }
    }
}

/// The first `.jar` file in `dir` whose name starts with `prefix`
/// `@<instance>/libraries/<library>/unix_args.txt` (`win_args.txt` on Windows): the
/// argument file a modern Forge or NeoForge installer writes, which names the server's
/// main class and class path.
fn installer_args_file(path_to_instance: &Path, library: &[&str]) -> std::ffi::OsString {
    let file = match std::env::consts::OS {
        "windows" => "win_args.txt",
        _ => "unix_args.txt",
    };
    let mut path = path_to_instance.join("libraries");
    for part in library {
        path.push(part);
    }
    path.push(file);
    let mut arg = std::ffi::OsString::from("@");
    arg.push(path.into_os_string());
    arg
}

async fn find_jar(dir: &Path, prefix: &str) -> Result<PathBuf, Error> {
    let files = list_dir(dir, Some(false))
        .await
        .context(format!("Failed to find {prefix}*.jar"))?;
    files
        .into_iter()
        .find(|p| {
            p.extension().unwrap_or_default() == "jar"
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(prefix))
        })
        .ok_or_else(|| eyre!("Failed to find {prefix}*.jar").into())
}

/// Whether `cmd` is the `java` of a JRE that Lodestone downloaded (any Java version).
fn is_managed_java(path_to_runtimes: &Path, cmd: &Path) -> bool {
    let Ok(rest) = cmd.strip_prefix(path_to_runtimes.join("java")) else {
        return false;
    };
    let Some(major) = rest
        .components()
        .next()
        .and_then(|dir| dir.as_os_str().to_str())
        .and_then(|dir| dir.strip_prefix("jre"))
        .and_then(|n| n.parse::<u64>().ok())
    else {
        return false;
    };
    let managed = java_binary(path_to_runtimes, major);
    cmd == managed || cmd == managed.with_extension("exe")
}

/// What on a server's command line runs code Lodestone did not choose, if anything: a Java
/// command other than Lodestone's own Java, or extra JVM arguments (which can load agents
/// or any other code). Neither may run while code execution is off.
fn custom_command_line(config: &RestoreConfig, path_to_runtimes: &Path) -> Option<&'static str> {
    let custom_java = config
        .java_cmd
        .as_deref()
        .is_some_and(|cmd| !is_managed_java(path_to_runtimes, Path::new(cmd)));
    let custom_args = config.cmd_args.iter().any(|arg| !arg.is_empty());
    match (custom_java, custom_args) {
        (true, true) => Some("a custom Java command and Java arguments"),
        (true, false) => Some("a custom Java command"),
        (false, true) => Some("custom Java arguments"),
        (false, false) => None,
    }
}

/// The error for starting a server with a custom command line while code execution is off.
fn custom_command_line_refused(what: &str) -> Error {
    Error {
        kind: ErrorKind::PermissionDenied,
        source: eyre!(
            "This server is set to start with {what}, which cannot run while code execution \
             is turned off on this core. Turn code execution back on to start it."
        ),
    }
}

/// How a Forge server for a Minecraft version starts.
#[derive(Debug, PartialEq, Eq)]
enum ForgeLaunch {
    /// With the argument file its installer writes (1.17 and later).
    ArgsFile,
    /// With the jar in the instance folder whose name starts with `prefix`.
    Jar { prefix: String },
}

fn forge_launch(version: &str) -> Result<ForgeLaunch, Error> {
    let mut parts = version.split('.');
    let mut number = || {
        parts
            .next()
            .and_then(|v| v.split(['-', '_']).next())
            .and_then(|v| v.parse::<u32>().ok())
    };
    let unparsable = || eyre!("Unable to parse major Minecraft version for Forge from {version}");
    let first = number().ok_or_else(unparsable)?;
    // Year-based versions (26.1, 26.1.2, ...) came long after 1.17, so they start the
    // modern way. Only 1.x versions need the minor version to decide.
    if first != 1 {
        return Ok(ForgeLaunch::ArgsFile);
    }
    let minor = number().ok_or_else(unparsable)?;
    Ok(if 17 <= minor {
        ForgeLaunch::ArgsFile
    } else if (7..=16).contains(&minor) {
        // 1.7 to 1.16 name the jar forge-<version>-...
        ForgeLaunch::Jar {
            prefix: format!("forge-{version}-"),
        }
    } else {
        // 1.5 and 1.6 use minecraftforge (1.4 doesn't work since forge doesn't provide an
        // installer)
        ForgeLaunch::Jar {
            prefix: "minecraftforge".to_string(),
        }
    })
}

/// Gives a level's world folders the NFC spelling `level` has, on macOS. Java 17 and older
/// (the Java of Minecraft 1.20.4 and older) spell every path with a non-ASCII character in
/// Unicode NFD there (`sun.nio.fs.MacOSXFileSystem`; Java 20 keeps the spelling it is given
/// unless `jdk.nio.path.useNormalizationFormD` is set), so `level-name=Dünya` gets a folder
/// listed as `Du\u{308}nya`. APFS opens it by either spelling, so the server runs, but
/// backups and images keep only NFC names (`lodestone_image::paths::nfc_problem`) and would
/// leave the whole world out. So before Java starts, a level folder (and the Bukkit family's
/// `_nether` and `_the_end` when `split`) listed with another spelling is renamed to
/// `level`'s, and a level folder that isn't there yet is made with it, which Java then opens
/// instead of making its own. ASCII names are left alone.
#[cfg(target_os = "macos")]
pub(crate) fn name_world_folders_in_nfc(
    instance_name: &str,
    root: &Path,
    level: &str,
    split: bool,
) {
    use std::os::unix::fs::MetadataExt;

    use lodestone_image::paths::nfc_problem;

    if level.is_ascii() || level.contains(['/', '\\']) || nfc_problem(level).is_some() {
        return;
    }
    let mut folders = vec![level.to_string()];
    if split {
        folders.push(format!("{level}_nether"));
        folders.push(format!("{level}_the_end"));
    }
    for (i, folder) in folders.iter().enumerate() {
        let path = root.join(folder);
        match std::fs::symlink_metadata(&path) {
            Ok(found) if found.is_dir() => {
                // the folder's own entry, with the spelling it is listed under
                let Some(entry) = std::fs::read_dir(root)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .find(|entry| {
                        entry
                            .metadata()
                            .is_ok_and(|m| m.dev() == found.dev() && m.ino() == found.ino())
                    })
                else {
                    continue;
                };
                let listed = entry.file_name();
                let Some(listed) = listed.to_str() else {
                    continue;
                };
                if listed == folder || nfc_problem(listed).is_none() {
                    continue;
                }
                match std::fs::rename(entry.path(), &path) {
                    Ok(()) => info!(
                        "[{instance_name}] Renamed the world folder {listed:?} to its NFC spelling {folder:?}, so that backups include it"
                    ),
                    Err(e) => warn!(
                        "[{instance_name}] Failed to rename the world folder {listed:?} to its NFC spelling {folder:?}: {e}"
                    ),
                }
            }
            Err(e) if i == 0 && e.kind() == std::io::ErrorKind::NotFound => {
                if let Err(e) = std::fs::create_dir(&path) {
                    warn!("[{instance_name}] Failed to make the world folder {folder:?}: {e}");
                }
            }
            _ => {}
        }
    }
}

impl MinecraftInstance {
    fn state_event(&self, name: &str, state: State, caused_by: &CausedBy, details: &str) -> Event {
        Event {
            event_inner: EventInner::InstanceEvent(InstanceEvent {
                instance_name: name.to_string(),
                instance_uuid: self.uuid.clone(),
                instance_event_inner: InstanceEventInner::StateTransition { to: state },
            }),
            snowflake: Snowflake::default(),
            details: details.to_string(),
            caused_by: caused_by.clone(),
        }
    }

    /// Applies a state machine action and broadcasts the new state. Returns the old state.
    async fn transition(
        &self,
        action: StateAction,
        caused_by: &CausedBy,
        details: &str,
    ) -> Result<State, Error> {
        self.transition_then(action, caused_by, details, || ())
            .await
            .map(|(previous, ())| previous)
    }

    /// [`Self::transition`], then `then` while the state is still locked. Returns the old
    /// state and what `then` returned.
    async fn transition_then<T>(
        &self,
        action: StateAction,
        caused_by: &CausedBy,
        details: &str,
        then: impl FnOnce() -> T,
    ) -> Result<(State, T), Error> {
        let name = self.name().await;
        let mut state = self.state.lock().await;
        let previous = *state;
        state.try_transition(
            action,
            Some(&|new_state| {
                // before the event, so whoever waits for it sees the stop's record pending
                self.content_after_state_change(previous, new_state);
                self.event_broadcaster
                    .send(self.state_event(&name, new_state, caused_by, details))
            }),
        )?;
        self.note_state_change(previous, *state);
        Ok((previous, then()))
    }

    /// Moves to Starting, and returns this start's launch generation (see
    /// `launch_generation`). It is taken under the state lock, so whoever sees this
    /// Starting also sees the generation.
    async fn begin_start(&self, caused_by: &CausedBy) -> Result<u64, Error> {
        let (_, generation) = self
            .transition_then(StateAction::UserStart, caused_by, "Starting server", || {
                self.launch_generation.fetch_add(1, Ordering::SeqCst) + 1
            })
            .await?;
        Ok(generation)
    }

    /// Moves the start with `generation` back to Stopped, unless it was stopped already or
    /// a newer start began: that one's Starting is its own.
    async fn roll_back_start(&self, generation: u64, caused_by: &CausedBy, details: &str) {
        self.set_state_when(
            |state| {
                state == State::Starting
                    && self.launch_generation.load(Ordering::SeqCst) == generation
            },
            State::Stopped,
            caused_by,
            details,
        )
        .await;
    }

    /// Whether the start with `generation` may still launch the server: it is the newest
    /// start, and the instance is still Starting (no stop or kill came since).
    async fn still_starting(&self, generation: u64) -> bool {
        // the state first: a newer start's Starting comes with its generation
        self.state().await == State::Starting
            && self.launch_generation.load(Ordering::SeqCst) == generation
    }

    /// Sets the state to `new_state` if it is currently one of `expected`, and broadcasts
    /// it. Used to roll back failed starts and stops without overwriting a newer state.
    async fn set_state_if(
        &self,
        expected: &[State],
        new_state: State,
        caused_by: &CausedBy,
        details: &str,
    ) -> bool {
        self.set_state_when(
            |state| expected.contains(&state),
            new_state,
            caused_by,
            details,
        )
        .await
    }

    /// [`Self::set_state_if`], when `ok` holds for the current state (checked under the
    /// state lock).
    async fn set_state_when(
        &self,
        ok: impl FnOnce(State) -> bool,
        new_state: State,
        caused_by: &CausedBy,
        details: &str,
    ) -> bool {
        let name = self.name().await;
        let mut state = self.state.lock().await;
        if !ok(*state) {
            return false;
        }
        self.note_state_change(*state, new_state);
        self.content_after_state_change(*state, new_state);
        *state = new_state;
        self.event_broadcaster
            .send(self.state_event(&name, new_state, caused_by, details));
        true
    }

    /// Waits for a state transition to `target`. Returns an error if the instance stops
    /// first (when `target` is not Stopped).
    async fn wait_for_state(
        &self,
        mut rx: broadcast::Receiver<Event>,
        target: State,
    ) -> Result<(), Error> {
        let check = |state: State| -> Option<Result<(), Error>> {
            if state == target {
                Some(Ok(()))
            } else if state == State::Stopped {
                Some(Err(
                    eyre!("Server exited unexpectedly before starting").into()
                ))
            } else {
                None
            }
        };
        loop {
            match rx.recv().await {
                Ok(Event {
                    event_inner:
                        EventInner::InstanceEvent(InstanceEvent {
                            instance_uuid,
                            instance_event_inner: InstanceEventInner::StateTransition { to },
                            ..
                        }),
                    ..
                }) if instance_uuid == self.uuid => {
                    if let Some(result) = check(to) {
                        return result;
                    }
                }
                Ok(_) => {}
                // Missed some events: look at the current state instead.
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    if let Some(result) = check(self.state().await) {
                        return result;
                    }
                }
                Err(broadcast::error::RecvError::Closed) => {
                    return Err(eyre!("Event channel closed").into())
                }
            }
        }
    }

    /// Adds the arguments that select the server jar.
    async fn add_jar_args(
        &self,
        command: &mut Command,
        config: &RestoreConfig,
    ) -> Result<(), Error> {
        if let Flavour::NeoForge { build_version } = &config.flavour {
            let NeoForgeBuildVersion(build_version) = build_version
                .as_ref()
                .ok_or_else(|| eyre!("NeoForge version not found"))?;
            command.arg(installer_args_file(
                &self.path_to_instance,
                &["net", "neoforged", "neoforge", build_version.as_str()],
            ));
            return Ok(());
        }
        let Flavour::Forge { build_version } = &config.flavour else {
            command
                .arg("-jar")
                .arg(self.path_to_instance.join("server.jar"));
            return Ok(());
        };
        let ForgeBuildVersion(build_version) = build_version
            .as_ref()
            .ok_or_else(|| eyre!("Forge version not found"))?;
        match forge_launch(&config.version)? {
            ForgeLaunch::ArgsFile => {
                command.arg(installer_args_file(
                    &self.path_to_instance,
                    &["net", "minecraftforge", "forge", build_version.as_str()],
                ));
            }
            ForgeLaunch::Jar { prefix } => {
                let jar = find_jar(&self.path_to_instance, &prefix).await?;
                command.arg("-jar").arg(jar);
            }
        }
        Ok(())
    }

    /// Everything start() does after moving to Starting, as the start with `generation`
    /// (see [`Self::begin_start`]). On error the caller rolls the state back.
    async fn launch(&self, name: &str, caused_by: &CausedBy, generation: u64) -> Result<(), Error> {
        let doc = self.load_properties().await?;
        let settings = LaunchSettings::from_properties(&doc)?;
        self.sync_port_from(&doc).await;
        if !port_available(&settings.server_ip, settings.port) {
            return Err(Error {
                kind: ErrorKind::Internal,
                source: eyre!("Port {} is already in use", settings.port),
            });
        }

        // The instance may have been stopped or killed (e.g. on shutdown) while it was
        // getting ready, and maybe started again; launching the server now would leave an
        // untracked process behind.
        if !self.still_starting(generation).await {
            warn!(
                "[{}] Instance is no longer starting, not launching the server",
                name
            );
            return Err(eyre!("Server was stopped while it was starting").into());
        }

        let config = self.config.lock().await.clone();
        // Again, with the command line that is about to run: code execution may have been
        // turned off since start() checked.
        self.check_command_line(&config)?;
        // A world folder Java named in NFD would be left out of backups (macOS only).
        #[cfg(target_os = "macos")]
        {
            let level = doc
                .get("level-name")
                .filter(|level| !level.is_empty())
                .unwrap_or(crate::images::layout::DEFAULT_LEVEL_NAME)
                .to_string();
            let split = crate::images::layout::server_flavour(&config.flavour).splits_worlds();
            let (instance_name, root) = (name.to_string(), self.path_to_instance.clone());
            let _ = tokio::task::spawn_blocking(move || {
                name_world_folders_in_nfc(&instance_name, &root, &level, split)
            })
            .await;
        }
        let jre = config
            .java_cmd
            .as_ref()
            .map(PathBuf::from)
            .unwrap_or_else(|| java_binary(&self.path_to_runtimes, config.jre_major_version));

        let mut command = Command::new(&jre);
        command
            .arg(format!("-Xmx{}M", config.max_ram))
            .arg(format!("-Xms{}M", config.min_ram))
            .args(config.cmd_args.iter().filter(|s| !s.is_empty()));
        self.add_jar_args(&mut command, &config).await?;
        command.arg("nogui").current_dir(&self.path_to_instance);
        dont_spawn_terminal(&mut command)
            .stdout(Stdio::piped())
            .stdin(Stdio::piped())
            .stderr(Stdio::piped());

        // Spawn under the process lock and only while this start is still the one
        // Starting, so that a stop or kill that ran meanwhile is not lost, and a start
        // after it doesn't spawn a second process.
        let (stdout, stderr) = {
            let mut process = self.process.lock().await;
            if !self.still_starting(generation).await {
                return Err(eyre!("Server was stopped before its process started").into());
            }
            // never drop a process that runs: it would run on, out of Lodestone's reach
            if process.is_some() {
                return Err(eyre!("The server's process is still running").into());
            }
            let mut child = command
                .spawn()
                .context(format!("Failed to start the server with {}", jre.display()))?;
            let (Some(stdin), Some(stdout), Some(stderr)) =
                (child.stdin.take(), child.stdout.take(), child.stderr.take())
            else {
                let _ = child.start_kill();
                return Err(eyre!("Failed to take the stdio of the server process").into());
            };
            *self.stdin.lock().await = Some(stdin);
            *process = Some(child);
            (stdout, stderr)
        };

        tokio::task::spawn(self.clone().watch_output(
            stdout,
            stderr,
            caused_by.clone(),
            settings,
            name.to_string(),
        ));

        self.config.lock().await.has_started = true;
        if let Err(e) = self.write_config_to_file().await {
            warn!("[{}] Failed to save the instance config: {}", name, e);
        }
        Ok(())
    }

    /// Takes the child process and waits for its exit status.
    async fn reap_process(&self, name: &str) -> Option<ExitStatus> {
        let mut child = self.process.lock().await.take()?;
        match tokio::time::timeout(Duration::from_secs(30), child.wait()).await {
            Ok(Ok(status)) => Some(status),
            Ok(Err(e)) => {
                warn!(
                    "[{}] Failed to get the exit status of the server: {}",
                    name, e
                );
                None
            }
            Err(_) => {
                warn!(
                    "[{}] The server closed its output but did not exit, killing it",
                    name
                );
                let _ = child.kill().await;
                None
            }
        }
    }

    async fn connect_rcon(&self, password: String, port: u16, name: String) {
        let max_retry = 3;
        for i in 0..max_retry {
            let rcon = tokio::time::timeout(
                Duration::from_secs(10),
                <rcon::Connection<tokio::net::TcpStream>>::builder()
                    .enable_minecraft_quirks(true)
                    .connect(&format!("localhost:{}", port), &password),
            )
            .await;
            match rcon {
                Ok(Ok(rcon)) => {
                    if self.state().await == State::Running {
                        info!("[{}] Connected to RCON", name);
                        self.rcon_conn.lock().await.replace(rcon);
                    }
                    return;
                }
                Ok(Err(e)) => warn!(
                    "[{}] Failed to connect to RCON: {}, retry {}/{}",
                    name, e, i, max_retry
                ),
                Err(_) => warn!(
                    "[{}] Timed out connecting to RCON, retry {}/{}",
                    name, i, max_retry
                ),
            }
            tokio::time::sleep(Duration::from_secs(2_u64.pow(i))).await;
        }
    }

    /// Reads the server output until both streams end, then cleans up, and restarts the
    /// server if it crashed and restart on crash is on.
    async fn watch_output(
        self,
        stdout: impl AsyncRead + Unpin + Send + 'static,
        stderr: impl AsyncRead + Unpin + Send + 'static,
        caused_by: CausedBy,
        settings: LaunchSettings,
        name: String,
    ) {
        let (line_tx, mut line_rx) = mpsc::channel::<(String, bool)>(1024);
        tokio::task::spawn(forward_lines(stdout, true, line_tx.clone(), name.clone()));
        tokio::task::spawn(forward_lines(stderr, false, line_tx, name.clone()));

        // Player lookups call Mojang, so they run in their own task (in order) and never
        // block reading the output.
        let (player_tx, mut player_rx) = mpsc::unbounded_channel::<PlayerEvent>();
        let player_task = tokio::task::spawn({
            let this = self.clone();
            let online_mode = settings.online_mode;
            async move {
                while let Some(event) = player_rx.recv().await {
                    match event {
                        PlayerEvent::Joined(player_name) => {
                            // offline-mode names have no Mojang account
                            let uuid = if online_mode {
                                name_to_uuid(&player_name).await
                            } else {
                                None
                            };
                            let instance_name = this.name().await;
                            this.players_manager.lock().await.add_player(
                                MinecraftPlayer {
                                    name: player_name,
                                    uuid,
                                },
                                instance_name,
                            );
                        }
                        PlayerEvent::Left(player_name) => {
                            let instance_name = this.name().await;
                            this.players_manager
                                .lock()
                                .await
                                .remove_by_name(&player_name, instance_name);
                        }
                    }
                }
            }
        });

        let mut did_start = false;
        while let Some((line, is_stdout)) = line_rx.recv().await {
            if !is_stdout {
                warn!("[{}] {}", name, line.trim_end());
            }
            self.event_broadcaster.send(Event {
                event_inner: EventInner::InstanceEvent(InstanceEvent {
                    instance_uuid: self.uuid.clone(),
                    instance_event_inner: InstanceEventInner::InstanceOutput {
                        message: line.clone(),
                    },
                    instance_name: name.clone(),
                }),
                details: "".to_string(),
                snowflake: Snowflake::default(),
                caused_by: CausedBy::System,
            });

            if !did_start && parse_server_started(&line) {
                did_start = true;
                // A stop requested during startup wins over the "Done" line.
                if self
                    .set_state_if(
                        &[State::Starting],
                        State::Running,
                        &caused_by,
                        "Server started",
                    )
                    .await
                {
                    info!("[{}] Instance started", name);
                    match settings.rcon.clone() {
                        Some((password, port)) => {
                            tokio::task::spawn({
                                let this = self.clone();
                                let name = name.clone();
                                async move { this.connect_rcon(password, port, name).await }
                            });
                        }
                        None => {
                            warn!("RCON is not enabled or misconfigured, skipping");
                            self.rcon_conn.lock().await.take();
                        }
                    }
                }
            }

            if let Some(system_msg) = parse_system_msg(&line) {
                self.event_broadcaster.send(Event {
                    event_inner: EventInner::InstanceEvent(InstanceEvent {
                        instance_uuid: self.uuid.clone(),
                        instance_event_inner: InstanceEventInner::SystemMessage { message: line },
                        instance_name: name.clone(),
                    }),
                    details: "".to_string(),
                    snowflake: Snowflake::default(),
                    caused_by: CausedBy::System,
                });
                if let Some(player_name) = parse_player_joined(&system_msg) {
                    let _ = player_tx.send(PlayerEvent::Joined(player_name));
                } else if let Some(player_name) = parse_player_left(&system_msg) {
                    let _ = player_tx.send(PlayerEvent::Left(player_name));
                }
            } else if let Some(PlayerMessage { player, message }) = parse_player_msg(&line) {
                self.event_broadcaster.send(Event {
                    event_inner: EventInner::InstanceEvent(InstanceEvent {
                        instance_uuid: self.uuid.clone(),
                        instance_event_inner: InstanceEventInner::PlayerMessage {
                            player,
                            player_message: message,
                        },
                        instance_name: name.clone(),
                    }),
                    details: "".to_string(),
                    snowflake: Snowflake::default(),
                    caused_by: CausedBy::System,
                });
            }
        }

        // Both streams have ended: the server is gone.
        info!("Instance {} process shutdown", name);
        drop(player_tx);
        let _ = player_task.await;
        let exit_status = self.reap_process(&name).await;
        self.stdin.lock().await.take();
        self.rcon_conn.lock().await.take();
        let stop_requested = self.stop_requested.swap(false, Ordering::SeqCst);
        if let Err(e) = self
            .transition(
                StateAction::InstanceStop,
                &caused_by,
                "Server stopping because its process exited",
            )
            .await
        {
            error!("[{}] Failed to mark the instance as stopped: {}", name, e);
        }
        self.players_manager.lock().await.clear(name.clone());

        let crashed = !stop_requested && exit_status.is_some_and(|s| !s.success());
        if !crashed {
            return;
        }
        if let Some(status) = exit_status {
            warn!("[{}] The server exited unexpectedly ({})", name, status);
        }
        // Only restart servers that started successfully, so a broken setup doesn't loop.
        if did_start && self.config.lock().await.restart_on_crash {
            if crate::shutdown::has_begun() {
                info!(
                    "[{}] Not restarting the server: Lodestone Core is shutting down",
                    name
                );
                return;
            }
            info!("[{}] Restarting the server because it crashed", name);
            tokio::time::sleep(Duration::from_secs(5)).await;
            // start() refuses too, but this needs no error in the log
            if crate::shutdown::has_begun() {
                return;
            }
            if self.state().await == State::Stopped {
                // a backup that began meanwhile holds off starts; wait for it a while
                if let Err(e) = self
                    .start_waiting(CausedBy::System, false, CRASH_RESTART_LOCK_WAIT)
                    .await
                {
                    error!(
                        "[{}] Failed to restart the server after a crash: {}",
                        name, e
                    );
                }
            }
        }
    }
}

impl MinecraftInstance {
    /// Whether the server's command line runs code that only runs while code execution is
    /// on (see [`custom_command_line`]).
    pub async fn has_custom_command_line(&self) -> bool {
        custom_command_line(&*self.config.lock().await, &self.path_to_runtimes).is_some()
    }

    /// Refuses a command line with code Lodestone did not choose while code execution is
    /// off, as the code execution setting promises.
    fn check_command_line(&self, config: &RestoreConfig) -> Result<(), Error> {
        if self.code_execution.is_enabled() {
            return Ok(());
        }
        match custom_command_line(config, &self.path_to_runtimes) {
            Some(what) => Err(custom_command_line_refused(what)),
            None => Ok(()),
        }
    }

    /// [`TServer::start`], waiting up to `lock_wait` for a change, backup or restore that
    /// holds off starts (`lock_stopped`) to end; with a zero wait, failing at once.
    ///
    /// Boxed, as `start` is: the crash restart in `watch_output`, which `launch` spawns,
    /// calls it, and the cycle needs a named `Send` future.
    fn start_waiting(
        &self,
        cause_by: CausedBy,
        block: bool,
        lock_wait: Duration,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), Error>> + Send + '_>> {
        Box::pin(async move {
            // the shutdown stops only the servers it finds running
            crate::shutdown::refuse_start()?;
            // Every start (from a user, auto start at boot, a restart or the restart after a
            // crash) comes through here.
            self.check_command_line(&*self.config.lock().await)?;
            // Minecraft only runs once the user agreed to its EULA; never accept it here.
            super::eula::require_eula_accepted(&self.path_to_instance).await?;
            // Changing the version or modpack, or backing up or restoring the server, holds
            // this (see `lock_stopped`), so don't start meanwhile.
            let busy = || Error {
                kind: ErrorKind::BadRequest,
                source: eyre!(
                    "Cannot start the server while it is being changed, backed up or restored"
                ),
            };
            let version_guard = if lock_wait.is_zero() {
                self.version_change_lock.try_lock().map_err(|_| busy())?
            } else {
                let guard = tokio::time::timeout(lock_wait, self.version_change_lock.lock())
                    .await
                    .map_err(|_| busy())?;
                // the core began shutting down while this waited (the backup holding the
                // lock was cancelled): starting now would leave a server behind
                crate::shutdown::refuse_start()?;
                guard
            };
            // With nothing changing the server now, record what changed outside Lodestone.
            let images = crate::images::global();
            if let Some(images) = &images {
                self.check_content_before_start(images).await;
            }
            // Subscribe first, so a server that exits right away can't be missed.
            let rx = block.then(|| self.event_broadcaster.subscribe());
            // Before the state leaves Stopped: the stop of a run that ends at once must
            // come after this, or it would leave the server noted as running.
            let noted = match &images {
                Some(images) => images.server_started(&self.uuid).await,
                None => false,
            };
            let generation = match self.begin_start(&cause_by).await {
                Ok(generation) => generation,
                Err(e) => {
                    if let (Some(images), true) = (&images, noted) {
                        images.start_refused(&self.uuid).await;
                    }
                    return Err(e);
                }
            };
            drop(version_guard);
            // Again, now that the state says Starting: the shutdown, once begun, either sees
            // this server starting (and kills it), or began first and is refused here.
            if let Err(e) = crate::shutdown::refuse_start() {
                self.roll_back_start(generation, &cause_by, "Lodestone Core is shutting down")
                    .await;
                return Err(e);
            }
            self.stop_requested.store(false, Ordering::SeqCst);

            let name = self.name().await;
            if let Err(e) = self.launch(&name, &cause_by, generation).await {
                error!("[{}] Failed to start server: {}", name, e);
                self.roll_back_start(generation, &cause_by, "Failed to start server")
                    .await;
                return Err(e);
            }

            match rx {
                Some(rx) => self.wait_for_state(rx, State::Running).await,
                None => Ok(()),
            }
        })
    }
}

/// How long a start waits for the record of the server's last stop (see
/// [`MinecraftInstance::content_after_state_change`]) before checking its content anyway.
const STOP_RECORD_WAIT: Duration = crate::images::check::GATE_WAIT;

/// Content images around starts and stops (`docs/instance-images.md`, "When images are
/// recorded"; `crate::images::check`). None of this ever fails or holds up the state
/// machine: errors are logged.
impl MinecraftInstance {
    /// The server as images see it now, with its backup policy's excludes.
    async fn image_context(&self, images: &ImageService) -> InstanceContext {
        crate::images::context_with_policy(images.root(), self).await
    }

    /// Before a start, with starts held off: waits a while for the record of the last
    /// stop, then records anything queued and whatever changed outside Lodestone
    /// ([`ImageService::before_start`]). Never fails the start.
    ///
    /// When the last run was never taken in (the core stopped while the server ran, and
    /// this start came before the startup sweep reached it), what that run wrote is taken
    /// into the baseline instead ([`ImageService::after_restart`]), as the sweep would:
    /// comparing would record it as "Changed outside Lodestone".
    pub(crate) async fn check_content_before_start(&self, images: &std::sync::Arc<ImageService>) {
        if !ImageService::accepts(&self.uuid) {
            return;
        }
        if !images.wait_for_stops(&self.uuid, STOP_RECORD_WAIT).await {
            warn!(
                "The content of {} is still being recorded after its last stop; checking it anyway",
                self.uuid
            );
        }
        let ctx = self.image_context(images).await;
        if ctx.running {
            // a start of a server that runs already, which is refused right after this:
            // its files are the server's own until it stops
            return;
        }
        let (root, uuid) = (images.root().to_path_buf(), self.uuid.clone());
        let last_run_taken_in =
            tokio::task::spawn_blocking(move || crate::images::state::load(&root, &uuid))
                .await
                .map(|state| state.running_since.is_none())
                .unwrap_or(true);
        if !last_run_taken_in {
            // In its own task, so a start that stops waiting never cuts a record short.
            let task = tokio::spawn({
                let images = images.clone();
                async move { images.after_restart(ctx).await }
            });
            match tokio::time::timeout(STOP_RECORD_WAIT, task).await {
                Ok(Ok(Ok(()))) => {}
                Ok(Ok(Err(e))) => warn!(
                    "Failed to update the content of {} before it starts: {}",
                    self.uuid, e.source
                ),
                Ok(Err(e)) => warn!(
                    "Failed to update the content of {} before it starts: {e}",
                    self.uuid
                ),
                Err(_) => warn!(
                    "The content of {} is still being updated; starting it meanwhile",
                    self.uuid
                ),
            }
            return;
        }
        if let Err(e) = images.before_start(ctx).await {
            warn!(
                "Failed to check the content of {} before it starts: {}",
                self.uuid, e.source
            );
        }
    }

    /// Called with the state lock held at every state change: when the server stops
    /// (normally, by crashing, or killed; or a start that never launched), takes its
    /// content baseline again in the background, so what it wrote while it ran makes no
    /// image ([`ImageService::server_stopped`]).
    fn content_after_state_change(&self, previous: State, new: State) {
        let stopped = |state: State| matches!(state, State::Stopped | State::Error);
        if !stopped(new) || stopped(previous) {
            return;
        }
        if let Some(images) = crate::images::global() {
            self.content_after_stop(images);
        }
    }

    /// [`Self::content_after_state_change`] once the server stopped, with `images`.
    pub(crate) fn content_after_stop(&self, images: std::sync::Arc<ImageService>) {
        if !ImageService::accepts(&self.uuid) {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let pending = images.begin_stop(&self.uuid);
        let this = self.clone();
        runtime.spawn(async move {
            let _pending = pending;
            let ctx = this.image_context(&images).await;
            if let Err(e) = images.server_stopped(ctx).await {
                warn!(
                    "Failed to update the content of {} after it stopped: {}",
                    this.uuid, e.source
                );
            }
        });
    }
}

#[async_trait::async_trait]
impl TServer for MinecraftInstance {
    async fn start(&self, cause_by: CausedBy, block: bool) -> Result<(), Error> {
        self.start_waiting(cause_by, block, Duration::ZERO).await
    }

    async fn stop(&self, cause_by: CausedBy, block: bool) -> Result<(), Error> {
        let rx = block.then(|| self.event_broadcaster.subscribe());
        let previous = self
            .transition(StateAction::UserStop, &cause_by, "Stopping server")
            .await?;
        self.stop_requested.store(true, Ordering::SeqCst);
        let name = self.name().await;

        let write_result = {
            let process = self.process.lock().await;
            if process.is_none() {
                // Still getting ready: nothing runs yet, and start() won't launch the
                // server now that the state changed.
                self.set_state_if(
                    &[State::Stopping],
                    State::Stopped,
                    &cause_by,
                    "Server stopped",
                )
                .await;
                return Ok(());
            }
            match self.stdin.lock().await.as_mut() {
                Some(stdin) => match stdin.write_all(b"stop\n").await {
                    Ok(()) => stdin.flush().await,
                    Err(e) => Err(e),
                },
                None => Err(std::io::Error::other("stdin not available")),
            }
        };
        if let Err(e) = write_result {
            error!("[{}] Failed to stop instance: {}", name, e);
            self.stop_requested.store(false, Ordering::SeqCst);
            self.set_state_if(
                &[State::Stopping],
                previous,
                &cause_by,
                "Failed to stop server",
            )
            .await;
            return Err(color_eyre::Report::new(e)
                .wrap_err("Failed to write to stdin")
                .into());
        }
        self.rcon_conn.lock().await.take();

        match rx {
            Some(rx) => self.wait_for_state(rx, State::Stopped).await,
            None => Ok(()),
        }
    }

    async fn restart(&self, caused_by: CausedBy, block: bool) -> Result<(), Error> {
        if block {
            self.stop(caused_by.clone(), block).await?;
            self.start(caused_by, block).await
        } else {
            self.state
                .lock()
                .await
                .try_new_state(StateAction::UserStop, None)?;

            let this = self.clone();
            tokio::task::spawn(async move {
                let name = this.name().await;
                if let Err(e) = this.stop(caused_by.clone(), true).await {
                    error!("[{}] Failed to stop the server for a restart: {}", name, e);
                    return;
                }
                if let Err(e) = this.start(caused_by, false).await {
                    error!("[{}] Failed to start the server for a restart: {}", name, e);
                }
            });
            Ok(())
        }
    }

    async fn kill(&self, cause_by: CausedBy) -> Result<(), Error> {
        let name = self.name().await;

        if self.state().await == State::Stopped {
            warn!("[{}] Instance is already stopped", name);
            return Err(eyre!("Server is already stopped").into());
        }
        self.stop_requested.store(true, Ordering::SeqCst);
        let mut process = self.process.lock().await;
        if let Some(process) = process.as_mut() {
            // The output task sees the process end and moves the state to Stopped.
            process
                .kill()
                .await
                .context("Failed to kill process")
                .map_err(|e| {
                    error!("[{}] Failed to kill instance: {}", name, e);
                    self.stop_requested.store(false, Ordering::SeqCst);
                    e
                })?;
        } else {
            error!(
                "[{}] Process not available, assuming instance is stopped",
                name
            );
            self.set_state_if(
                &[
                    State::Starting,
                    State::Running,
                    State::Stopping,
                    State::Error,
                ],
                State::Stopped,
                &cause_by,
                "Server killed",
            )
            .await;
            Err(eyre!("Process not available, assuming server is stopped"))?;
        }
        Ok(())
    }

    async fn state(&self) -> State {
        *self.state.lock().await
    }

    async fn send_command(&self, command: &str, cause_by: CausedBy) -> Result<(), Error> {
        let name = self.name().await;
        if self.state().await == State::Stopped {
            return Err(eyre!("Server is stopped").into());
        }
        let mut stdin = self.stdin.lock().await;
        let Some(stdin) = stdin.as_mut() else {
            let err_msg = "Failed to write to stdin because stdin is None. Please report this bug.";
            error!("[{}] {}", name, err_msg);
            return Err(eyre!(err_msg).into());
        };
        let previous = if command.trim() == "stop" {
            let previous = self
                .transition(StateAction::UserStop, &cause_by, "Stopping server")
                .await?;
            self.stop_requested.store(true, Ordering::SeqCst);
            Some(previous)
        } else {
            None
        };
        let result = match stdin.write_all(format!("{}\n", command).as_bytes()).await {
            Ok(()) => stdin.flush().await,
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            warn!("[{}] Failed to send command to instance: {}", name, e);
            if let Some(previous) = previous {
                self.stop_requested.store(false, Ordering::SeqCst);
                self.set_state_if(
                    &[State::Stopping],
                    previous,
                    &cause_by,
                    "Failed to stop server",
                )
                .await;
            }
            return Err(color_eyre::Report::new(e)
                .wrap_err("Failed to send command to server")
                .into());
        }
        Ok(())
    }

    async fn monitor(&self) -> MonitorReport {
        // Only the process is refreshed: the report has none of the system's memory
        // figures, which would cost a read of the system's memory counters every second.
        let mut sys = self.system.lock().await;
        if let Some(pid) = self.process.lock().await.as_ref().and_then(|p| p.id()) {
            // Same data the old `refresh_process` refreshed; dead processes are not removed.
            sys.refresh_processes_specifics(
                ProcessesToUpdate::Some(&[Pid::from_u32(pid)]),
                false,
                ProcessRefreshKind::nothing()
                    .with_memory()
                    .with_cpu()
                    .with_disk_usage(),
            );
            let cpu_count = sys.cpus().len().max(1) as f32;
            if let Some(proc) = sys.process(Pid::from_u32(pid)) {
                MonitorReport {
                    memory_usage: Some(proc.memory()),
                    disk_usage: Some(proc.disk_usage().into()),
                    cpu_usage: Some(proc.cpu_usage() / cpu_count),
                    start_time: Some(proc.start_time()),
                }
            } else {
                MonitorReport::default()
            }
        } else {
            MonitorReport::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_broadcaster::EventBroadcaster;
    use crate::global_settings::CodeExecutionSwitch;
    use crate::traits::t_configurable::GameType;
    use crate::types::{DotLodestoneConfig, InstanceUuid};

    /// A vanilla instance restored from files in a temporary folder, never started: its
    /// Java is a path that doesn't exist, and code execution is off.
    async fn instance() -> (tempfile::TempDir, MinecraftInstance) {
        static LODESTONE_DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
        let lodestone = LODESTONE_DIR.get_or_init(|| tempfile::tempdir().unwrap());
        crate::prelude::try_init_paths(lodestone.path().to_owned()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("instance");
        std::fs::create_dir_all(&root).unwrap();
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let java = root.join("no-java-here");
        std::fs::write(
            root.join(".lodestone_minecraft_config.json"),
            serde_json::json!({
                "name": "Survival", "version": "1.21.1", "flavour": "vanilla",
                "description": "", "cmd_args": [], "java_cmd": java,
                "port": port, "min_ram": 1024, "max_ram": 2048, "auto_start": false,
                "restart_on_crash": false, "backup_period": null, "jre_major_version": 21,
                "has_started": false
            })
            .to_string(),
        )
        .unwrap();
        std::fs::write(
            root.join("server.properties"),
            format!("server-ip=127.0.0.1\nserver-port={port}\n"),
        )
        .unwrap();
        let (broadcaster, _) = EventBroadcaster::new(64);
        let instance = MinecraftInstance::restore(
            root,
            DotLodestoneConfig::new(InstanceUuid::default(), GameType::MinecraftJava),
            broadcaster,
            CodeExecutionSwitch::new(false),
        )
        .await
        .unwrap();
        (dir, instance)
    }

    /// LS-128: a start that was stopped before its process spawned never spawns one, even
    /// once another start is Starting; and it leaves that start's state alone.
    #[tokio::test]
    async fn a_stopped_start_never_launches_after_a_newer_start() {
        let (_dir, instance) = instance().await;
        let cause = CausedBy::System;
        let first = instance.begin_start(&cause).await.unwrap();
        assert!(instance.still_starting(first).await);
        // stopped while still getting ready: nothing runs yet
        instance.stop(cause.clone(), false).await.unwrap();
        assert_eq!(instance.state().await, State::Stopped);
        assert!(!instance.still_starting(first).await);

        let second = instance.begin_start(&cause).await.unwrap();
        assert_eq!(instance.state().await, State::Starting);
        assert!(!instance.still_starting(first).await);
        assert!(instance.still_starting(second).await);
        // the first start's launch gives up before it gets to the process
        let error = instance.launch("test", &cause, first).await.unwrap_err();
        assert!(
            error.source.to_string().contains("stopped"),
            "{}",
            error.source
        );
        assert!(instance.process.lock().await.is_none());
        // and its roll back leaves the newer start Starting
        instance
            .roll_back_start(first, &cause, "Failed to start server")
            .await;
        assert_eq!(instance.state().await, State::Starting);

        // a kill before the newer start spawns stops it as surely
        assert!(instance.kill(cause.clone()).await.is_err());
        assert_eq!(instance.state().await, State::Stopped);
        assert!(!instance.still_starting(second).await);
        instance
            .roll_back_start(second, &cause, "Failed to start server")
            .await;
        assert_eq!(instance.state().await, State::Stopped);
    }

    fn settings(text: &str) -> Result<LaunchSettings, Error> {
        LaunchSettings::from_properties(&PropertiesDocument::parse(text).0)
    }

    #[test]
    fn launch_settings_from_properties() {
        let s = settings("server-port=25570\nonline-mode=false\nenable-rcon=true\nrcon.password=pw\nrcon.port=25580\n").unwrap();
        assert_eq!(s.port, 25570);
        assert!(!s.online_mode);
        assert_eq!(s.rcon, Some(("pw".to_string(), 25580)));

        let s = settings("").unwrap();
        assert_eq!(s.port, DEFAULT_PORT);
        assert!(s.online_mode);
        assert_eq!(s.rcon, None);

        // RCON without a password does not start
        let s = settings("enable-rcon=true\nrcon.password=\n").unwrap();
        assert_eq!(s.rcon, None);

        // read as Minecraft reads them: only `true` is on, nothing trimmed
        for off in [
            "online-mode=\\ true\n",
            "online-mode=\\ttrue\n",
            "online-mode=\u{a0}true\n",
            "online-mode=yes\n",
            "online-mode=\n",
        ] {
            assert!(!settings(off).unwrap().online_mode, "{off:?}");
        }
        assert!(settings("online-mode = TRUE\n").unwrap().online_mode);
        assert!(settings("enable-rcon=\\ true\nrcon.password=pw\n")
            .unwrap()
            .rcon
            .is_none());

        assert!(settings("server-port=70000\n").is_err());
        assert!(settings("server-port=abc\n").is_err());
    }

    fn config(java_cmd: Option<&str>, cmd_args: &[&str]) -> RestoreConfig {
        RestoreConfig {
            name: "server".to_string(),
            version: "1.20.1".to_string(),
            flavour: Flavour::Vanilla,
            description: String::new(),
            cmd_args: cmd_args.iter().map(|a| a.to_string()).collect(),
            java_cmd: java_cmd.map(str::to_string),
            port: 25565,
            min_ram: 1024,
            max_ram: 2048,
            auto_start: false,
            restart_on_crash: false,
            backup_period: None,
            jre_major_version: 17,
            has_started: false,
            modpack: None,
        }
    }

    #[test]
    fn custom_command_lines() {
        let runtimes = Path::new("/data/.lodestone/bin");
        let managed = java_binary(runtimes, 17);
        let managed = managed.to_str().unwrap();
        let other_managed = java_binary(runtimes, 21);
        let other_managed = other_managed.to_str().unwrap();
        let custom =
            |java_cmd, args: &[&str]| custom_command_line(&config(java_cmd, args), runtimes);

        // Lodestone's own Java, of any version, with no extra arguments
        assert_eq!(custom(None, &[]), None);
        assert_eq!(custom(Some(managed), &[]), None);
        assert_eq!(custom(Some(other_managed), &[""]), None);
        let managed_exe = format!("{managed}.exe");
        assert_eq!(
            custom(Some(&managed_exe), &[]),
            None,
            "the same file on Windows"
        );

        assert_eq!(custom(Some("java"), &[]), Some("a custom Java command"));
        assert_eq!(
            custom(Some("/usr/bin/java"), &[]),
            Some("a custom Java command")
        );
        // something else in the runtimes folder, or a way out of it
        for cmd in [
            "/data/.lodestone/bin/java/jre17/run.sh",
            "/data/.lodestone/bin/java/jrex/bin/java",
            "/data/.lodestone/bin/java/jre17/../../../evil/Contents/Home/bin/java",
        ] {
            assert_eq!(
                custom(Some(cmd), &[]),
                Some("a custom Java command"),
                "{cmd}"
            );
        }
        assert_eq!(
            custom(Some(managed), &["-javaagent:/x/agent.jar"]),
            Some("custom Java arguments")
        );
        assert_eq!(
            custom(Some("/x/script"), &["-Dx=y"]),
            Some("a custom Java command and Java arguments")
        );
    }

    #[test]
    fn forge_launch_by_version() {
        let jar = |prefix: &str| ForgeLaunch::Jar {
            prefix: prefix.to_string(),
        };
        assert_eq!(forge_launch("1.20.1").unwrap(), ForgeLaunch::ArgsFile);
        assert_eq!(forge_launch("1.17").unwrap(), ForgeLaunch::ArgsFile);
        assert_eq!(forge_launch("1.21.11").unwrap(), ForgeLaunch::ArgsFile);
        // year-based versions are modern, whatever their second number
        assert_eq!(forge_launch("26.1").unwrap(), ForgeLaunch::ArgsFile);
        assert_eq!(forge_launch("26.1.2").unwrap(), ForgeLaunch::ArgsFile);
        assert_eq!(forge_launch("26.3").unwrap(), ForgeLaunch::ArgsFile);
        assert_eq!(forge_launch("1.16.5").unwrap(), jar("forge-1.16.5-"));
        assert_eq!(forge_launch("1.12.2").unwrap(), jar("forge-1.12.2-"));
        assert_eq!(
            forge_launch("1.7.10_pre4").unwrap(),
            jar("forge-1.7.10_pre4-")
        );
        assert_eq!(forge_launch("1.6.4").unwrap(), jar("minecraftforge"));
        assert!(forge_launch("").is_err());
        assert!(forge_launch("1").is_err());
        assert!(forge_launch("abc").is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn world_folders_get_the_nfc_spelling() {
        const NFC: &str = "D\u{fc}nya";
        const NFD: &str = "Du\u{308}nya";
        let listed = |root: &Path| {
            let mut names: Vec<String> = std::fs::read_dir(root)
                .unwrap()
                .flatten()
                .map(|entry| entry.file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        };

        // a folder Java 17 made is renamed, with what is in it
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join(NFD).join("region")).unwrap();
        std::fs::write(root.join(NFD).join("level.dat"), b"level").unwrap();
        name_world_folders_in_nfc("test", root, NFC, false);
        assert_eq!(listed(root), [NFC]);
        assert_eq!(
            std::fs::read(root.join(NFC).join("level.dat")).unwrap(),
            b"level"
        );

        // and so are the Bukkit family's nether and end
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for suffix in ["", "_nether", "_the_end"] {
            std::fs::create_dir(root.join(format!("{NFD}{suffix}"))).unwrap();
        }
        name_world_folders_in_nfc("test", root, NFC, true);
        assert_eq!(
            listed(root),
            [
                NFC.to_string(),
                format!("{NFC}_nether"),
                format!("{NFC}_the_end")
            ]
        );

        // a level without a folder gets one in NFC, which Java's NFD spelling then opens
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        name_world_folders_in_nfc("test", root, NFC, false);
        assert_eq!(listed(root), [NFC]);
        std::fs::create_dir_all(root.join(NFD)).unwrap();
        std::fs::write(root.join(NFD).join("level.dat"), b"level").unwrap();
        assert_eq!(listed(root), [NFC]);

        // ASCII names, and folders already spelled in NFC, are left alone
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        name_world_folders_in_nfc("test", root, "world", false);
        assert!(listed(root).is_empty());
        std::fs::create_dir(root.join(NFC)).unwrap();
        std::fs::write(root.join(NFC).join("level.dat"), b"level").unwrap();
        name_world_folders_in_nfc("test", root, NFC, false);
        assert_eq!(listed(root), [NFC]);
    }
}
