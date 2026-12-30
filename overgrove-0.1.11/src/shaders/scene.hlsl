cbuffer Frame : register(b0) {
    row_major float4x4 vp, sunVp, camRot;
    float4 cam;      // xyz, clock
    float4 sunDir;   // w: how far the textures reach over the clay
    float4 sunCol, ambient, shade;
    float4 lampPos[3], lampCol[3];
    float4 high, low, warm;
    float4 lens;     // half width, half height, stars, shadow texel
};
cbuffer Obj : register(b1) {
    row_major float4x4 world;
    float4 tint;
    float4 ring;     // reach, gone, whether blocks move, portal shine
    float4 uvs;      // uv scale x, y, strip speed, portal burn
};
Texture2DArray tiles : register(t0);
Texture2D tex : register(t1);
Texture2D<float> shadowMap : register(t2);
SamplerState nearMag : register(s0);   // sharp texels up close, filtered far away
SamplerState nearest : register(s1);
SamplerComparisonState shadowCmp : register(s2);

struct In { int4 p : P; int4 c : C; uint4 t : T; };
struct V {
    float4 pos : SV_Position;
    centroid float2 uv : A;            // never sampled outside its own texture, even on an edge pixel
    float3 w : B;
    float3 n : C;
    float2 l : D;                      // light, alpha
    nointerpolation uint layer : E;
};
static const float3 NORMALS[6] = { float3(0,1,0), float3(0,-1,0), float3(0,0,1), float3(0,0,-1), float3(1,0,0), float3(-1,0,0) };
float hash(float3 p) { return frac(sin(dot(p, float3(12.9898, 78.233, 37.719))) * 43758.5453); }
float3 linearise(float3 c) { return pow(abs(c), 2.2); }
float4 encode(float3 c, float a) { return float4(pow(saturate(c), 1.0 / 2.2), a); }

// Every block moves on its own: a ring travels out from the player's feet, and
// blocks rise into place behind it or drop away in front of it.
float3 place(float3 v, float3 c) {
    float r = hash(floor(c));
    float at = length(c.xz - 0.5) + max(0, -c.y) * 0.22 + max(0, c.y) * 0.5 + r * 1.6;
    float t = saturate((ring.x - at) / 4.5) * (1 - smoothstep(0, 1, saturate((ring.y - at) / 3)));
    if (t >= 1) return v;              // settled blocks keep their exact corners, so no gap can open
    float b = t - 1, e = 1 + 2.1 * b * b * b + 1.1 * b * b;
    float3 p = c + (v - c) * smoothstep(0, 0.55, t);
    p.y -= (1 - e) * (5 + r * 5);
    p.xz += (c.xz - 0.5) * (1 - e) * 0.10;
    return p;
}
V vsMain(In i) {
    V o;
    float3 v = i.p.xyz / 256.0;
    if (ring.z > 0.5) v = place(v, i.c.xyz * 0.5);
    float4 w = mul(float4(v, 1), world);
    o.pos = mul(w, vp);
    o.w = w.xyz;
    o.n = normalize(mul(NORMALS[i.c.w], (float3x3)world));
    o.uv = i.t.xy * uvs.xy;
    o.l = i.t.zw / 255.0;
    o.layer = i.p.w;
    return o;
}
struct S { float4 pos : SV_Position; float2 uv : A; nointerpolation uint layer : B; };
S vsShadow(In i) {
    S o;
    float3 v = i.p.xyz / 256.0;
    if (ring.z > 0.5) v = place(v, i.c.xyz * 0.5);
    o.pos = mul(mul(float4(v, 1), world), sunVp);
    o.uv = i.t.xy * uvs.xy;
    o.layer = i.p.w;
    return o;
}
void psShadow(S i) { clip(tiles.Sample(nearMag, float3(i.uv, i.layer)).a - 0.5); }

float sunlight(float3 w, float3 n) {
    float d = dot(n, sunDir.xyz);
    if (d <= 0) return 0;
    float4 p = mul(float4(w + n * 0.06, 1), sunVp);
    float2 uv = p.xy * float2(0.5, -0.5) + 0.5;
    if (any(uv < 0) || any(uv > 1)) return d;
    float s = 0;
    [unroll] for (int y = -1; y <= 1; y++)
        [unroll] for (int x = -1; x <= 1; x++)
            s += shadowMap.SampleCmpLevelZero(shadowCmp, uv + float2(x, y) * lens.w * 1.2, p.z);
    return d * s / 9;
}
float3 lit(float3 albedo, float3 w, float3 n, float ao) {
    float3 l = ambient.rgb * (0.86 + 0.14 * n.y) + sunCol.rgb * sunlight(w, n);
    [unroll] for (int k = 0; k < 3; k++) {
        float3 d = lampPos[k].xyz - w;
        float q = dot(d, d);
        l += lampCol[k].rgb * (0.35 + 0.65 * saturate(dot(n, d) / sqrt(q + 0.01))) / (1 + q * 0.45) * saturate(1 - q / 110);
    }
    return albedo * l * lerp(shade.rgb, 1, ao);
}
// Cut-out edges follow the texel outline but are smoothed like any other edge.
float cut(float a) { return saturate((a - 0.5) / max(fwidth(a), 0.0001) + 0.5); }

