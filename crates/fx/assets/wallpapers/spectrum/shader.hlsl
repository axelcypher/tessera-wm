// Spectrum: bars along the bottom (or a ring) whose heights follow the 16 audio bands,
// interpolated so that any number of bars looks smooth. Without sound only a faint
// baseline remains.

float hash12(float2 p)
{
    float3 p3 = frac(float3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return frac((p3.x + p3.y) * p3.z);
}

// Band value at a position 0..1 across the spectrum (linear interpolation between bands).
float band_at(float x)
{
    float f = saturate(x) * 15.0;
    uint i = (uint)f;
    return lerp(audio_band(i), audio_band(i + 1u), frac(f));
}

float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    // Canvas coordinates: with span = "desktop" the bars run along the bottom of the whole
    // desktop (the ring sits in its centre), otherwise of this monitor.
    float2 c = canvas_uv(uv);
    float ratio = canvas_size.x / max(canvas_size.y, 1.0);
    float px = 1.5 * canvas_rect.w / (max(resolution.y, 1.0) * max(canvas_size.y, 1.0));
    float n = (float)max(bars, 1);
    float3 col = float3(0.015, 0.010, 0.030) * (1.0 + 2.0 * audio_bass);
    col += float3(0.02, 0.01, 0.04) * (1.0 - c.y);

    if (ring)
    {
        float2 p = (c - 0.5) * float2(ratio, 1.0);
        float r = length(p);
        float a = atan2(p.x, -p.y) / 6.2831853 + 0.5; // 0..1 clockwise from the bottom
        float m = abs(a * 2.0 - 1.0);                  // mirrored: bass at the bottom
        float v = band_at(1.0 - m);
        float r0 = 0.18 + 0.03 * audio_bass;
        float r1 = r0 + 0.01 + v * 0.22 * height;
        float inside = smoothstep(r0 - px, r0 + px, r) * (1.0 - smoothstep(r1 - px, r1 + px, r));
        float seg = frac(a * n);
        inside *= smoothstep(0.0, 0.15, seg) * smoothstep(1.0, 0.85, seg);
        float3 c = lerp(color_a.rgb, color_b.rgb, 1.0 - m);
        col += c * inside;
        col += c * glow * 0.5 * v * exp(-abs(r - r1) * 30.0);
        col += c * 0.04 * exp(-abs(r - r0) * 60.0); // baseline circle
    }
    else
    {
        float idx = floor(c.x * n);
        float center = (idx + 0.5) / n;
        float v = band_at(center);
        float hgt = 0.004 + v * 0.7 * height;
        float y = 1.0 - c.y; // 0 at the bottom
        float fx = frac(c.x * n);
        float gap = smoothstep(0.0, 0.12, fx) * smoothstep(1.0, 0.88, fx);
        float bar = (1.0 - smoothstep(hgt - px, hgt + px, y)) * gap;
        float3 c = lerp(color_a.rgb, color_b.rgb, center);
        float shade = 0.55 + 0.45 * saturate(y / max(hgt, 0.001));
        col += c * bar * shade;
        col += c * glow * 0.35 * v * gap * exp(-max(y - hgt, 0.0) * 18.0) * (1.0 - bar);
    }

    col += (hash12(pos.xy + frac(time) * 61.0) - 0.5) / 255.0;
    return float4(col, 1.0);
}
