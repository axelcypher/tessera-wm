// Wave: a sine wave travelling along the canvas blends between two colours.

float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    float x = uv.x * scale - time * speed;
    float w = 0.5 + 0.5 * sin(x * 6.2831853);
    w = pow(saturate(w), sharpness);
    return float4(lerp(color_b.rgb, color_a.rgb, w), 1.0);
}
