// O vidro na placa de vídeo: refração pela borda curva (lei de Snell), dispersão
// de cor, brilho especular e sombra. O tom é sempre escuro, sob texto branco.
cbuffer Look : register(b0) {
    float2 center; float2 size;
    float radius; float s; float sigma; float opacity;
    float2 back_at; float2 back_size;
    float2 texture_size; float2 bubble;
    float bubble_radius; float fuse; float border; float unused;
};
Texture2D back : register(t0);
// O mesmo fundo sem desfoque, só no desenho do vidro.
Texture2D sharp : register(t1);
SamplerState smooth : register(s0);

static const float3 LUMA = float3(0.21, 0.72, 0.07);
// Luz máxima sob o texto (dá uns 3:1 às cores de destaque e 9:1 ao branco) e na
// beira, onde não há texto.
static const float CALM = 0.055, VIVID = 0.10;

float4 whole(uint id : SV_VertexID) : SV_Position {
    return float4(id == 1 ? 3 : -1, id == 2 ? -3 : 1, 0, 1);
}

// A imagem ocupa só o canto da textura: `at` não pode sair dela.
float4 fetch(float2 at) {
    return back.SampleLevel(smooth, clamp(at, 0.5, back_size - 0.5) / texture_size, 0);
}

// Desfoque gaussiano, um eixo por vez.
float4 blur(float2 at, float2 axis) {
    float4 sum = fetch(at);
    float total = 1;
    if (sigma > 0.05) {
        int reach = (int)ceil(sigma * 2.6);
        [loop] for (int i = 1; i <= reach; i++) {
            float w = exp(-0.5 * i * i / (sigma * sigma));
            sum += w * fetch(at + axis * i);
            sum += w * fetch(at - axis * i);
            total += 2 * w;
        }
    }
    return sum / total;
}
float4 blur_x(float4 at : SV_Position) : SV_Target { return blur(at.xy, float2(1, 0)); }
float4 blur_y(float4 at : SV_Position) : SV_Target { return blur(at.xy, float2(0, 1)); }

// Distância até a borda (negativa dentro) e a direção para fora. Canto contínuo:
// num arco simples a curva começa de repente. Na pílula, volta a ser um círculo.
float3 edge(float2 at) {
    float2 d = at - center, q = abs(d) - size / 2 + radius;
    float2 side = float2(d.x < 0 ? -1 : 1, d.y < 0 ? -1 : 1);
    if (q.x > 0 && q.y > 0) {
        float p = 2 + clamp((1 - 2 * radius / size.y) * 1.2, 0, 0.6);
        float big = max(q.x, q.y);
        float2 u = q / big, a = pow(u, p - 1);
        float n = pow(dot(a, u), 1 / p), slope = length(a);
        return float3((n * big - radius) * pow(n, p - 1) / slope, a / slope * side);
    }
    return q.x > q.y ? float3(q.x - radius, side.x, 0) : float3(q.y - radius, 0, side.y);
}

struct Edge {
    float d;
    float2 n;
    float radius;
};

// Pílula e bolinha num vidro só: a até `fuse` uma da outra, a borda das duas se
// junta numa ponte, como gotas.
Edge body(float2 at) {
    float3 pill = edge(at);
    Edge e = { pill.x, pill.yz, radius };
    if (bubble_radius <= 0) return e;
    float2 from = at - bubble;
    float away = max(length(from), 1e-3), round = away - bubble_radius;
    float near = fuse > 0 ? max(fuse - abs(pill.x - round), 0) / fuse : 0;
    // Quanto do ponto é da bolinha: metade onde as duas estão à mesma distância.
    float part = round < pill.x ? 1 - near / 2 : near / 2;
    float2 n = lerp(pill.yz, from / away, part);
    e.d = min(pill.x, round) - near * near * fuse / 4;
    e.n = n / max(length(n), 1e-3);
    e.radius = lerp(radius, bubble_radius, part);
    return e;
}

