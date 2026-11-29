//! Plugins and tool scripts: what the app finds in the user's `scripts` and `plugins` folders.
//!
//! - A **tool script** is a `.rhai` file in the scripts folder. It becomes a button (a palette
//!   entry, the Script panel's list) that runs it on the shot.
//! - A **plugin** is a folder with a `plugin.json` manifest. It adds **tools** (scripts in the
//!   plugin's folder, run in the same sandbox as any script) and **effects** (named stacks of
//!   ToonCraft's own effects, plain data, added to a layer as one undo step).
//!
//! Nothing here loads native code: a plugin is data and sandboxed scripts, so it can only do what
//! a command can. Everything read is hostile: the manifest, its sizes and counts, script paths
//! (which must stay inside the plugin's folder) and effect parameters (checked against the
//! effect types here and sanitized again when applied).

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;
use tooncraft_engine::Command;

/// The manifest's file name in a plugin's folder.
pub const MANIFEST: &str = "plugin.json";
/// Longest manifest read.
pub const MAX_MANIFEST_BYTES: u64 = 256 * 1024;
/// Plugins read from the plugins folder (the first by name).
pub const MAX_PLUGINS: usize = 64;
/// Tool scripts read from the scripts folder (the first by name).
pub const MAX_SCRIPTS: usize = 256;
/// Tools and effects one plugin may add, each.
pub const MAX_ITEMS: usize = 64;
/// Longest name, label or id, in characters.
pub const MAX_NAME: usize = 80;
/// Arguments one tool may pass.
pub const MAX_ARGS: usize = 64;
/// Bytes of script one plugin may hold in all (its tools are read when it is loaded).
pub const MAX_PLUGIN_SCRIPT_BYTES: u64 = 4 << 20;
/// Folder entries looked at before sorting by name and keeping the first ones.
const MAX_ENTRIES: usize = 10_000;

/// A button that runs a script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tool {
    /// Stable id for palettes: `user/<file name>` or `plugin/<plugin>/<tool id>`.
    pub key: String,
    pub label: String,
    pub path: PathBuf,
    pub args: Vec<(String, String)>,
    /// A plugin's tool holds its script as it was read with the plugin, so what runs is what the
    /// user enabled (see [`Plugin::fingerprint`]); a tool script is read when it runs.
    source: Option<String>,
}

/// A named stack of built-in effects a plugin adds.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectPreset {
    /// `plugin/<plugin>/<effect id>`.
    pub key: String,
    pub label: String,
    /// The effects, each checked to be one of ToonCraft's effect types.
    effects: Vec<Value>,
}

impl EffectPreset {
    /// The command that adds the stack to `layer` (one undo step).
    pub fn command(&self, layer: usize) -> Result<Command, String> {
        add_effects(layer, &self.effects)
    }

    pub fn len(&self) -> usize {
        self.effects.len()
    }

    pub fn is_empty(&self) -> bool {
        self.effects.is_empty()
    }
}

fn add_effects(layer: usize, effects: &[Value]) -> Result<Command, String> {
    serde_json::from_value(serde_json::json!({"cmd": "add_effects", "layer": layer, "effects": effects})).map_err(|e| e.to_string())
}

/// A plugin as read from its folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Plugin {
    /// The folder's name: what the user enables it by.
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub dir: PathBuf,
    pub tools: Vec<Tool>,
    pub effects: Vec<EffectPreset>,
    /// 32 hex digits over the manifest and every tool's script: enabling a plugin is kept for
    /// this content only, and a plugin whose files changed asks again. It tells changes apart, it
    /// is not a signature: whoever can write the plugins folder can write the preferences too.
    pub fingerprint: String,
}

