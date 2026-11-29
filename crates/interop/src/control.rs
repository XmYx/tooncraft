//! Where ToonCraft keeps the user's settings, and its control channel's identity
//! (craft-control): the token folder, environment variables and first port, shared by the app,
//! which listens, and `tooncraft-cli control`, which connects (docs/control-protocol.md).

use std::path::PathBuf;

use craft_control::auth::App;

/// The port the app tries first, then the next [`craft_control::auth::PORT_TRIES`]; below the
/// ephemeral ranges, so the system never hands it to an outgoing connection.
pub const DEFAULT_PORT: u16 = 27_310;

/// The user's ToonCraft settings folder: `TOONCRAFT_CONFIG_DIR`, or the platform's place
/// (`%APPDATA%\ToonCraft`, `~/Library/Application Support/ToonCraft`,
/// `$XDG_CONFIG_HOME/tooncraft` or `~/.config/tooncraft`).
pub fn config_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("TOONCRAFT_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    let home = |v: &str| std::env::var_os(v).filter(|d| !d.is_empty()).map(PathBuf::from);
    if cfg!(target_os = "windows") {
        home("APPDATA").map(|d| d.join("ToonCraft"))
    } else if cfg!(target_os = "macos") {
        home("HOME").map(|d| d.join("Library/Application Support/ToonCraft"))
    } else {
        home("XDG_CONFIG_HOME").or_else(|| home("HOME").map(|h| h.join(".config"))).map(|d| d.join("tooncraft"))
    }
}

fn env(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(format!("TOONCRAFT_{name}"))
}

fn utc(seconds: u64) -> String {
    i64::try_from(seconds).ok().and_then(|s| chrono::DateTime::from_timestamp(s, 0)).map_or_else(String::new, |t| t.format("%Y-%m-%d %H:%M:%S UTC").to_string())
}

/// ToonCraft's control channel: token files in `<config>/control` (`TOONCRAFT_CONTROL_DIR`
/// moves them), a fixed token from `TOONCRAFT_CONTROL_TOKEN`, and [`DEFAULT_PORT`].
pub fn app() -> App {
    App { name: "ToonCraft", data_dir: config_dir, env, utc, default_port: DEFAULT_PORT }
}

#[cfg(test)]
mod tests {
    #[test]
    fn utc_times_and_odd_values() {
        assert_eq!(super::utc(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(super::utc(u64::MAX), "", "out of range is empty, not a panic");
    }
}
