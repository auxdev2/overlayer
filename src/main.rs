//! itch-presence: show the itch.io game you are playing in Discord.
//!
//! Most games from itch.io never appear in Discord, because they never talk to
//! Discord themselves. This watches the processes on the machine, and when one
//! of the games in your list starts, it tells Discord what you are playing over
//! Discord's own local socket. No plugin per game, no injection, nothing added
//! to the game.

mod discord;

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::thread::sleep;
use std::time::Duration;

const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "\
itch-presence - show the itch.io game you are playing in Discord

USAGE:
    itch-presence --client-id <ID> [OPTIONS]

OPTIONS:
    --client-id <ID>     Discord application id (see the README)
    -c, --config <FILE>  Games file (default: ~/.config/itch-presence/games.conf)
    -w, --watch <PAIR>   Add a game now: process-name=Display Name (repeatable)
    -i, --interval <SEC> How often to look (default: 5)
        --once           Look once, set the activity, and exit
    -l, --list           Print the games being watched and exit
    -h, --help           Print this help
    -V, --version        Print the version

The games file has one game per line:

    TheFreakCircus = The Freak Circus
    DDLC           = Doki Doki Literature Club
";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

struct Game {
    process: String,
    display: String,
}

struct Options {
    client_id: String,
    config: PathBuf,
    games: Vec<Game>,
    interval: u64,
    once: bool,
    list: bool,
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        print!("{USAGE}");
        return Ok(());
    }
    if args.iter().any(|arg| arg == "-V" || arg == "--version") {
        println!("itch-presence {VERSION}");
        return Ok(());
    }

    let home = env::var_os("HOME").map(PathBuf::from).ok_or("HOME is not set")?;
    let mut options = Options {
        client_id: String::new(),
        config: home.join(".config/itch-presence/games.conf"),
        games: Vec::new(),
        interval: 5,
        once: false,
        list: false,
    };

    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--client-id" => {
                index += 1;
                options.client_id = args.get(index).cloned().unwrap_or_default();
            }
            "-c" | "--config" => {
                index += 1;
                if let Some(path) = args.get(index) {
                    options.config = PathBuf::from(path);
                }
            }
            "-w" | "--watch" => {
                index += 1;
                if let Some(pair) = args.get(index) {
                    if let Some(game) = parse_game(pair) {
                        options.games.push(game);
                    } else {
                        return Err(format!("--watch wants process-name=Display Name, got {pair}"));
                    }
                }
            }
            "-i" | "--interval" => {
                index += 1;
                if let Some(value) = args.get(index) {
                    options.interval = value.parse().map_err(|_| "interval must be a number".to_string())?;
                }
            }
            "--once" => options.once = true,
            "-l" | "--list" => options.list = true,
            other => return Err(format!("unknown option: {other}\n\n{USAGE}")),
        }
        index += 1;
    }

    if let Ok(text) = fs::read_to_string(&options.config) {
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if let Some(game) = parse_game(line) {
                if !options.games.iter().any(|existing| existing.process == game.process) {
                    options.games.push(game);
                }
            }
        }
    }

    if options.list {
        if options.games.is_empty() {
            println!("No games configured. Add some to {}", options.config.display());
        }
        for game in &options.games {
            println!("  {:<24} {}", game.process, game.display);
        }
        return Ok(());
    }

    if options.client_id.is_empty() {
        return Err(format!(
            "give me a Discord application id with --client-id\n\
             Create one at https://discord.com/developers/applications (New Application), \
             copy the Application ID, then run:\n\n    itch-presence --client-id <ID>\n\n{USAGE}"
        ));
    }

    if options.games.is_empty() {
        return Err(format!(
            "no games to watch. Add them to {}:\n\n    TheFreakCircus = The Freak Circus\n",
            options.config.display()
        ));
    }

    watch(&options)
}

fn watch(options: &Options) -> Result<(), String> {
    let mut connection: Option<discord::Connection> = None;
    let mut showing: Option<String> = None;

    loop {
        let running = find_running(&options.games);

        match running {
            Some((pid, game)) => {
                if showing.as_deref() != Some(game.display.as_str()) {
                    if connection.is_none() {
                        connection = discord::Connection::open(&options.client_id).ok();
                    }
                    match connection.as_mut() {
                        Some(link) => {
                            match link.set_activity(pid, &game.display, "Playing") {
                                Ok(()) => {
                                    println!("now playing: {}", game.display);
                                    showing = Some(game.display.clone());
                                }
                                Err(error) => {
                                    eprintln!("{error}");
                                    connection = None;
                                }
                            }
                        }
                        None => eprintln!("cannot reach Discord; is it running?"),
                    }
                }
            }
            None => {
                if let (Some(link), Some(name)) = (connection.as_mut(), showing.clone()) {
                    if link.clear_activity(std::process::id()).is_ok() {
                        println!("stopped playing: {name}");
                    }
                    showing = None;
                }
            }
        }

        if options.once {
            return Ok(());
        }
        sleep(Duration::from_secs(options.interval.max(1)));
    }
}

fn parse_game(line: &str) -> Option<Game> {
    let (process, display) = line.split_once('=')?;
    let process = process.trim();
    let display = display.trim();
    if process.is_empty() || display.is_empty() {
        return None;
    }
    Some(Game {
        process: process.to_lowercase(),
        display: display.to_string(),
    })
}

/// Find the first watched game that is running, with its pid.
fn find_running(games: &[Game]) -> Option<(u32, &Game)> {
    let entries = fs::read_dir("/proc").ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let pid: u32 = match name.to_str().and_then(|value| value.parse().ok()) {
            Some(pid) => pid,
            None => continue,
        };
        let comm = match fs::read_to_string(entry.path().join("comm")) {
            Ok(comm) => comm.trim().to_lowercase(),
            Err(_) => continue,
        };
        for game in games {
            if comm == game.process || comm.starts_with(&format!("{}", game.process)) {
                return Some((pid, game));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_games_line_is_parsed() {
        let game = parse_game("TheFreakCircus = The Freak Circus").unwrap();
        assert_eq!(game.process, "thefreakcircus");
        assert_eq!(game.display, "The Freak Circus");
        assert!(parse_game("no equals sign").is_none());
        assert!(parse_game(" = Name").is_none());
    }

    #[test]
    fn the_process_name_is_matched_case_insensitively() {
        let games = vec![Game {
            process: "sleep".to_string(),
            display: "Sleep".to_string(),
        }];
        let child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("cannot start sleep");
        let found = find_running(&games);
        let mut child = child;
        let _ = child.kill();
        let _ = child.wait();
        assert!(found.is_some());
        assert_eq!(found.unwrap().1.display, "Sleep");
    }
}
