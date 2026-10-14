// Static: one solid colour (rendered at 5 fps; the workspace flash still animates smoothly
// because it is blended on the CPU at the configured RGB rate).

float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    return float4(color.rgb, 1.0);
}
