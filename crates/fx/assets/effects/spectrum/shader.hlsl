// Spectrum: the 16 audio bands spread across the canvas. Each column glows with the
// loudness of its band; on matrix devices (keyboards) the lit height also follows it.

float band_at(float x)
{
    float f = saturate(x) * 15.0;
    uint i = (uint)f;
    return lerp(audio_band(i), audio_band(i + 1u), frac(f));
}

float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    float v = band_at(uv.x);
    float lit = step(1.0 - uv.y, v);
    float3 c = lerp(color_a.rgb, color_b.rgb, uv.x);
    float b = max(idle, saturate(v * 0.75 + lit * 0.25));
    return float4(c * b, 1.0);
}
