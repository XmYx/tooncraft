//! 3D reference models from mesh files: glTF 2.0 (`.gltf` with embedded buffers, `.glb`),
//! Wavefront OBJ and STL, read through craft-mesh (`craft_mesh::gltf::read`, `obj::read`,
//! `stl::read`, all bounded on hostile input). Every placed mesh of the file is flattened into
//! one [`Mesh3d`]: its triangles in the file's world space, turned from the files' y-up,
//! z-towards-the-viewer axes into ToonCraft's y-down, z-away ones, coloured by their material's
//! base colour, then centred and scaled to unit size. Textures, skins and animations are not
//! taken. Files that refer to other files (external buffers, material libraries) are read
//! without them.

use std::path::Path;

use craft_mesh::{Limits, Scene, gltf, linear_to_srgb, obj, stl, transform_point};
use tooncraft_doc::model3d::{MAX_MODEL_TRIANGLES, MAX_MODEL_VERTICES, Mesh3d};

use crate::{InteropError, Result};

/// Largest model file read (bytes).
pub const MAX_MODEL_FILE: u64 = 256 << 20;

/// The model file kinds read, by extension.
pub const MODEL_EXTENSIONS: [&str; 4] = ["glb", "gltf", "obj", "stl"];

fn limits() -> Limits {
    Limits { max_vertices: MAX_MODEL_VERTICES, max_triangles: MAX_MODEL_TRIANGLES, max_data_bytes: MAX_MODEL_FILE as usize, ..Limits::default() }
}

/// Read a model from `bytes`; `name` (a file name) picks the format by its extension, and a
/// binary glTF is recognised by its signature whatever its name.
pub fn read_model(bytes: &[u8], name: &str) -> Result<Mesh3d> {
    let ext = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let lim = limits();
    let mut none = craft_mesh::no_external;
    let scene = if gltf::is_glb(bytes) || ext == "glb" || ext == "gltf" {
        gltf::read(bytes, &lim, &mut none)
    } else if ext == "obj" {
        obj::read(bytes, &lim, &mut none)
    } else if ext == "stl" {
        stl::read(bytes, &lim)
    } else {
        return Err(InteropError::Decode(format!("{name}: not a model file (glTF, GLB, OBJ or STL)")));
    }
    .map_err(|e| InteropError::Decode(format!("{name}: {e}")))?;
    flatten(&scene, &lim).map_err(|e| InteropError::Decode(format!("{name}: {e}")))
}

/// Read a model file from disk (at most [`MAX_MODEL_FILE`] bytes).
pub fn read_model_file(path: &Path) -> Result<Mesh3d> {
    let shown = path.display().to_string();
    let len = std::fs::metadata(path).map_err(|e| InteropError::Io(shown.clone(), e))?.len();
    if len > MAX_MODEL_FILE {
        return Err(InteropError::Limit(format!("{shown} is larger than {} MB", MAX_MODEL_FILE >> 20)));
    }
    let bytes = std::fs::read(path).map_err(|e| InteropError::Io(shown.clone(), e))?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    read_model(&bytes, name)
}

