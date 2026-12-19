const PI: f32 = 3.14159265359;

struct FrameUniforms {
    view_proj: mat4x4<f32>,
    model: mat4x4<f32>,
    camera_pos: vec4<f32>,
    light_dir: vec4<f32>,
    base_color: vec4<f32>,
    // x = metallic, y = roughness, z = exposure, w = elapsed_time
    pbr_params: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> uniforms: FrameUniforms;
@group(0) @binding(1)
var albedo_tex: texture_2d<f32>;
@group(0) @binding(2)
var albedo_sampler: sampler;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec3<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec3<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    let world = uniforms.model * vec4<f32>(in.position, 1.0);
    out.clip_position = uniforms.view_proj * world;
    out.world_pos = world.xyz;
    out.world_normal = normalize((uniforms.model * vec4<f32>(in.normal, 0.0)).xyz);
    out.uv = in.uv;
    out.color = in.color;
    return out;
}

fn distribution_ggx(ndoth: f32, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = a * a;
    let denom = (ndoth * ndoth) * (a2 - 1.0) + 1.0;
    return a2 / max(PI * denom * denom, 0.0001);
}

fn geometry_schlick_ggx(ndotv: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) / 8.0;
    return ndotv / max(ndotv * (1.0 - k) + k, 0.0001);
}

fn geometry_smith(ndotv: f32, ndotl: f32, roughness: f32) -> f32 {
    return geometry_schlick_ggx(ndotv, roughness) * geometry_schlick_ggx(ndotl, roughness);
}

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn studio_environment(dir: vec3<f32>, roughness: f32) -> vec3<f32> {
    let up = clamp(dir.y * 0.5 + 0.5, 0.0, 1.0);
    let ground = vec3<f32>(0.05, 0.06, 0.10);
    let horizon = vec3<f32>(0.24, 0.30, 0.44);
    let sky = vec3<f32>(0.48, 0.68, 0.95);
    let grad = mix(mix(ground, horizon, smoothstep(0.0, 0.52, up)), sky, smoothstep(0.48, 1.0, up));

    // Soft studio softbox highlights for crisp metallic reflections
    let softbox_a = pow(max(dot(dir, normalize(vec3<f32>(0.65, 0.70, 0.45))), 0.0), mix(48.0, 4.0, roughness));
    let softbox_b = pow(max(dot(dir, normalize(vec3<f32>(-0.75, 0.35, -0.55))), 0.0), mix(36.0, 4.0, roughness));
    return grad + vec3<f32>(1.3, 1.2, 1.05) * softbox_a * 0.65 + vec3<f32>(0.45, 0.75, 1.2) * softbox_b * 0.45;
}

fn aces_tonemap(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let tex_color = textureSample(albedo_tex, albedo_sampler, in.uv).rgb;
    let albedo = tex_color * in.color * uniforms.base_color.rgb;
    let metallic = clamp(uniforms.pbr_params.x, 0.0, 1.0);
    let roughness = clamp(uniforms.pbr_params.y, 0.04, 1.0);
    let exposure = max(uniforms.pbr_params.z, 0.1);

    let n = normalize(in.world_normal);
    let v = normalize(uniforms.camera_pos.xyz - in.world_pos);
    let l = normalize(uniforms.light_dir.xyz);
    let h = normalize(v + l);

    let ndotv = max(dot(n, v), 0.001);
    let ndotl = max(dot(n, l), 0.0);
    let ndoth = max(dot(n, h), 0.0);
    let hdotv = max(dot(h, v), 0.0);

    let f0 = mix(vec3<f32>(0.04), albedo, metallic);
    let f = fresnel_schlick(hdotv, f0);
    let ndf = distribution_ggx(ndoth, roughness);
    let g = geometry_smith(ndotv, ndotl, roughness);

    let specular = (ndf * g * f) / max(4.0 * ndotv * ndotl, 0.001);
    let kd = (vec3<f32>(1.0) - f) * (1.0 - metallic);
    let radiance = vec3<f32>(2.4, 2.3, 2.15);
    let direct = (kd * albedo / PI + specular) * radiance * ndotl;

    // Subtle cool rim fill light from opposite side
    let fill_dir = normalize(vec3<f32>(-l.x, 0.35, -l.z));
    let fill_ndotl = max(dot(n, fill_dir), 0.0);
    let fill = (kd * albedo / PI) * vec3<f32>(0.35, 0.50, 0.80) * fill_ndotl;

    // Procedural IBL ambient + specular reflection
    let r = reflect(-v, n);
    let env_spec = studio_environment(r, roughness);
    let env_diff = studio_environment(n, 0.95);
    let f_env = fresnel_schlick(ndotv, f0);
    let ambient = (vec3<f32>(1.0) - f_env) * (1.0 - metallic) * albedo * env_diff * 0.45
        + f_env * env_spec * (1.0 - roughness * 0.55) * 0.85;

    let color = aces_tonemap((direct + fill + ambient) * exposure);
    return vec4<f32>(color, 1.0);
}
