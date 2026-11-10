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

// The star in the star cell `cell` (0 in most cells).
float star_at(float2 cell)
{
    return step(0.997, hash12(cell)) * (0.5 + 0.5 * hash12(cell + 5.0));
}

float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    // The clouds swirl in place: each noise layer moves on a closed path around its rest position
    // (two sines with periods of 27 to 40 s at speed 1) instead of drifting through the noise.
    // Drifting brought ever new structures onto the screen, and the brightness of the whole
    // picture changed with them, by a factor of three to five within minutes (more with large
    // clouds). In place, the screen keeps about as much glow and dust. With larger clouds than at
    // scale 1.5 the paths shrink with them: the clouds move as far across the screen as at 1.5,
    // and the few structures in view do not make the brightness swing more. The periods are whole
    // fractions of the 4 h wrap of `time`: at speed 1 (and multiples of 0.25) the animation
    // continues seamlessly across the wrap.
    float t = time * speed;
    const float cycle = 6.2831853 / 14400.0;
    float r = 0.25 * min(scale, 1.5) / 1.5;
    float2 o1 = r * sin(t * cycle * float2(466.0, 398.0));
    float2 o2 = r * sin(t * cycle * float2(514.0, 422.0));
    float2 o3 = 0.7 * r * sin(t * cycle * float2(358.0, 526.0));
    // Canvas coordinates (the whole desktop with span = "desktop", otherwise this monitor).
    float ratio = canvas_size.x / max(canvas_size.y, 1.0);
    float2 p = (canvas_uv(uv) - 0.5) * float2(ratio, 1.0) * scale;

    float2 q = float2(fbm3(p + o1), fbm3(p + float2(5.2, 1.3) - o2));
    float f = fbm4(p + 3.0 * q + float2(1.7, 9.2) + o3);

    float3 col = lerp(float3(0.01, 0.005, 0.02), color_a.rgb, saturate(f * 1.6));
    col = lerp(col, color_c.rgb, saturate(q.y * q.y * 1.4) * 0.6);
    col = lerp(col, color_b.rgb, saturate(pow(max(f, 0.0), 3.0) * 2.2));
    col *= 0.25 + 1.1 * f * f;

    // Stars in cells of 3 canvas pixels: one grid for every monitor of the desktop canvas,
    // whatever its internal resolution (without the canvas, 3 render pixels). A render pixel
    // larger than a cell (a very low render_scale) shows a star of the cells starting in it,
    // so none is skipped and the density stays the same.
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
        [branch] if (top >= 0.997)
        {
            star = star_at(best);
        }
    }
    col += star * (1.0 - saturate(f * 1.5));

    col = 1.0 - exp(-col * 1.3);
    col += (hash12(pos.xy + frac(time) * 61.0) - 0.5) / 255.0;
    return float4(col, 1.0);
}
