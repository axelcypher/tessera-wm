// Waves: seven layers of sine swells, from the bright horizon down to the deep sea.
// Cost: two sin per layer, no noise.

float hash12(float2 p)
{
    float3 p3 = frac(float3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return frac((p3.x + p3.y) * p3.z);
}

float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    float t = time * speed;
    // Canvas coordinates (the whole desktop with span = "desktop", otherwise this monitor).
    float2 c = canvas_uv(uv);
    float ratio = canvas_size.x / max(canvas_size.y, 1.0);
    float x = c.x * ratio;
    float px = 1.5 * canvas_rect.w / (max(resolution.y, 1.0) * max(canvas_size.y, 1.0));

    // Dusk sky: deep blue at the top, glowing towards the horizon, with a low sun.
    float h = saturate(c.y / 0.45);
    float3 col = lerp(float3(0.05, 0.08, 0.20), sky.rgb, h * h);
    float2 sun = float2(0.5 * ratio, 0.36);
    float2 ds = float2(x, c.y) - sun;
    col += sky.rgb * (0.9 * exp(-dot(ds, ds) * 900.0) + 0.25 * exp(-dot(ds, ds) * 25.0));

    [unroll] for (int i = 0; i < 7; i++)
    {
        float fi = (float)i;
        float k = fi / 6.0; // 0 = farthest layer
        float base = 0.38 + 0.09 * fi;
        float amp = (0.006 + 0.010 * fi) * amplitude;
        float freq = 9.0 - fi * 0.9;
        float y = base
                + amp * sin(x * freq + t * (0.6 + 0.25 * fi) + fi * 1.7)
                + amp * 0.5 * sin(x * freq * 2.3 - t * (0.9 + 0.2 * fi) + fi * 4.1);
        float d = c.y - y; // > 0 below the crest
        float fill = smoothstep(-px, px, d);
        float3 layer = lerp(color_far.rgb, color_near.rgb, k);
        layer *= 0.8 + 0.35 * exp(-max(d, 0.0) * 25.0);          // lit crest
        layer += sky.rgb * 0.12 * (1.0 - k) * exp(-max(d, 0.0) * 120.0); // sky reflection
        col = lerp(col, layer, fill);
    }

    col += (hash12(pos.xy + frac(time) * 61.0) - 0.5) / 255.0;
    return float4(col, 1.0);
}
