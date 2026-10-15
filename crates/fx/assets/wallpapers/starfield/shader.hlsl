// Starfield: four parallax layers of stars. Each layer is a grid with at most one star per
// cell, placed away from the cell border so a pixel only has to look at its own cell.
// Cost: about 4 hash evaluations per layer.

float hash12(float2 p)
{
    float3 p3 = frac(float3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return frac((p3.x + p3.y) * p3.z);
}

float2 hash22(float2 p)
{
    float3 p3 = frac(float3(p.xyx) * float3(0.1031, 0.1030, 0.0973));
    p3 += dot(p3, p3.yzx + 33.33);
    return frac((p3.xx + p3.yz) * p3.zy);
}

float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    float t = time * speed;
    // Canvas coordinates (the whole desktop with span = "desktop", otherwise this monitor):
    // aspect correct, 0..1 vertically.
    float height = max(canvas_size.y, 1.0);
    float2 p = canvas_pos(uv) / height;
    float2 c = canvas_uv(uv);
    // One render pixel in units of the canvas height.
    float texel = canvas_rect.w / (max(resolution.y, 1.0) * height);

    float3 col = tint.rgb * (0.6 + 0.4 * c.y);
    col += float3(0.03, 0.01, 0.05) * exp(-abs(c.y - 0.55) * 4.0); // faint galactic band

    [unroll] for (int i = 0; i < 4; i++)
    {
        float fi = (float)i;                 // 0 = nearest layer
        float scale = 12.0 + fi * 10.0;      // cells per screen height
        float drift = t * 0.03 / (1.0 + fi * 0.9);
        float2 q = p * scale + float2(drift * scale, fi * 17.3);
        float2 cell = floor(q);
        float2 f = frac(q) - 0.5;
        float2 h = hash22(cell + fi * 31.0);
        float present = step(1.0 - density, hash12(cell + 91.0 + fi));
        float2 offset = (h - 0.5) * 0.6;     // keep the star inside its cell
        float d = length(f - offset);
        float pixel = scale * texel; // one render pixel in cell units
        float size = max((0.035 + 0.05 * h.y) * (1.0 - fi * 0.15), 1.2 * pixel);
        float core = saturate(1.0 - d / size);
        float halo = 0.04 * size / (d + size);
        float twinkle = 0.7 + 0.3 * sin(time * (1.5 + 4.0 * h.y) + h.x * 6.2831853);
        float3 starColor = lerp(float3(0.70, 0.80, 1.00), float3(1.00, 0.85, 0.70), h.x);
        col += starColor * (core * core + halo) * twinkle * present * (1.0 - fi * 0.18);
    }

    col += (hash12(pos.xy + frac(time) * 61.0) - 0.5) / 255.0;
    return float4(col, 1.0);
}
