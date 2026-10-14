// Rainbow: the hue runs along the canvas and scrolls over time.

float3 hsv2rgb(float h, float s, float v)
{
    float3 rgb = saturate(abs(frac(h + float3(0.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0) - 1.0);
    return v * lerp(float3(1.0, 1.0, 1.0), rgb, s);
}

float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    float h = frac(uv.x * scale + uv.y * 0.15 - time * speed);
    return float4(hsv2rgb(h, saturation, 1.0), 1.0);
}
