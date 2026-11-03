// Aurora: three noise-driven curtains of light over a starry night sky and a mountain ridge.
// Cost: about 30 hash evaluations per pixel (1D noise only), no texture reads.

float hash11(float p)
{
    p = frac(p * 0.1031);
    p *= p + 33.33;
    p *= p + p;
    return frac(p);
}

float hash12(float2 p)
{
    float3 p3 = frac(float3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return frac((p3.x + p3.y) * p3.z);
}

float vnoise1(float x)
{
    float i = floor(x);
    float f = frac(x);
    float u = f * f * (3.0 - 2.0 * f);
    return lerp(hash11(i), hash11(i + 1.0), u);
}

float fbm1(float x)
{
    float v = 0.0;
    float a = 0.5;
    [unroll] for (int o = 0; o < 3; o++)
    {
        v += a * vnoise1(x);
        x = x * 2.03 + 17.1;
        a *= 0.5;
    }
    return v / 0.875;
}

float3 curtain(float2 uv, float x, float t, float layer)
{
    // Lower edge of the curtain; uv.y grows downwards.
    float edge = 0.30 + 0.09 * layer
               + 0.16 * (fbm1(x * 1.1 + t * 0.10 + layer * 13.7) - 0.5)
               + 0.05 * sin(x * 2.3 + t * 0.35 + layer * 2.0);
    float d = edge - uv.y; // > 0 above the edge
    float glow = d > 0.0 ? exp(-d * (5.0 + 2.0 * layer)) : exp(d * 60.0);
    // Vertical rays drifting along the curtain.
    float rays = 0.55 + 0.45 * vnoise1(x * 28.0 + t * 0.6 + layer * 31.0);
    rays *= 0.75 + 0.25 * vnoise1(x * 7.0 - t * 0.25);
    float h = saturate(d * 3.5); // 0 at the edge, 1 high above it
    float3 c = lerp(color_low.rgb, color_high.rgb, h);
    return c * (glow * rays * (1.0 - 0.25 * layer));
}

// A twinkling star in the star cell `cell` (0 in most cells).
float star_at(float2 cell)
{
    float star = step(0.9965, hash12(cell));
    return star * (0.6 + 0.4 * sin(time * (1.0 + 3.0 * hash12(cell + 7.0)) + hash12(cell + 3.0) * 6.2831853));
}

float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    float t = time * speed;
    // Canvas coordinates: the whole desktop with span = "desktop" (seamless across monitors),
    // otherwise this monitor (then c == uv).
    float2 c = canvas_uv(uv);
    float x = c.x * canvas_size.x / max(canvas_size.y, 1.0);
    // One render pixel in canvas pixels (more than one with render_scale or max_render_height).
    float texel = canvas_rect.w / max(resolution.y, 1.0);

    // Night sky, slightly lighter towards the horizon.
    float3 col = lerp(float3(0.005, 0.010, 0.035), float3(0.020, 0.060, 0.100), c.y);

    // Sparse twinkling stars in cells of 3 canvas pixels: one grid for every monitor of the
    // desktop canvas, whatever its internal resolution (without the canvas, 3 render pixels).
    // A render pixel larger than a cell (a very low render_scale) shows a star of the cells
    // starting in it, so none is skipped and the density stays the same.
    float2 texel2 = canvas_rect.zw / max(resolution, 1.0);
    float star = 0.0;
    [branch] if (max(texel2.x, texel2.y) <= 3.0)
    {
        star = star_at(floor(canvas_pos(uv) / 3.0));
    }
    else
    {
        // The cells starting in this render pixel: the one with the largest hash is its star,
        // if it has one (stars are rare), and only that one is drawn.
        float2 first = ceil((canvas_pos(uv) - 0.5 * texel2) / 3.0);
        float2 end = ceil((canvas_pos(uv) + 0.5 * texel2) / 3.0);
        float2 best = first;
        float top = -1.0;
        [branch] if (max(texel2.x, texel2.y) <= 6.0)
        {
            // Up to 6 canvas pixels (a 4K monitor in software rendering): at most 2 x 2 cells.
            [unroll] for (int j = 0; j < 2; j++)
            {
                [unroll] for (int i = 0; i < 2; i++)
                {
                    float2 cell = first + float2(i, j);
                    float h = all(cell < end) ? hash12(cell) : -1.0;
                    best = h > top ? cell : best;
                    top = max(top, h);
                }
            }
        }
        else
        {
            end = min(end, first + 4.0);
            [loop] for (float cy = first.y; cy < end.y; cy += 1.0)
            {
                [loop] for (float cx = first.x; cx < end.x; cx += 1.0)
                {
                    float h = hash12(float2(cx, cy));
                    best = h > top ? float2(cx, cy) : best;
                    top = max(top, h);
                }
            }
        }
        // Most render pixels have no star: the rest of it only where one is.
        [branch] if (top >= 0.9965)
        {
            star = star_at(best);
        }
    }
    col += star * (1.0 - c.y) * 0.8;

    float3 aurora = float3(0.0, 0.0, 0.0);
    [unroll] for (int i = 0; i < 3; i++)
    {
        aurora += curtain(c, x, t, (float)i);
    }
    col += aurora * intensity;

    // Mountain ridge with a faint reflection of the aurora (edge smoothed over 1.5 pixels).
    float px = 1.5 * texel / max(canvas_size.y, 1.0);
    float ridge = 0.86 + 0.07 * (fbm1(x * 2.2 + 3.0) - 0.5) + 0.02 * vnoise1(x * 12.0);
    float m = smoothstep(ridge - px, ridge + px, c.y);
    col = lerp(col, float3(0.004, 0.008, 0.016) + aurora * 0.03, m);

    // Soft tone mapping and dithering against banding in the dark gradients.
    col = 1.0 - exp(-col * 1.4);
    col += (hash12(pos.xy + frac(time) * 61.0) - 0.5) / 255.0;
    return float4(col, 1.0);
}
