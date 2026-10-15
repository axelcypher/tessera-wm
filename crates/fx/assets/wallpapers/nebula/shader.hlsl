// Nebula: fractal noise warped by fractal noise (three fbm evaluations, ten octaves in total)
// coloured by three tints, over sparse stars. The heaviest built-in; the manifest caps it at
// 24 fps. Lower render_scale on weak GPUs; the soft clouds hide the upscaling well.

float hash12(float2 p)
{
    float3 p3 = frac(float3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return frac((p3.x + p3.y) * p3.z);
}

float vnoise2(float2 p)
{
    float2 i = floor(p);
    float2 f = frac(p);
    float2 u = f * f * (3.0 - 2.0 * f);
    float a = hash12(i);
    float b = hash12(i + float2(1.0, 0.0));
    float c = hash12(i + float2(0.0, 1.0));
    float d = hash12(i + float2(1.0, 1.0));
    return lerp(lerp(a, b, u.x), lerp(c, d, u.x), u.y);
}

static const float2x2 ROT = float2x2(0.80, 0.60, -0.60, 0.80);

float fbm3(float2 p)
{
    float v = 0.0;
    float a = 0.5;
    [unroll] for (int o = 0; o < 3; o++)
    {
        v += a * vnoise2(p);
        p = mul(ROT, p) * 2.02 + 3.1;
        a *= 0.5;
    }
    return v / 0.875;
}

float fbm4(float2 p)
{
    float v = 0.0;
    float a = 0.5;
    [unroll] for (int o = 0; o < 4; o++)
    {
        v += a * vnoise2(p);
        p = mul(ROT, p) * 2.03 + 1.7;
        a *= 0.5;
    }
    return v / 0.9375;
}

float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    float t = time * speed * 0.05;
    // Canvas coordinates (the whole desktop with span = "desktop", otherwise this monitor).
    float ratio = canvas_size.x / max(canvas_size.y, 1.0);
    float2 p = (canvas_uv(uv) - 0.5) * float2(ratio, 1.0) * scale;

    float2 q = float2(fbm3(p + float2(0.0, t)), fbm3(p + float2(5.2, 1.3) - t));
    float f = fbm4(p + 3.0 * q + float2(1.7, 9.2) + t * 0.7);

    float3 col = lerp(float3(0.01, 0.005, 0.02), color_a.rgb, saturate(f * 1.6));
    col = lerp(col, color_c.rgb, saturate(q.y * q.y * 1.4) * 0.6);
    col = lerp(col, color_b.rgb, saturate(pow(max(f, 0.0), 3.0) * 2.2));
    col *= 0.25 + 1.1 * f * f;

    // Stars in cells of 3 canvas pixels: one grid for every monitor of the desktop canvas,
    // whatever its internal resolution (without the canvas, 3 render pixels).
    float2 cell = floor(canvas_pos(uv) / 3.0);
    float star = step(0.997, hash12(cell)) * (0.5 + 0.5 * hash12(cell + 5.0));
    col += star * (1.0 - saturate(f * 1.5));

    col = 1.0 - exp(-col * 1.3);
    col += (hash12(pos.xy + frac(time) * 61.0) - 0.5) / 255.0;
    return float4(col, 1.0);
}
