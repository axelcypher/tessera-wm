// Aurora: the colours of the aurora wallpaper, flowing along the canvas with drifting rays.

float hash11(float p)
{
    p = frac(p * 0.1031);
    p *= p + 33.33;
    p *= p + p;
    return frac(p);
}

float vnoise1(float x)
{
    float i = floor(x);
    float f = frac(x);
    float u = f * f * (3.0 - 2.0 * f);
    return lerp(hash11(i), hash11(i + 1.0), u);
}

float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    float t = time * speed;
    float x = uv.x * aspect;
    float n = 0.65 * vnoise1(x * 1.3 + t * 0.25) + 0.35 * vnoise1(x * 3.1 - t * 0.4 + 7.0);
    float rays = 0.45 + 0.55 * vnoise1(x * 9.0 + t * 0.8 + 3.0);
    float h = saturate(n * 1.3 - 0.15 + 0.35 * (0.5 - uv.y));
    float3 c = lerp(color_low.rgb, color_high.rgb, h) * rays * intensity;
    return float4(c, 1.0);
}
