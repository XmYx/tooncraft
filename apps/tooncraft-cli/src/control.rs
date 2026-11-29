//! `tooncraft-cli control`: talk to a running ToonCraft window over its control channel
//! (docs/control-protocol.md, "Control channel"). The window must allow it (Preferences ▸ General
//! ▸ Let other programs control ToonCraft, or `tooncraft --control auto`); the token is read
//! from the file the window wrote, which only this user can read, or from
//! `TOONCRAFT_CONTROL_TOKEN` (`--token` also works but shows in the process list).

use std::io::Read;

use craft_control::client::{Connection, Request};
use serde_json::{Value, json};

use crate::Args;

/// Longest parameters read from stdin or a script file.
const MAX_INPUT: u64 = 16 << 20;

fn read_limited(mut r: impl Read, what: &str) -> Result<String, String> {
    let mut s = String::new();
    r.by_ref().take(MAX_INPUT + 1).read_to_string(&mut s).map_err(|e| format!("{what}: {e}"))?;
    if s.len() as u64 > MAX_INPUT {
        return Err(format!("{what}: over {MAX_INPUT} bytes"));
    }
    Ok(s)
}

/// The request a command line asks for: `<method> [PARAMS-JSON | -]`, or `script <file.rhai>
/// [--arg NAME=VALUE]…` for `script.run`.
pub fn request(a: &Args) -> Result<Request, String> {
    let method = a.positional.first().ok_or_else(|| format!("control needs a method\n\n{}", crate::USAGE))?;
    if method == "script" {
        let path = a.file(1)?;
        let file = std::fs::File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let source = read_limited(file, &path.display().to_string())?;
        let mut args = serde_json::Map::new();
        for (_, v) in a.flags.iter().filter(|(n, _)| n == "arg") {
            let v = v.as_deref().ok_or("--arg needs NAME=VALUE")?;
            let (k, v) = v.split_once('=').ok_or_else(|| format!("--arg {v}: write NAME=VALUE"))?;
            args.insert(k.to_string(), Value::String(v.to_string()));
        }
        let label = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Script").to_string();
        let mut r = Request::new("script.run", json!({"source": source, "args": args, "label": label}));
        r.once = true;
        return Ok(r);
    }
    let params = match a.positional.get(1).map(String::as_str) {
        None => json!({}),
        Some("-") => serde_json::from_str(&read_limited(std::io::stdin(), "stdin")?).map_err(|e| format!("the parameters on stdin are not JSON: {e}"))?,
        Some(text) => serde_json::from_str(text).map_err(|e| format!("the parameters are not JSON: {e}"))?,
    };
    let mut r = Request::new(method, params);
    // a change is never sent twice, even when the connection is lost on the way
    r.once = !matches!(method.as_str(), "shot.info" | "shot.revision" | "control.capabilities" | "control.running");
    Ok(r)
}

pub fn run(a: &Args) -> Result<(), String> {
    let request = request(a)?;
    let app = tooncraft_interop::control::app();
    let port = match a.flag("port") {
        Some(p) => p.parse::<u16>().map_err(|_| format!("--port: {p} is not a port"))?,
        None => app.read_current_port().unwrap_or(tooncraft_interop::control::DEFAULT_PORT),
    };
    let mut c = Connection::new(app, &format!("127.0.0.1:{port}"), a.flag("token")).with_document("shot");
    let result = c.call(request).map_err(String::from)?;
    println!("{}", serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?);
    // a script that failed is a result, but the command fails so a shell script sees it
    if let Some(err) = result.get("error").filter(|e| !e.is_null()) {
        return Err(format!("the script failed: {}", err.get("message").and_then(Value::as_str).unwrap_or("error")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Args {
        Args::parse(v.iter().map(|s| s.to_string()))
    }

    #[test]
    fn requests_from_the_command_line() {
        let r = request(&args(&["shot.info"])).unwrap();
        assert_eq!((r.method.as_str(), r.params.clone(), r.once), ("shot.info", json!({}), false), "reads may be sent again");
        let r = request(&args(&["engine.apply", r#"{"cmd":"add_layer","name":"x"}"#])).unwrap();
        assert_eq!(r.params["name"], "x");
        assert!(r.once, "a change is never sent twice");
        assert!(request(&args(&["engine.apply", "{not json"])).is_err());
        assert!(request(&args(&[])).is_err());
        assert!(request(&args(&["script"])).is_err(), "script needs a file");
        assert!(request(&args(&["script", "/no/such/file.rhai"])).is_err());
    }

    #[test]
    fn script_requests_carry_the_file_and_arguments() {
        let dir = std::env::temp_dir().join(format!("tooncraft-cli-control-{}", std::process::id()));
        struct Gone(std::path::PathBuf);
        impl Drop for Gone {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _gone = Gone(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("hello.rhai");
        std::fs::write(&f, "print(ARGS.who);").unwrap();
        let r = request(&args(&["script", f.to_str().unwrap(), "--arg", "who=you"])).unwrap();
        assert_eq!(r.method, "script.run");
        assert_eq!(r.params, json!({"source": "print(ARGS.who);", "args": {"who": "you"}, "label": "hello"}));
        assert!(r.once);
        assert!(request(&args(&["script", f.to_str().unwrap(), "--arg", "novalue"])).is_err());
    }
}