/// FNV-1a over `parts`, two 64-bit lanes (different offsets) as 32 hex digits.
fn fingerprint(parts: &[&[u8]]) -> String {
    let mut lanes = [0xcbf2_9ce4_8422_2325_u64, 0x6c62_272e_07bb_0142_u64];
    for part in parts {
        // the length first, so moving bytes between parts changes the result
        for b in (part.len() as u64).to_le_bytes().iter().chain(part.iter()) {
            for lane in &mut lanes {
                *lane ^= u64::from(*b);
                *lane = lane.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    format!("{:016x}{:016x}", lanes[0], lanes[1])
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    tools: Vec<ToolDef>,
    #[serde(default)]
    effects: Vec<EffectDef>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolDef {
    id: String,
    label: String,
    script: String,
    #[serde(default)]
    args: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EffectDef {
    id: String,
    label: String,
    effects: Vec<Value>,
}

/// Invisible format characters (Unicode category Cf): bidirectional overrides and isolates,
/// zero-width characters and the like, which could make a label read as something else.
fn is_format(c: char) -> bool {
    matches!(c as u32,
        0x00AD | 0x0600..=0x0605 | 0x061C | 0x06DD | 0x070F | 0x0890..=0x0891 | 0x08E2 | 0x180E
        | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB
        | 0x110BD | 0x110CD | 0x13430..=0x1343F | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0001 | 0xE0020..=0xE007F)
}

/// Printable text cut to `max` characters: no control or format characters (`keep_lines` keeps
/// new lines).
fn printable(s: &str, max: usize, keep_lines: bool) -> String {
    s.chars().filter(|c| !is_format(*c) && (!c.is_control() || (keep_lines && *c == '\n'))).take(max).collect::<String>().trim().to_string()
}

/// A name or label: printable, one line, cut to [`MAX_NAME`] characters.
fn clean(s: &str) -> String {
    printable(s, MAX_NAME, false)
}

/// An id is letters, digits, `-`, `_` and `.` only (it goes into palette ids).
fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= MAX_NAME && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn read_capped(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    let f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut bytes = Vec::new();
    f.take(max + 1).read_to_end(&mut bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() as u64 > max {
        return Err(format!("{}: over {max} bytes", path.display()));
    }
    Ok(bytes)
}

/// A script path from a manifest, inside the plugin's folder: relative, no `..`, and still inside
/// once links are followed.
fn script_in(dir: &Path, rel: &str) -> Result<PathBuf, String> {
    let p = Path::new(rel);
    if rel.is_empty() || !p.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(format!("the script \"{rel}\" must be a path inside the plugin's folder"));
    }
    let full = dir.join(p);
    let real = full.canonicalize().map_err(|e| format!("{rel}: {e}"))?;
    let base = dir.canonicalize().map_err(|e| format!("{}: {e}", dir.display()))?;
    if !real.starts_with(&base) {
        return Err(format!("the script \"{rel}\" leads outside the plugin's folder"));
    }
    Ok(real)
}

/// Read the plugin in `dir`. Every problem is an error naming what is wrong; nothing panics.
pub fn load_plugin(dir: &Path) -> Result<Plugin, String> {
    let id = dir
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| valid_id(n))
        .ok_or_else(|| format!("{}: a plugin's folder name is letters, digits, - _ and . only", dir.display()))?
        .to_string();
    let bytes = read_capped(&dir.join(MANIFEST), MAX_MANIFEST_BYTES)?;
    let m: Manifest = serde_json::from_slice(&bytes).map_err(|e| format!("{id}/{MANIFEST}: {e}"))?;
    if m.tools.len() > MAX_ITEMS || m.effects.len() > MAX_ITEMS {
        return Err(format!("{id}: at most {MAX_ITEMS} tools and {MAX_ITEMS} effects"));
    }
    let mut tools = Vec::new();
    let mut script_bytes = 0u64;
    let mut sources: Vec<Vec<u8>> = Vec::new();
    for t in &m.tools {
        if !valid_id(&t.id) {
            return Err(format!("{id}: the tool id \"{}\" is letters, digits, - _ and . only", clean(&t.id)));
        }
        if t.args.len() > MAX_ARGS {
            return Err(format!("{id}/{}: at most {MAX_ARGS} arguments", t.id));
        }
        let label = clean(&t.label);
        if label.is_empty() {
            return Err(format!("{id}/{}: a tool needs a label", t.id));
        }
        let path = script_in(dir, &t.script).map_err(|e| format!("{id}/{}: {e}", t.id))?;
        let key = format!("plugin/{id}/{}", t.id);
        if tools.iter().any(|x: &Tool| x.key == key) {
            return Err(format!("{id}: two tools are called {}", t.id));
        }
        let room = MAX_PLUGIN_SCRIPT_BYTES.saturating_sub(script_bytes);
        let max = (crate::Limits::default().max_source_bytes as u64).min(room);
        let bytes =
            read_capped(&path, max).map_err(|e| format!("{id}/{}: {e} (a plugin's scripts are at most {MAX_PLUGIN_SCRIPT_BYTES} bytes in all)", t.id))?;
        script_bytes += bytes.len() as u64;
        let source = String::from_utf8(bytes.clone()).map_err(|_| format!("{id}/{}: the script is not text (UTF-8)", t.id))?;
        sources.push(bytes);
        tools.push(Tool {
            key,
            label,
            path,
            args: t.args.iter().map(|(k, v)| (clean(k), v.chars().filter(|c| !is_format(*c)).take(4096).collect())).collect(),
            source: Some(source),
        });
    }
    let mut effects = Vec::new();
    for e in &m.effects {
        if !valid_id(&e.id) {
            return Err(format!("{id}: the effect id \"{}\" is letters, digits, - _ and . only", clean(&e.id)));
        }
        if e.effects.is_empty() || e.effects.len() > tooncraft_fx::MAX_EFFECTS {
            return Err(format!("{id}/{}: an effect stack has 1 to {} effects", e.id, tooncraft_fx::MAX_EFFECTS));
        }
        // each one must be one of ToonCraft's effects with its fields
        add_effects(0, &e.effects).map_err(|err| format!("{id}/{}: {err}", e.id))?;
        let key = format!("plugin/{id}/{}", e.id);
        if effects.iter().any(|x: &EffectPreset| x.key == key) {
            return Err(format!("{id}: two effects are called {}", e.id));
        }
        let label = clean(&e.label);
        if label.is_empty() {
            return Err(format!("{id}/{}: an effect needs a label", e.id));
        }
        effects.push(EffectPreset { key, label, effects: e.effects.clone() });
    }
    let name = clean(&m.name);
    let mut parts: Vec<&[u8]> = vec![&bytes];
    parts.extend(sources.iter().map(Vec::as_slice));
    Ok(Plugin {
        name: if name.is_empty() { id.clone() } else { name },
        id,
        version: clean(&m.version),
        description: printable(&m.description, 1000, true),
        dir: dir.to_path_buf(),
        tools,
        effects,
        fingerprint: fingerprint(&parts),
    })
}

/// Every plugin folder in `root` (at most [`MAX_PLUGINS`], by name), each read or refused with
/// the reason. A missing folder has none.
pub fn scan_plugins(root: &Path) -> Vec<Result<Plugin, String>> {
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    // sorted before the cap, so which plugins are read does not depend on the folder's order
    let mut dirs: Vec<PathBuf> = entries.flatten().take(MAX_ENTRIES).map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    dirs.into_iter().take(MAX_PLUGINS).map(|d| load_plugin(&d)).collect()
}

/// Every `.rhai` file in `root` as a tool (at most [`MAX_SCRIPTS`], by name).
pub fn scan_scripts(root: &Path) -> Vec<Tool> {
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    let mut files: Vec<PathBuf> =
        entries.flatten().take(MAX_ENTRIES).map(|e| e.path()).filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "rhai")).collect();
    files.sort();
    files
        .into_iter()
        .take(MAX_SCRIPTS)
        .filter_map(|p| {
            let file = p.file_name()?.to_str()?.to_string();
            let label = clean(p.file_stem()?.to_str()?).replace(['_', '-'], " ");
            (!label.is_empty()).then(|| Tool { key: format!("user/{file}"), label, path: p, args: Vec::new(), source: None })
        })
        .collect()
}

/// A tool's script: a plugin tool's as read with its plugin, a tool script's read now within
/// the engine's size limit.
pub fn tool_source(tool: &Tool) -> Result<String, String> {
    if let Some(s) = &tool.source {
        return Ok(s.clone());
    }
    let max = crate::Limits::default().max_source_bytes as u64;
    let bytes = read_capped(&tool.path, max)?;
    String::from_utf8(bytes).map_err(|_| format!("{}: not text (UTF-8)", tool.path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn dir(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("tooncraft-plugins-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn plugin(root: &Path, id: &str, manifest: &str) -> PathBuf {
        let p = root.join(id);
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join(MANIFEST), manifest).unwrap();
        p
    }

    #[test]
    fn a_plugin_adds_tools_and_effect_stacks() {
        let d = dir("good");
        let p = plugin(
            &d.0,
            "ink-helpers",
            r#"{"name": "Ink helpers", "version": "1.0", "description": "Small things",
                "tools": [{"id": "notes", "label": "Note the drawings", "script": "notes.rhai", "args": {"prefix": "D"}}],
                "effects": [{"id": "soft-glow", "label": "Soft glow", "effects": [{"kind": {"type": "glow", "radius": 6, "intensity": 1.5, "colour": [255, 240, 200]}}]}]}"#,
        );
        std::fs::write(p.join("notes.rhai"), "print(ARGS.prefix);").unwrap();
        let all = scan_plugins(&d.0);
        assert_eq!(all.len(), 1);
        let pl = all.into_iter().next().unwrap().unwrap();
        assert_eq!((pl.id.as_str(), pl.name.as_str(), pl.version.as_str()), ("ink-helpers", "Ink helpers", "1.0"));
        assert_eq!(pl.tools[0].key, "plugin/ink-helpers/notes");
        assert_eq!(pl.tools[0].args, [("prefix".to_string(), "D".to_string())]);
        assert_eq!(tool_source(&pl.tools[0]).unwrap(), "print(ARGS.prefix);");
        assert_eq!(pl.effects[0].key, "plugin/ink-helpers/soft-glow");
        assert!(matches!(pl.effects[0].command(2), Ok(Command::AddEffects { layer: 2, ref effects }) if effects.len() == 1));
    }

    #[test]
    fn hostile_plugins_are_refused_with_a_reason() {
        let d = dir("bad");
        let outside = d.0.join("secret.rhai");
        std::fs::write(&outside, "print(1);").unwrap();
        // each case and what its refusal says
        let absolute = format!(r#"{{"name": "x", "tools": [{{"id": "a", "label": "A", "script": "{}"}}]}}"#, outside.display());
        let cases: [(&str, &str, &str); 11] = [
            ("not-json", "{", "plugin.json"),
            ("no-name", r#"{"tools": []}"#, "missing field `name`"),
            ("unknown-field", r#"{"name": "x", "native_library": "evil.so"}"#, "unknown field `native_library`"),
            ("dotdot", r#"{"name": "x", "tools": [{"id": "a", "label": "A", "script": "../secret.rhai"}]}"#, "must be a path inside"),
            ("absolute", &absolute, "must be a path inside"),
            ("missing", r#"{"name": "x", "tools": [{"id": "a", "label": "A", "script": "nope.rhai"}]}"#, "nope.rhai"),
            ("bad-id", r#"{"name": "x", "tools": [{"id": "a/b", "label": "A", "script": "a.rhai"}]}"#, "letters, digits"),
            ("bad-effect", r#"{"name": "x", "effects": [{"id": "e", "label": "E", "effects": [{"kind": {"type": "melt"}}]}]}"#, "melt"),
            ("empty-effect", r#"{"name": "x", "effects": [{"id": "e", "label": "E", "effects": []}]}"#, "1 to"),
            (
                "no-label",
                r#"{"name": "x", "effects": [{"id": "e", "label": "\u202e", "effects": [{"kind": {"type": "blur", "radius": 1}}]}]}"#,
                "needs a label",
            ),
            ("big-scripts", r#"{"name": "x", "tools": [{"id": "a", "label": "A", "script": "big.rhai"}]}"#, "at most"),
        ];
        for (id, m, _) in &cases {
            plugin(&d.0, id, m);
        }
        std::fs::write(d.0.join("big-scripts/big.rhai"), vec![b' '; crate::Limits::default().max_source_bytes + 1]).unwrap();
        // a link inside the folder that leads out of it
        #[cfg(unix)]
        {
            let p = plugin(&d.0, "symlink", r#"{"name": "x", "tools": [{"id": "a", "label": "A", "script": "link.rhai"}]}"#);
            std::os::unix::fs::symlink(&outside, p.join("link.rhai")).unwrap();
        }
        let big = d.0.join("too-big");
        std::fs::create_dir_all(&big).unwrap();
        std::fs::write(big.join(MANIFEST), vec![b' '; MAX_MANIFEST_BYTES as usize + 1]).unwrap();
        for (id, _, says) in &cases {
            let e = load_plugin(&d.0.join(id)).err().unwrap_or_default();
            assert!(e.contains(says), "{id}: \"{e}\" should say \"{says}\"");
        }
        let results = scan_plugins(&d.0);
        assert!(results.len() > cases.len());
        for r in &results {
            assert!(r.is_err(), "{r:?} must be refused");
        }
    }

    #[test]
    fn tool_scripts_from_a_folder() {
        let d = dir("scripts");
        std::fs::write(d.0.join("hold_on_twos.rhai"), "1").unwrap();
        std::fs::write(d.0.join("readme.txt"), "x").unwrap();
        std::fs::create_dir_all(d.0.join("sub.rhai")).unwrap();
        let tools = scan_scripts(&d.0);
        assert_eq!(tools.len(), 1);
        assert_eq!((tools[0].key.as_str(), tools[0].label.as_str()), ("user/hold_on_twos.rhai", "hold on twos"));
        assert!(scan_scripts(&d.0.join("missing")).is_empty());
        assert!(scan_plugins(&d.0.join("missing")).is_empty());
    }
}

#[cfg(test)]
mod example_tests {
    #[test]
    fn the_example_plugin_loads_and_its_tool_runs() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins/glow-helpers");
        let p = super::load_plugin(&dir).unwrap();
        assert_eq!((p.tools.len(), p.effects.len()), (1, 2));
        let mut e = tooncraft_engine::Engine::new(tooncraft_doc::Project::new("x", 32, 32, 12, 4).unwrap());
        let t = &p.tools[0];
        let r = crate::run(&mut e, &super::tool_source(t).unwrap(), &t.label, &t.args, &crate::Limits::default());
        assert_eq!(r.error, None);
        assert_eq!(r.output, ["named Glow"]);
        for fx in &p.effects {
            e.apply(fx.command(0).unwrap()).unwrap();
        }
        assert_eq!(e.project.layers[0].effects.len(), 3);
    }
}

#[cfg(test)]
mod consent_tests {
    use super::*;

    #[test]
    fn the_fingerprint_follows_the_manifest_and_every_script() {
        let d = std::env::temp_dir().join(format!("tooncraft-plugins-fp-{}", std::process::id()));
        struct Gone(PathBuf);
        impl Drop for Gone {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _gone = Gone(d.clone());
        let p = d.join("fp");
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(
            p.join(MANIFEST),
            r#"{"name": "\u202eFP\u200b", "description": "a\u202eb\nc", "tools": [{"id": "t", "label": "T", "script": "t.rhai"}]}"#,
        )
        .unwrap();
        std::fs::write(p.join("t.rhai"), "print(1);").unwrap();
        let a = load_plugin(&p).unwrap();
        assert_eq!(a.fingerprint.len(), 32);
        assert_eq!((a.name.as_str(), a.description.as_str()), ("FP", "ab\nc"), "format characters are gone, lines kept");
        assert_eq!(load_plugin(&p).unwrap().fingerprint, a.fingerprint, "the same content, the same fingerprint");
        // a changed script changes it, and the tool runs what was read with the plugin
        std::fs::write(p.join("t.rhai"), "print(2);").unwrap();
        let b = load_plugin(&p).unwrap();
        assert_ne!(b.fingerprint, a.fingerprint);
        assert_eq!(tool_source(&a.tools[0]).unwrap(), "print(1);");
        // so does a changed manifest
        std::fs::write(p.join(MANIFEST), r#"{"name": "FP2", "tools": [{"id": "t", "label": "T", "script": "t.rhai"}]}"#).unwrap();
        assert_ne!(load_plugin(&p).unwrap().fingerprint, b.fingerprint);
        assert_ne!(fingerprint(&[b"ab", b"c"]), fingerprint(&[b"a", b"bc"]));
    }
}