fn flatten(scene: &Scene, lim: &Limits) -> std::result::Result<Mesh3d, String> {
    let mut out = Mesh3d::default();
    let instances = scene.instances(lim).map_err(|e| e.to_string())?;
    for (mi, world) in instances {
        let Some(mesh) = scene.meshes.get(mi) else { continue };
        let base = out.positions.len();
        if base + mesh.positions.len() > MAX_MODEL_VERTICES {
            return Err(format!("more than {MAX_MODEL_VERTICES} points"));
        }
        for p in &mesh.positions {
            let q = transform_point(&world, *p);
            // y up and z towards the viewer become y down and z away: a half turn about x
            out.positions.push([q[0] as f32, -q[1] as f32, -q[2] as f32]);
        }
        for part in &mesh.parts {
            let colour = part
                .material
                .and_then(|m| scene.materials.get(m))
                .map(|m| [0, 1, 2].map(|i| (linear_to_srgb(m.base_color[i]).clamp(0.0, 1.0) * 255.0).round() as u8))
                .unwrap_or([200, 200, 200]);
            for t in part.triangles_in(&mesh.positions) {
                if out.triangles.len() >= MAX_MODEL_TRIANGLES {
                    return Err(format!("more than {MAX_MODEL_TRIANGLES} triangles"));
                }
                let idx = t.map(|c| base as u64 + c.position as u64);
                if idx.iter().all(|i| (*i as usize) < out.positions.len()) {
                    out.triangles.push(idx.map(|i| i as u32));
                    out.colours.push(colour);
                }
            }
        }
    }
    if out.triangles.is_empty() {
        return Err("no triangles to show".into());
    }
    Ok(out.sanitized().normalised())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CUBE_OBJ: &str = "v -1 -1 -1\nv 1 -1 -1\nv 1 1 -1\nv -1 1 -1\nv -1 -1 1\nv 1 -1 1\nv 1 1 1\nv -1 1 1\n\
f 1 2 3 4\nf 5 8 7 6\nf 1 5 6 2\nf 2 6 7 3\nf 3 7 8 4\nf 5 1 4 8\n";

    #[test]
    fn an_obj_cube_is_flattened_turned_and_normalised() {
        let m = read_model(CUBE_OBJ.as_bytes(), "cube.obj").unwrap();
        assert_eq!(m.triangles.len(), 12, "six quads, two triangles each");
        assert_eq!(m.colours.len(), 12);
        for p in &m.positions {
            assert!(p.iter().all(|v| (v.abs() - 0.5).abs() < 1e-6), "{p:?}");
        }
        // the file's top (y = +1) is ToonCraft's top (y = −0.5, up the screen)
        let top = "v 0 0 0\nv 1 0 0\nv 0 2 0\nf 1 2 3\n";
        let t = read_model(top.as_bytes(), "t.obj").unwrap();
        let y: Vec<f32> = t.positions.iter().map(|p| p[1]).collect();
        assert!(y[2] < y[0], "{y:?}");
    }

    #[test]
    fn a_binary_stl_reads() {
        // 80-byte header, one triangle
        let mut b = vec![0u8; 80];
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&[0u8; 12]);
        for v in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
            for c in v {
                b.extend_from_slice(&c.to_le_bytes());
            }
        }
        b.extend_from_slice(&[0u8; 2]);
        let m = read_model(&b, "tri.stl").unwrap();
        assert_eq!(m.triangles.len(), 1);
    }

    #[test]
    fn a_gltf_written_by_craft_mesh_reads_back() {
        let mesh = craft_mesh::Mesh {
            name: "tri".into(),
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            parts: vec![craft_mesh::Part { material: Some(0), corners: (0..3).map(craft_mesh::Corner::at).collect(), ..Default::default() }],
            ..Default::default()
        };
        let mat = craft_mesh::Material { base_color: [1.0, 0.0, 0.0, 1.0], ..Default::default() };
        let scene = Scene::from_meshes(vec![mesh], vec![mat]);
        let glb = gltf::write_glb(&scene, &Limits::default()).unwrap();
        // recognised by its signature even without the extension
        let m = read_model(&glb, "model.bin").unwrap();
        assert_eq!(m.triangles.len(), 1);
        assert_eq!(m.colours[0], [255, 0, 0]);
    }

    #[test]
    fn hostile_files_are_errors() {
        assert!(read_model(b"", "x.obj").is_err(), "nothing to show");
        assert!(read_model(b"not a mesh", "x.png").is_err());
        assert!(read_model(&[0u8; 30], "x.stl").is_err());
        assert!(read_model(b"glTF\x02\x00\x00\x00\xff\xff\xff\xff", "x.glb").is_err());
        // faces naming points that are not there are left out, not followed
        assert!(read_model(b"v 0 0 0\nf 1 2 3\n", "x.obj").is_err());
        assert!(read_model_file(Path::new("/nonexistent/model.glb")).is_err());
        // a glTF whose buffer is another file is refused (nothing outside the file is opened)
        let external = br#"{"asset":{"version":"2.0"},"buffers":[{"uri":"mesh.bin","byteLength":36}],"bufferViews":[{"buffer":0,"byteLength":36}],"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}],"meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],"nodes":[{"mesh":0}],"scenes":[{"nodes":[0]}],"scene":0}"#;
        assert!(read_model(external, "x.gltf").is_err());
    }
}