// Block by block, the textures travel out over plain clay.
float textured(float3 w, float3 n) {
    float3 cell = floor(w - n * 0.01);
    return step(length(cell.xz) + abs(cell.y) * 0.3 + hash(cell) * 1.5, sunDir.w);
}
static const float3 CLAY = float3(0.80, 0.825, 0.79);
float4 psBlock(V i) : SV_Target {
    float4 t = tiles.Sample(nearMag, float3(i.uv, i.layer));
    float a = cut(t.a);
    clip(a - 0.02);
    return encode(lit(linearise(lerp(CLAY, t.rgb, textured(i.w, i.n))), i.w, i.n, i.l.x), a);
}
float4 psSkin(V i) : SV_Target {
    float4 t = tex.Sample(nearest, i.uv);
    clip(t.a - 0.4);
    return encode(lit(linearise(t.rgb), i.w, i.n, 1), 1);
}
float4 strip(float2 uv, float speed, float frames) {
    float f = cam.w * speed, a = floor(f);
    float2 u = float2(uv.x, frac(uv.y) * 0.998 + 0.001);
    return lerp(tex.SampleLevel(nearest, float2(u.x, (u.y + fmod(a, frames)) / frames), 0),
                tex.SampleLevel(nearest, float2(u.x, (u.y + fmod(a + 1, frames)) / frames), 0), frac(f));
}
float4 psWater(V i) : SV_Target {
    float4 t = lerp(float4(0.62, 0.70, 0.76, 0.8), strip(i.uv, uvs.z, 32) * float4(tint.rgb, 1), textured(i.w, i.n));
    float3 v = normalize(cam.xyz - i.w);
    float glint = pow(saturate(dot(i.n, normalize(v + sunDir.xyz))), 60) * 0.35;
    float3 c = lit(linearise(t.rgb) * 1.5, i.w, i.n, 1) + sunCol.rgb * glint;
    return encode(c, i.l.y * tint.a);
}
float4 psPortal(V i) : SV_Target {
    // The flame front climbs from the bottom edge with a ragged top.
    float2 cell = float2(i.uv.x, 1 - i.uv.y) * float2(2, 3);
    float h = 1 - i.uv.y, burn = uvs.w, ragged = frac(sin(floor(cell.x * 16) * 91.7) * 437.5) * 0.18;
    clip(burn * 1.25 - ragged - h);
    float4 t = strip(frac(cell), 20, 32);
    float edge = smoothstep(0.12, 0, burn * 1.25 - ragged - h) * step(burn, 0.985);
    return float4(saturate(t.rgb * (1.05 + ring.w * 0.15) + float3(0.7, 0.35, 1) * edge), lerp(0.86, 1, ring.w));
}
float4 psCloud(V i) : SV_Target { return encode(tint.rgb * (0.80 + 0.20 * saturate(i.n.y) + 0.06 * i.n.x), tint.a); }
float4 psCard(V i) : SV_Target { return tex.Sample(nearest, i.uv) * tint; }

struct K { float4 pos : SV_Position; float3 d : A; };
K vsSky(uint i : SV_VertexID) {
    K o;
    float2 p = float2((i << 1) & 2, i & 2) * 2 - 1;
    o.pos = float4(p, 0, 1);
    o.d = mul(float3(p * lens.xy, -1), (float3x3)camRot);
    return o;
}
float4 psSky(K i) : SV_Target {
    float3 d = normalize(i.d);
    float3 c = lerp(low.rgb, high.rgb, smoothstep(-0.55, 0.28, d.y));
    c = lerp(c, warm.rgb, warm.a * exp(-abs(d.y + 0.10) * 5));
    if (lens.z > 0) {
        // Square stars, as in the game.
        float2 g = float2(atan2(d.x, d.z), asin(d.y)) * 46, q = floor(g), f = frac(g);
        float r = frac(sin(dot(q, float2(127.1, 311.7))) * 43758.5);
        float2 at = float2(frac(r * 57), frac(r * 91)) * 0.8;
        float on = step(0.93, r) * step(at.x, f.x) * step(f.x, at.x + 0.09) * step(at.y, f.y) * step(f.y, at.y + 0.09);
        c += on * lens.z * (0.15 + 0.6 * frac(r * 13));
    }
    c += (frac(sin(dot(i.pos.xy, float2(12.98, 78.23))) * 43758.5) - 0.5) / 255;   // no banding
    return float4(c, 1);
}
