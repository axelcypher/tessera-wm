// Gradient: four colour stops along a slowly rotating axis plus a drifting soft glow.
// Cost: a few arithmetic instructions; the manifest caps it at 15 fps.

float hash12(float2 p)
{
    float3 p3 = frac(float3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return frac((p3.x + p3.y) * p3.z);
}

float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    float a = time * speed * 0.1; // radians
    float2 dir = float2(cos(a), sin(a));
    // Canvas coordinates (the whole desktop with span = "desktop", otherwise this monitor).
    float ratio = canvas_size.x / max(canvas_size.y, 1.0);
    float2 p = (canvas_uv(uv) - 0.5) * float2(ratio, 1.0);
    float halfDiagonal = 0.5 * length(float2(ratio, 1.0));
    float s = saturate(dot(p, dir) / halfDiagonal * 0.5 + 0.5);

    float k = s * 3.0;
    float3 c = lerp(color_a.rgb, color_b.rgb, smoothstep(0.0, 1.0, k));
    c = lerp(c, color_c.rgb, smoothstep(1.0, 2.0, k));
    c = lerp(c, color_d.rgb, smoothstep(2.0, 3.0, k));

    float2 g = float2(cos(a * 1.7), sin(a * 1.3)) * 0.35 * float2(ratio, 1.0);
    float2 dg = p - g;
    c += 0.05 * exp(-dot(dg, dg) * 3.0);

    // Dithering keeps large smooth gradients free of 8-bit banding.
    c += (hash12(pos.xy + frac(time) * 61.0) - 0.5) / 255.0;
    return float4(c, 1.0);
}
