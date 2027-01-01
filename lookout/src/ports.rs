use std::collections::HashMap;
use std::io::{self, ErrorKind};
use std::net::{Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::container::{Cmd, port_free};
use crate::lists::PortRow;

// The watch must end with its input, because killing docker leaves it running in the container.
const WATCH: &str = r#"
exec 3<&0
{ cat <&3; kill $$; } >/dev/null 2>&1 &
session() {
	pid=$1
	while [ "${pid:-0}" -gt 1 ]; do
		{ read -r program; read -r flag; read -r name; } <<-END
			$(tr '\0' '\n' <"/proc/$pid/cmdline" | head -n 3)
		END
		case "${program##*/} $flag" in "abduco -n" | "abduco -A") echo "$name"; return ;; esac
		pid=$(awk '$1 == "PPid:" { print $2 }' "/proc/$pid/status")
	done
}
old=none
while :; do
	now=$(awk '$4 == "0A" { print $2, $10 }' /proc/net/tcp /proc/net/tcp6 | sort)
	if [ "$now" != "$old" ]; then
		old=$now
		sockets=$(ls -l /proc/[0-9]*/fd | awk '/^\/proc/ { split($0, p, "/") } / -> socket:/ { gsub(/[^0-9]/, "", $NF); print $NF, p[3] }')
		echo "$now" | while read -r address inode; do
			[ -n "$address" ] || continue
			echo "$address $(session "$(echo "$sockets" | awk -v i="$inode" '$1 == i { print $2; exit }')")"
		done
		echo
	fi
	sleep 1
done 2>/dev/null"#;

/// A server in the container; `ip` is the address that reaches it from inside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listener {
    pub port: u16,
    pub ip: &'static str,
    pub session: Option<String>,
}

/// Prints the dev container settings saved on the container; `parse_user` reads them.
pub fn user_cmd(id: &str) -> Cmd {
    Cmd::new(
        "docker",
        &[
            "inspect",
            "--format",
            "{{index .Config.Labels \"devcontainer.metadata\"}}",
            id,
        ],
    )
}

/// The user sessions run as; empty means the container's own user.
pub fn parse_user(metadata: &str) -> String {
    let settings: serde_json::Value = serde_json::from_str(metadata).unwrap_or_default();
    let all = settings
        .as_array()
        .map_or(std::slice::from_ref(&settings), Vec::as_slice);
    all.iter()
        .rev()
        .find_map(|s| s.get("remoteUser")?.as_str())
        .unwrap_or_default()
        .to_string()
}

/// Prints the servers in the container when it starts and each time they change; `Listing` reads them.
// Only the user who runs the sessions can see which process holds a port; root in a container can't.
pub fn watch_cmd(id: &str, user: &str) -> Cmd {
    Cmd::new("docker", &["exec", "-i", "-u", user, id, "sh", "-c", WATCH])
}

pub fn connect_cmd(id: &str, listener: &Listener) -> Cmd {
    let port = listener.port.to_string();
    Cmd::new("docker", &["exec", "-i", id, "nc", listener.ip, &port])
}

/// Collects the lines of `watch_cmd` and hands out each full list.
#[derive(Default)]
pub struct Listing(Vec<Listener>);

impl Listing {
    pub fn add(&mut self, line: &str) -> Option<Vec<Listener>> {
        let line = line.trim();
        if line.is_empty() {
            let mut list = std::mem::take(&mut self.0);
            list.sort_by_key(|l| (l.port, l.ip == "::1"));
            list.dedup_by_key(|l| l.port);
            return Some(list);
        }
        let (address, session) = line.split_once(' ').unwrap_or((line, ""));
        let (ip, port) = address.split_once(':')?;
        self.0.push(Listener {
            port: u16::from_str_radix(port, 16).ok()?,
            ip: reached_at(ip)?,
            session: (!session.is_empty()).then(|| session.to_string()),
        });
        None
    }
}

fn reached_at(ip: &str) -> Option<&'static str> {
    match ip {
        "00000000"
        | "0100007F"
        | "0000000000000000FFFF000000000000"
        | "0000000000000000FFFF00000100007F" => Some("127.0.0.1"),
        "00000000000000000000000000000000" | "00000000000000000000000001000000" => Some("::1"),
        _ => None,
    }
}

