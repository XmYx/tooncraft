// One round dry dab over a region of pixels, exactly as the CPU brush stamps it
// (tooncraft-brush: `Dab::coverage` for a round tip, then the dry stamp).

struct Params {
    x: f32,
    y: f32,
    radius: f32,
    alpha: f32,
    cos_a: f32,
    sin_a: f32,
    roundness: f32,
    hardness: f32,
    x0: i32,
    y0: i32,
    width: u32,
    height: u32,
    opacity: u32,
    colour: u32,
    flags: u32,
    pad: u32,
}

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage, read> original: array<u32>;
@group(0) @binding(2) var<storage, read_write> current: array<u32>;
@group(0) @binding(3) var<storage, read_write> cov: array<u32>;

const ERASER: u32 = 1u;
const BUILD: u32 = 2u;

// a·b/255, rounded (tooncraft-raster's mul8)
fn mul8(a: u32, b: u32) -> u32 {
    let t = a * b + 128u;
    return (t + (t >> 8u)) >> 8u;
}

fn channel(c: u32, k: u32) -> u32 {
    return (c >> (8u * k)) & 255u;
}

fn scale(c: u32, o: u32) -> u32 {
    return mul8(channel(c, 0u), o) | (mul8(channel(c, 1u), o) << 8u) | (mul8(channel(c, 2u), o) << 16u) | (mul8(channel(c, 3u), o) << 24u);
}

// source-over for premultiplied pixels, with the CPU's saturating add
fn over(dst: u32, src: u32) -> u32 {
    let inv = 255u - channel(src, 3u);
    if inv == 0u {
        return src;
    }
    var out = 0u;
    for (var k = 0u; k < 4u; k++) {
        out |= min(channel(src, k) + mul8(channel(dst, k), inv), 255u) << (8u * k);
    }
    return out;
}

// Rust's f32::round for the non-negative values here (WGSL's round is half to even)
fn round_up(v: f32) -> f32 {
    return floor(v + 0.5);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) g: vec3<u32>) {
    if g.x >= p.width || g.y >= p.height {
        return;
    }
    let i = g.y * p.width + g.x;
    let cx = f32(p.x0 + i32(g.x)) + 0.5 - p.x;
    let cy = f32(p.y0 + i32(g.y)) + 0.5 - p.y;
    let u = cx * p.cos_a + cy * p.sin_a;
    let v = (-cx * p.sin_a + cy * p.cos_a) / max(p.roundness, 0.1);
    let d = sqrt(u * u + v * v);
    let r = max(p.radius, 0.25);
    var a: f32;
    if p.hardness <= 0.0 {
        let t = min(d / r, 1.0);
        let q = max(1.0 - t * t, 0.0);
        a = q * q;
    } else {
        let edge = max(r * (1.0 - p.hardness), 0.7);
        let inner = r - edge;
        if d <= inner {
            a = 1.0;
        } else {
            let t = clamp((d - inner) / (r + 0.5 - inner), 0.0, 1.0);
            a = 1.0 - t * t * (3.0 - 2.0 * t);
        }
    }
    if a <= 0.0 {
        return;
    }
    a = clamp(a * p.alpha, 0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let old = f32(cov[i]) / 65535.0;
    var grown = max(old, a);
    if (p.flags & BUILD) != 0u {
        grown = old + a * (1.0 - old);
    }
    if grown <= old {
        return;
    }
    cov[i] = u32(round_up(grown * 65535.0));
    let k = min(u32(round_up(grown * f32(p.opacity))), 255u);
    let base = original[i];
    if (p.flags & ERASER) != 0u {
        current[i] = scale(base, 255u - k);
    } else {
        current[i] = over(base, scale(p.colour, k));
    }
}
