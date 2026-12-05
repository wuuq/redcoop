use clap::Parser;
use redcoop_protocol::{DEFAULT_PORT, SessionConfig};
use redcoop_server::{RedCoopServer, ServerOptions};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

#[derive(Parser, Debug)]
#[command(name = "redcoop-server", version, about = "RedCoop Authoritative RDR2 Story Co-op Server")]
struct Args {
    /// Address and UDP port to bind
    #[arg(long, default_value_t = format!("0.0.0.0:{DEFAULT_PORT}"))]
    bind: String,

    /// Lobby name shown to players and LAN discovery
    #[arg(long, default_value = "RedCoop Story Posse")]
    name: String,

    /// Optional join password
    #[arg(long, default_value = "")]
    password: String,

    /// Maximum players in the story posse (2..=8)
    #[arg(long, default_value_t = 4)]
    max_players: u8,

    /// Scheduled sync lead time in ms for voicelines and cutscene starts
    #[arg(long, default_value_t = 140)]
    sync_lead_ms: u32,

    /// Extra grace window in ms for Linux/Proton shader compilation stutters
    #[arg(long, default_value_t = 900)]
    proton_grace_ms: u32,

    /// Disable LAN broadcast discovery beacon
    #[arg(long, default_value_t = false)]
    no_lan_beacon: bool,
}

fn main() {
    let args = Args::parse();
    let config = SessionConfig {
        session_name: args.name,
        max_players: args.max_players.clamp(2, 8),
        sync_lead_ms: args.sync_lead_ms.clamp(60, 400),
        proton_stutter_grace_ms: args.proton_grace_ms,
        ..SessionConfig::default()
    };

    let mut server = match RedCoopServer::bind(ServerOptions {
        bind_addr: args.bind.clone(),
        password: args.password,
        config,
        enable_lan_beacon: !args.no_lan_beacon,
    }) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[RedCoop] Failed to bind server on {}: {e}", args.bind);
            std::process::exit(1);
        }
    };

    println!("============================================================");
    println!(" RedCoop Story Co-op Server v{}", env!("CARGO_PKG_VERSION"));
    println!(" Listening on UDP {}", server.local_addr().unwrap());
    println!(" Deterministic Dialogue & Cutscene Lockstep: ENABLED");
    println!(" Linux / Proton Stutter Grace: {}ms", args.proton_grace_ms);
    println!(" Press Ctrl+C to stop.");
    println!("============================================================");

    let stop = Arc::new(AtomicBool::new(false));
    if let Err(e) = server.run_until(stop) {
        eprintln!("[RedCoop] Server error: {e}");
        std::process::exit(1);
    }
}
