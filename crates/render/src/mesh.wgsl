// Grown surfaces (crates/grow): plain lit triangle meshes, one colour each.

struct Globals {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    light_dir: vec4<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    // Per mesh (instance step).
    @location(2) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) @interpolate(flat) color: vec4<f32>,
};

@vertex
fn vs_main(v: VsIn) -> VsOut {
    var out: VsOut;
    out.clip = globals.view_proj * vec4<f32>(v.position, 1.0);
    out.world = v.position;
    out.normal = v.normal;
    out.color = v.color;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    var n = normalize(in.normal);
    let view = normalize(globals.eye.xyz - in.world);
    // Seen from inside (a cut region, or a camera in the wood): light the face we see.
    if dot(n, view) < 0.0 {
        n = -n;
    }
    let l = globals.light_dir.xyz;
    // Sky above, warm ground bounce below, a key light, and a soft rim so
    // silhouettes read against the paper.
    let hemi = mix(vec3<f32>(0.42, 0.40, 0.36), vec3<f32>(0.92, 0.93, 0.95), n.y * 0.5 + 0.5);
    let key = max(dot(n, l), 0.0);
    let rim = pow(1.0 - max(dot(n, view), 0.0), 3.0) * 0.25;
    let lit = in.color.rgb * (hemi * 0.55 + vec3<f32>(key * 0.6)) + vec3<f32>(rim);
    return vec4<f32>(lit, in.color.a);
}

// Guide lines (a drawing plane's grid): depth-tested so objects hide them.

struct LineIn {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct LineOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_line(v: LineIn) -> LineOut {
    var out: LineOut;
    out.clip = globals.view_proj * vec4<f32>(v.position, 1.0);
    out.color = v.color;
    return out;
}

@fragment
fn fs_line(in: LineOut) -> @location(0) vec4<f32> {
    return in.color;
}
