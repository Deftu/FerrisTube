Texture2D<float> luma : register(t0);
Texture2D<float2> chroma : register(t1);
SamplerState smooth_sampler : register(s0);

// As many as the picture has pixels for, two apart, and at most 8 by 8.
uint2 taps(float2 pixels) {
    return clamp((uint2)ceil(pixels / 2.0), 1, 8);
}

float3 average(float2 from, float2 size, float2 picture) {
    uint2 count = taps(size * picture);
    float2 step = size / count;
    float brightness = 0;
    for (uint y = 0; y < count.y; y++)
        for (uint x = 0; x < count.x; x++)
            brightness += luma.SampleLevel(smooth_sampler, from + (float2(x, y) + 0.5) * step, 0);
    uint2 half_count = (count + 1) / 2;
    float2 half_step = size / half_count;
    // Each sample of chroma belongs to the left one of its two columns.
    float2 tint_from = from + float2(0.5 / picture.x, 0);
    float2 tint = 0;
    for (uint v = 0; v < half_count.y; v++)
        for (uint u = 0; u < half_count.x; u++)
            tint += chroma.SampleLevel(smooth_sampler, tint_from + (float2(u, v) + 0.5) * half_step, 0);
    return float3(brightness / (count.x * count.y), tint / (half_count.x * half_count.y));
}

static const uint CELLS = 1024;
static const uint CHANGED = 1;
static const uint AGAIN = 2;

struct Area {
    float4 place;
    uint2 cells;
    // Of 255. One cell that differs by this much is enough.
    float threshold;
    // In milliseconds.
    uint pause;
    uint again;
    uint has_again;
    uint2 pad;
};

cbuffer CompareParams : register(b0) {
    float2 compare_picture;
    uint now;
    uint is_first;
    Area areas[16];
};

// What each area looked like when it was last cut out.
RWStructuredBuffer<uint> known : register(u0);
RWStructuredBuffer<uint> answers : register(u1);
// For each area: when it may be cut out next, when it's due once more, and whether it is.
RWStructuredBuffer<uint3> times : register(u2);

groupshared uint is_over;
groupshared uint verdict;

uint pack(float3 color) {
    uint3 whole = (uint3)round(saturate(color) * float3(4095, 1023, 1023));
    return whole.x | (whole.y << 12) | (whole.z << 22);
}

float3 unpack(uint packed) {
    return float3(packed & 4095, (packed >> 12) & 1023, packed >> 22) / float3(4095, 1023, 1023);
}

// Milliseconds start again at 0 after 49 days, which some streams go on for.
bool has_come(uint time) {
    return (int)(now - time) >= 0;
}

// One group for each area, and one thread for each of its cells.
[numthreads(32, 32, 1)]
void compare(uint index : SV_GroupIndex, uint3 group : SV_GroupID) {
    if (index == 0) {
        is_over = 0;
        verdict = 0;
    }
    GroupMemoryBarrierWithGroupSync();
    Area area = areas[group.x];
    uint place = group.x * CELLS + index;
    bool is_used = index < area.cells.x * area.cells.y;
    float3 color = 0;
    if (is_used) {
        float2 size = area.place.zw / area.cells;
        uint2 cell = uint2(index % area.cells.x, index / area.cells.x);
        color = average(area.place.xy + cell * size, size, compare_picture);
        float3 apart = abs(color - unpack(known[place])) * 255.0;
        InterlockedOr(is_over, apart.x + 0.5 * (apart.y + apart.z) >= area.threshold ? 1 : 0);
    }
    GroupMemoryBarrierWithGroupSync();
    if (index == 0) {
        uint3 time = times[group.x];
        if (is_first != 0 || (is_over != 0 && has_come(time.x))) {
            verdict = CHANGED;
            times[group.x] = uint3(now + area.pause, now + area.again, area.has_again);
        } else if (time.z != 0 && has_come(time.y)) {
            verdict = AGAIN;
            // A pause for this one too, or there would be more of them in a second than there may be.
            times[group.x] = uint3((has_come(time.x) ? now : time.x) + area.pause, 0, 0);
        }
        answers[group.x] = verdict;
    }
    GroupMemoryBarrierWithGroupSync();
    if (is_used && verdict != 0)
        known[place] = pack(color);
}

