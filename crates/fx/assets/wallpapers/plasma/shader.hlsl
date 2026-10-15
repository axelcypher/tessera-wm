// Plasma: four interfering sine fields mapped through a cosine colour palette.
// Cost: a handful of sin/cos per pixel.

float hash12(float2 p)
{
    float3 p3 = frac(float3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return frac((p3.x + p3.y) * p3.z);
}

float3 palette(float t)
{
    // Cosine palette (Inigo Quilez): a + b * cos(2 pi (c t + d)).
    return 0.5 + 0.5 * cos(6.2831853 * (t + float3(0.0, 0.33, 0.67)));
}

float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    float t = time * speed;
    // Canvas coordinates (the whole desktop with span = "desktop", otherwise this monitor).
    float ratio = canvas_size.x / max(canvas_size.y, 1.0);
    float2 p = (canvas_uv(uv) - 0.5) * float2(ratio, 1.0) * scale;

    float v = sin(p.x + t);
    v += sin((p.y + t) * 0.5);
    v += sin((p.x + p.y + t) * 0.5);
    float2 c = p + 0.5 * scale * float2(sin(t * 0.2), cos(t * 0.33));
    v += sin(sqrt(dot(c, c) + 1.0) + t);
    v *= 0.5; // -2..2

    float3 col = palette(v * 0.25 + 0.5 + t * 0.03);
    float lum = dot(col, float3(0.299, 0.587, 0.114));
    col = lerp(float3(lum, lum, lum), col, saturation) * brightness;
    col += (hash12(pos.xy + frac(time) * 61.0) - 0.5) / 255.0;
    return float4(col, 1.0);
}
