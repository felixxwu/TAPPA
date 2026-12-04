// What the GL variants of the level shaders read in place of storage buffers: the mesh vertex and the visible instance arrive as vertex attributes.
struct VertexIn {
    @location(0) a: vec4<f32>,
    @location(1) b: vec4<f32>,
    @location(2) color: vec4<f32>,
}

struct InstanceIn {
    @location(3) r0: vec4<f32>,
    @location(4) r1: vec4<f32>,
    @location(5) r2: vec4<f32>,
    @location(6) custom: f32,
}

fn instance_of(i: InstanceIn) -> Instance {
    return Instance(i.r0, i.r1, i.r2, 0u, 0.0, 0.0, i.custom);
}