#[derive(Default)]
struct Connections {
    closed: bool,
    next: u64,
    running: HashMap<u64, Child>,
}

/// Passes connections on its ports to a command each; dropping it frees the ports and ends them.
struct Relay {
    connections: Arc<Mutex<Connections>>,
    entries: Vec<(SocketAddr, JoinHandle<()>)>,
}

impl Relay {
    fn start(listeners: Vec<TcpListener>, connect: Cmd) -> io::Result<Relay> {
        let mut relay = Relay {
            connections: Arc::default(),
            entries: Vec::new(),
        };
        for listener in listeners {
            let address = listener.local_addr()?;
            let connections = relay.connections.clone();
            let connect = connect.clone();
            let accept =
                thread::Builder::new().spawn(move || accept(&listener, &connect, &connections))?;
            relay.entries.push((address, accept));
        }
        Ok(relay)
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        {
            let mut connections = lock(&self.connections);
            connections.closed = true;
            for child in connections.running.values_mut() {
                let _ = child.kill();
            }
        }
        for (address, accept) in self.entries.drain(..) {
            // A thread waiting for a connection only wakes up for one.
            let _ = TcpStream::connect(address);
            let _ = accept.join();
        }
    }
}

fn lock(connections: &Mutex<Connections>) -> MutexGuard<'_, Connections> {
    connections.lock().unwrap_or_else(PoisonError::into_inner)
}

fn accept(listener: &TcpListener, connect: &Cmd, connections: &Arc<Mutex<Connections>>) {
    loop {
        let client = listener.accept();
        if lock(connections).closed {
            return;
        }
        match client {
            Ok((client, _)) => {
                let (connect, connections) = (connect.clone(), connections.clone());
                let _ =
                    thread::Builder::new().spawn(move || serve(&client, &connect, &connections));
            }
            // Out of open files: without a pause this would spin.
            Err(_) => thread::sleep(Duration::from_millis(100)),
        }
    }
}