// Desvio da luz a `t` (0 na borda, 1 onde o vidro fica plano), num perfil
// "squircle" convexo.
float bend(float t) {
    if (t >= 1) return 0;
    float u = 1 - max(t, 0.004);
    float height = pow(1 - u * u * u * u, 0.25);
    float slope = u * u * u / (height * height * height);
    float enter = atan(slope), inside = asin(sin(enter) / 1.5);
    return tan(enter - inside) * (0.35 + 0.65 * height) / 0.62;
}

// `clear`: quanto do fundo aparece sem desfoque. Na beira ele é nítido, e é o que
// mostra a lente entortando; no meio, desfocado, não disputa com o texto.
float3 behind(float2 at, float clear) {
    float2 to = clamp(at - back_at, 0.5, back_size - 0.5) / texture_size;
    float3 soft = back.SampleLevel(smooth, to, 0).rgb;
    return clear > 0 ? lerp(soft, sharp.SampleLevel(smooth, to, 0).rgb, clear) : soft;
}

float4 glass(float4 pos : SV_Position) : SV_Target {
    float2 at = pos.xy;
    Edge e = body(at);
    float d = e.d;
    float2 n = e.n;

    // Sombra larga e fraca.
    float far = saturate(1 - max(body(at - float2(0, 4 * s)).d, 0) / (18 * s));
    float shadow = 0.20 * far * far * far;
    // Pontilhado: sem ele os degradês suaves formam faixas em 8 bits.
    float grain = (frac(52.9829189 * frac(dot(at, float2(0.06711056, 0.00583715)))) - 0.5) / 255;
    if (d >= 0.5) return float4(0, 0, 0, max(shadow + grain * (shadow > 0.004), 0) * opacity);

    float inside = saturate(0.5 - d), depth = max(-d, 0);
    float bezel = min(e.radius * 0.95, 36 * s), t = depth / bezel;
    // A luz quebra para dentro: na beira aparece, comprimido, o que está mais ao
    // centro. Cada cor quebra um pouco diferente; várias amostras entre elas dão
    // um arco-íris contínuo e alisam o que foi comprimido.
    float push = bend(t) * bezel * 1.6;
    float calm = smoothstep(0, 9 * s, depth), clear = 0.8 * (1 - calm);
    float3 c;
    if (push < 0.02) {
        c = behind(at, clear);
    } else {
        float3 sum = 0, total = 0;
        [unroll] for (int i = 0; i < 9; i++) {
            float k = i / 4.0 - 1;
            float3 w = saturate(1 - abs(k - float3(-0.7, 0, 0.7)) / 0.6);
            sum += w * behind(at - n * push * (1 + 0.09 * k), clear);
            total += w;
        }
        c = sum / total;
    }
    // Cores mais vivas e escurecidas; a luz tem teto, e a cor fica. Em luz linear:
    // nos valores da tela, vermelho e roxo passavam do teto.
    c = pow(saturate(lerp(dot(c, LUMA).xxx, c, 1.2) * 0.70), 2.2);
    float most = lerp(VIVID, CALM, calm);
    c = pow(c / pow(1 + pow(dot(c, LUMA) / most, 4), 0.25), 1 / 2.2);
    // Luz vinda de cima à esquerda; sai pelo canto oposto.
    float face = abs(dot(n, float2(-0.55, -0.835)));
    float curve = saturate(1 - t);
    float inner = curve * curve * curve * (0.05 + 0.14 * face * face);
    float rim = saturate(1 - depth / (1.9 * s)) * (0.16 + 0.70 * face * face * face);
    // Com a borda ligada, o fio de luz dá a volta toda.
    rim = max(rim, border * saturate(1 - depth / (1.9 * s)));
    float under = saturate(1 - t * 1.6);
    c *= 1 - under * under * max(n.y, 0) * 0.12;
    c = lerp(c, 1, saturate(inner + rim));
    return float4(saturate(c + grain) * inside, inside + (1 - inside) * shadow) * opacity;
}
