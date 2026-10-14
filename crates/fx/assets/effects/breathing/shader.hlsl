// Breathing: a single colour whose brightness follows a smooth in/out curve.

float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    float phase = time / max(period, 0.1);
    float s = 0.5 - 0.5 * cos(phase * 6.2831853);
    s = s * s * (3.0 - 2.0 * s); // linger a little at full and minimum brightness
    float b = lerp(min_brightness, 1.0, s);
    return float4(color.rgb * b, 1.0);
}