fn serve(client: &TcpStream, connect: &Cmd, connections: &Mutex<Connections>) {
    let Ok(mut child) = Command::new(&connect.program)
        .args(&connect.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    let mut input = child.stdin.take().expect("stdin is piped");
    let mut output = child.stdout.take().expect("stdout is piped");
    let number = {
        let mut connections = lock(connections);
        if connections.closed {
            let _ = child.kill();
        }
        let number = connections.next;
        connections.next += 1;
        connections.running.insert(number, child);
        number
    };
    thread::scope(|scope| {
        scope.spawn(move || {
            let mut from = client;
            let _ = io::copy(&mut from, &mut input);
        });
        let mut to = client;
        let _ = io::copy(&mut output, &mut to);
        let _ = client.shutdown(Shutdown::Both);
    });
    let child = lock(connections).running.remove(&number);
    if let Some(mut child) = child {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// A port on the Mac that leads to a server in the container.
struct Forward {
    host: u16,
    line: String,
    listener: Listener,
    _relay: Relay,
}

/// A task whose server wants a port that is taken on the Mac.
#[derive(Debug, PartialEq, Eq)]
pub struct Refused {
    pub task: String,
    pub port: u16,
    pub by: String,
}

/// The ports open on the Mac for one container.
#[derive(Default)]
pub struct Forwards {
    open: Vec<Forward>,
    refused: Vec<Listener>,
    listed_before: bool,
}

impl Forwards {
    pub fn rows(&self) -> Vec<PortRow> {
        let row = |f: &Forward| PortRow {
            host: f.host,
            container: f.listener.port,
            remapped: f.host != f.listener.port,
            listening: true,
            line: f.line.clone(),
        };
        self.open.iter().map(row).collect()
    }

    /// False until the first list of servers came.
    pub fn listed(&self) -> bool {
        self.listed_before
    }

    /// Opens and closes ports to match the servers, and returns the tasks to stop.
    pub fn update(
        &mut self,
        listeners: &[Listener],
        is_task: impl Fn(&str) -> bool,
        owner: impl Fn(u16) -> String,
        connect: impl Fn(&Listener) -> Cmd,
    ) -> Vec<Refused> {
        self.open.retain(|f| listeners.contains(&f.listener));
        self.refused.retain(|l| listeners.contains(l));
        let mut refused = Vec::new();
        for listener in listeners {
            if self.refused.contains(listener) || self.open.iter().any(|f| f.listener == *listener)
            {
                continue;
            }
            let port = listener.port;
            let (sockets, line) = match bind(port) {
                Ok(sockets) => (Some(sockets), started_by(listener)),
                Err(e) if e.kind() == ErrorKind::AddrInUse => {
                    let by = owner(port);
                    let task = listener.session.as_deref().filter(|name| is_task(name));
                    // A task that ran before the project was opened did not just take the port.
                    if let Some(task) = task.filter(|_| self.listed_before) {
                        refused.push(Refused {
                            task: task.to_string(),
                            port,
                            by,
                        });
                        self.refused.push(listener.clone());
                        continue;
                    }
                    (
                        next_free(port, listeners),
                        format!("{port} is taken by {by}"),
                    )
                }
                // macOS gives ports below 1024 on localhost only to root.
                Err(_) => (
                    next_free(port, listeners),
                    format!("macOS does not let apps use {port}"),
                ),
            };
            let Some(sockets) = sockets else { continue };
            let Some(host) = sockets.first().and_then(|s| s.local_addr().ok()) else {
                continue;
            };
            if let Ok(relay) = Relay::start(sockets, connect(listener)) {
                self.open.push(Forward {
                    host: host.port(),
                    line,
                    listener: listener.clone(),
                    _relay: relay,
                });
            }
        }
        self.open.sort_by_key(|f| f.listener.port);
        self.listed_before = true;
        refused
    }
}

fn started_by(listener: &Listener) -> String {
    match &listener.session {
        Some(name) => format!("Started by {name}"),
        None => "Started in the container".to_string(),
    }
}

fn bind(port: u16) -> io::Result<Vec<TcpListener>> {
    if !port_free(port) {
        return Err(ErrorKind::AddrInUse.into());
    }
    let mut sockets = vec![TcpListener::bind((Ipv4Addr::LOCALHOST, port))?];
    match TcpListener::bind((Ipv6Addr::LOCALHOST, port)) {
        Ok(socket) => sockets.push(socket),
        Err(e) if e.kind() == ErrorKind::AddrInUse => return Err(e),
        // IPv6 is off.
        Err(_) => {}
    }
    Ok(sockets)
}

fn next_free(port: u16, listeners: &[Listener]) -> Option<Vec<TcpListener>> {
    (port..=u16::MAX)
        .skip(1)
        .filter(|p| listeners.iter().all(|l| l.port != *p))
        .find_map(|p| bind(p).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{ErrorKind, Read, Write};
    use std::net::{Ipv4Addr, Shutdown, TcpStream};
    use std::time::Duration;

    const WAIT: Duration = Duration::from_secs(10);

    fn listener(port: u16, session: Option<&str>) -> Listener {
        Listener {
            port,
            ip: "127.0.0.1",
            session: session.map(str::to_string),
        }
    }

    fn held() -> (TcpListener, u16) {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = socket.local_addr().unwrap().port();
        (socket, port)
    }

    fn unused() -> u16 {
        held().1
    }

    fn to_server(port: u16) -> Cmd {
        Cmd::new("nc", &["127.0.0.1", &port.to_string()])
    }

    fn client(port: u16) -> TcpStream {
        let client = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        client.set_read_timeout(Some(WAIT)).unwrap();
        client
    }

    fn update(forwards: &mut Forwards, listeners: &[Listener]) -> Vec<Refused> {
        forwards.update(
            listeners,
            |name| name == "web",
            |_| "simple_rtc".to_string(),
            |l| to_server(l.port),
        )
    }

    fn shown(forwards: &Forwards) -> Vec<(u16, u16, String)> {
        let rows = forwards.rows().into_iter();
        rows.map(|r| (r.host, r.container, r.line)).collect()
    }

    #[test]
    fn a_listing_reads_localhost_and_all_address_listeners() {
        let mut listing = Listing::default();
        for line in [
            "0100007F:0BB8 web\n",
            "00000000:1F90 \n",
            // 127.0.0.11 is Docker's DNS server and 172.17.0.2 is one network card.
            "0B00007F:9C40 \n",
            "020011AC:0050 \n",
            "00000000000000000000000001000000:1435 shell-1\n",
            "00000000000000000000000000000000:0050 \n",
            "0000000000000000FFFF00000100007F:0051 \n",
        ] {
            assert_eq!(listing.add(line), None);
        }
        let v6 = |port, session| Listener {
            ip: "::1",
            ..listener(port, session)
        };
        assert_eq!(
            listing.add("\n"),
            Some(vec![
                v6(80, None),
                listener(81, None),
                listener(3000, Some("web")),
                v6(5173, Some("shell-1")),
                listener(8080, None),
            ])
        );
        assert_eq!(listing.add("\n"), Some(Vec::new()));
    }

    #[test]
    fn a_port_open_on_both_address_kinds_is_listed_once_as_ipv4() {
        let mut listing = Listing::default();
        listing.add("00000000000000000000000000000000:0BB8 \n");
        listing.add("00000000:0BB8 \n");
        assert_eq!(listing.add("\n"), Some(vec![listener(3000, None)]));
    }

    #[test]
    fn commands_run_in_the_container() {
        let watch = watch_cmd("abc", "1000");
        assert_eq!(watch.program, "docker");
        assert_eq!(
            watch.args,
            ["exec", "-i", "-u", "1000", "abc", "sh", "-c", WATCH]
        );
        let connect = connect_cmd("abc", &listener(3000, None));
        assert_eq!(connect.program, "docker");
        assert_eq!(
            connect.args,
            ["exec", "-i", "abc", "nc", "127.0.0.1", "3000"]
        );
    }

    #[test]
    fn the_sessions_user_is_the_last_remote_user_set() {
        let metadata = r#"[{"remoteUser":"node"},{"remoteUser":"vscode"},{"init":true}]"#;
        assert_eq!(parse_user(metadata), "vscode");
        assert_eq!(parse_user(r#"{"remoteUser":"vscode"}"#), "vscode");
        assert_eq!(parse_user("[]"), "");
        assert_eq!(parse_user("\n"), "");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_watch_reports_servers_and_their_session_until_it_is_dropped() {
        use std::process::{Command, Stdio};
        use std::sync::mpsc::channel;

        let port = unused();
        let (send_list, lists) = channel();
        let (send_end, ended) = channel();
        let mut listing = Listing::default();
        let follow = Cmd::new("sh", &["-c", WATCH])
            .follow(
                move |line| {
                    if let Some(list) = listing.add(line) {
                        let _ = send_list.send(list);
                    }
                },
                move || {
                    let _ = send_end.send(());
                },
            )
            .unwrap();
        let until = |want: Option<Option<&str>>| {
            loop {
                let list = lists.recv_timeout(WAIT).unwrap();
                let found = list.iter().find(|l| l.port == port);
                if found.map(|l| l.session.as_deref()) == want {
                    break;
                }
            }
        };
        until(None);
        let home = tempfile::tempdir().unwrap();
        let script = format!("nc -l -p {port}; true");
        let started = Command::new("abduco")
            .args(["-n", "web", "sh", "-c", &script])
            .env("HOME", home.path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert!(started.success());
        until(Some(Some("web")));
        drop(client(port));
        until(None);
        // An ended session stays until someone looks at it.
        let _ = Command::new("pkill")
            .args(["-f", &format!("^abduco -n web .*-p {port};")])
            .status();
        drop(follow);
        ended.recv_timeout(WAIT).unwrap();
    }

    #[test]
    fn a_reply_sent_after_the_request_ended_arrives_whole() {
        let (server, inside) = held();
        let (entry, outside) = held();
        let _relay = Relay::start(vec![entry], to_server(inside)).unwrap();
        let mut client = client(outside);
        client.write_all(b"question").unwrap();
        client.shutdown(Shutdown::Write).unwrap();
        let (mut served, _) = server.accept().unwrap();
        let mut question = String::new();
        served.read_to_string(&mut question).unwrap();
        assert_eq!(question, "question");
        let sent: Vec<u8> = (0..1_000_000u32).map(|n| n as u8).collect();
        served.write_all(&sent).unwrap();
        drop(served);
        let mut reply = Vec::new();
        client.read_to_end(&mut reply).unwrap();
        assert!(reply == sent, "got {} bytes", reply.len());
    }

    #[test]
    fn dropping_a_relay_frees_the_port_and_ends_open_connections() {
        let (server, inside) = held();
        let (entry, outside) = held();
        let relay = Relay::start(vec![entry], to_server(inside)).unwrap();
        let mut client = client(outside);
        let _served = server.accept().unwrap();
        drop(relay);
        // A killed connection can end as a reset.
        match client.read(&mut [0]) {
            Ok(n) => assert_eq!(n, 0),
            Err(e) => assert_eq!(e.kind(), ErrorKind::ConnectionReset),
        }
        let refused = TcpStream::connect((Ipv4Addr::LOCALHOST, outside)).unwrap_err();
        assert_eq!(refused.kind(), ErrorKind::ConnectionRefused);
    }

    #[test]
    fn a_server_gets_its_own_port_and_loses_it_when_it_stops() {
        let port = unused();
        let mut forwards = Forwards::default();
        assert_eq!(update(&mut forwards, &[listener(port, Some("web"))]), []);
        assert_eq!(
            shown(&forwards),
            [(port, port, "Started by web".to_string())]
        );
        client(port);
        assert_eq!(update(&mut forwards, &[]), []);
        assert_eq!(shown(&forwards), []);
        assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err());
    }

    #[test]
    fn a_server_no_session_started_says_so() {
        let port = unused();
        let mut forwards = Forwards::default();
        update(&mut forwards, &[listener(port, None)]);
        assert_eq!(
            shown(&forwards),
            [(port, port, "Started in the container".to_string())]
        );
    }

    #[test]
    fn a_taken_port_moves_to_the_next_free_one() {
        let (_other, port) = held();
        let mut forwards = Forwards::default();
        update(&mut forwards, &[]);
        assert_eq!(update(&mut forwards, &[listener(port, Some("claude"))]), []);
        let [row] = &forwards.rows()[..] else {
            panic!("one port is open")
        };
        assert!(row.host > port);
        assert_eq!(row.container, port);
        assert!(row.remapped && row.listening);
        assert_eq!(row.line, format!("{port} is taken by simple_rtc"));
        client(row.host);
    }

    #[test]
    fn a_moved_port_leaves_the_other_servers_ports_alone() {
        let (_other, port) = held();
        let mut forwards = Forwards::default();
        update(
            &mut forwards,
            &[listener(port, None), listener(port + 1, None)],
        );
        let hosts: Vec<u16> = forwards.rows().iter().map(|r| r.host).collect();
        assert!(hosts[0] > port + 1, "{hosts:?}");
    }

    #[test]
    fn a_task_on_a_taken_port_is_refused_once_each_time_it_starts() {
        let (_other, port) = held();
        let refused = || Refused {
            task: "web".into(),
            port,
            by: "simple_rtc".into(),
        };
        let server = [listener(port, Some("web"))];
        let mut forwards = Forwards::default();
        assert_eq!(update(&mut forwards, &[]), []);
        assert_eq!(update(&mut forwards, &server), [refused()]);
        assert_eq!(update(&mut forwards, &server), []);
        assert_eq!(shown(&forwards), []);
        assert_eq!(update(&mut forwards, &[]), []);
        assert_eq!(update(&mut forwards, &server), [refused()]);
    }

    #[test]
    fn a_task_that_already_ran_when_the_project_opened_is_not_refused() {
        let (_other, port) = held();
        let mut forwards = Forwards::default();
        assert_eq!(update(&mut forwards, &[listener(port, Some("web"))]), []);
        assert!(forwards.rows()[0].host > port);
    }
}