cbuffer CutParams : register(b0) {
    float4 cut_place;
    float2 cut_picture;
    uint2 cut_size;
    // From luma, both parts of chroma and 1.
    float4 red;
    float4 green;
    float4 blue;
    // In parts of four bytes.
    uint first;
    uint is_hdr;
    uint is_hlg;
    // The brightest the video gets, in nits.
    float source_peak;
    // The curve that fits it into white, in PQ. Without one, the knee is at 1.
    float source_signal;
    float target_signal;
    float knee;
    uint cut_pad;
};

RWStructuredBuffer<uint> pixels : register(u0);

static const float PQ_M1 = 0.1593017578125;
static const float PQ_M2 = 78.84375;
static const float PQ_C1 = 0.8359375;
static const float PQ_C2 = 18.8515625;
static const float PQ_C3 = 18.6875;
static const float3 BT2020_LUMA = float3(0.2627, 0.6780, 0.0593);
static const float3x3 BT2020_TO_BT709 = {
    1.660491, -0.587641, -0.072850,
    -0.124550, 1.132900, -0.008349,
    -0.018151, -0.100579, 1.118730
};
static const float WHITE = 203.0;
static const float HLG_GAMMA = 1.2;

float3 pq_to_nits(float3 signal) {
    float3 power = pow(saturate(signal), 1.0 / PQ_M2);
    return 10000.0 * pow(max(power - PQ_C1, 0.0) / (PQ_C2 - PQ_C3 * power), 1.0 / PQ_M1);
}

float nits_to_pq(float nits) {
    float power = pow(saturate(nits / 10000.0), PQ_M1);
    return pow((PQ_C1 + PQ_C2 * power) / (1.0 + PQ_C3 * power), PQ_M2);
}

float3 hlg_to_nits(float3 signal) {
    signal = saturate(signal);
    float3 dark = signal * signal / 3.0;
    float3 bright = (exp((signal - 0.55991073) / 0.17883277) + 0.28466892) / 12.0;
    float3 scene = signal <= 0.5 ? dark : bright;
    float luminance = max(dot(scene, BT2020_LUMA), 0.000001);
    return source_peak * pow(luminance, HLG_GAMMA - 1.0) * scene;
}

// The curve of ITU-R BT.2390, which follows the brightest part of a color to keep its hue.
float3 fit(float3 nits) {
    float brightest = max(nits.r, max(nits.g, nits.b));
    float signal = min(nits_to_pq(brightest) / source_signal, 1.0);
    if (signal <= knee)
        return nits;
    float t = (signal - knee) / (1.0 - knee);
    float t2 = t * t;
    float t3 = t2 * t;
    float fitted = (2.0 * t3 - 3.0 * t2 + 1.0) * knee + (t3 - 2.0 * t2 + t) * (1.0 - knee)
        + (3.0 * t2 - 2.0 * t3) * target_signal / source_signal;
    return nits * pq_to_nits(fitted * source_signal).r / brightest;
}

// What a window without HDR shows of an HDR video.
float3 ordinary(float3 signal) {
    float3 nits = is_hlg != 0 ? hlg_to_nits(signal) : pq_to_nits(signal);
    if (knee < 1.0)
        nits = fit(nits);
    float3 color = saturate(mul(BT2020_TO_BT709, nits) / WHITE);
    return color <= 0.0031308 ? color * 12.92 : 1.055 * pow(color, 1.0 / 2.4) - 0.055;
}

uint3 pixel(uint index) {
    if (index >= cut_size.x * cut_size.y)
        return 0;
    float2 step = cut_place.zw / cut_size;
    uint2 at = uint2(index % cut_size.x, index / cut_size.x);
    float4 sampled = float4(average(cut_place.xy + at * step, step, cut_picture), 1);
    float3 color = float3(dot(red, sampled), dot(green, sampled), dot(blue, sampled));
    if (is_hdr != 0)
        color = ordinary(color);
    return (uint3)round(saturate(color) * 255.0);
}

// Four pixels take three times four bytes.
[numthreads(64, 1, 1)]
void cut(uint3 id : SV_DispatchThreadID) {
    uint start = id.x * 4;
    if (start >= cut_size.x * cut_size.y)
        return;
    uint3 a = pixel(start);
    uint3 b = pixel(start + 1);
    uint3 c = pixel(start + 2);
    uint3 d = pixel(start + 3);
    uint to = first + id.x * 3;
    pixels[to] = a.r | (a.g << 8) | (a.b << 16) | (b.r << 24);
    pixels[to + 1] = b.g | (b.b << 8) | (c.r << 16) | (c.g << 24);
    pixels[to + 2] = c.b | (d.r << 8) | (d.g << 16) | (d.b << 24);
}
