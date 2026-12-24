//! Os cacos da Terra do carregamento, quando o meteoro bate. O disco é cortado em fatias a
//! partir do ponto da batida, e cada fatia em duas: a parte de dentro e a da borda.

/// Onde o meteoro bate, em % da Terra.
pub const IMPACT: (f32, f32) = (60.0, 38.0);

/// Ângulo de cada corte. Irregular de propósito, pra parecer quebrado.
const CUTS: [f32; 8] = [8.0, 49.0, 101.0, 138.0, 187.0, 226.0, 279.0, 322.0];

/// Onde cada fatia se parte, do centro da batida até a borda.
const BREAKS: [f32; 8] = [0.46, 0.6, 0.5, 0.64, 0.52, 0.6, 0.45, 0.55];

pub struct Shard {
    /// Recorte, em % da Terra.
    pub points: Vec<(f32, f32)>,
    /// Pra onde voa, em tamanhos da Terra.
    pub to: (f32, f32),
    /// Quanto tomba no caminho, em graus.
    pub spin: f32,
}

/// Da batida, nesse ângulo, até a borda do disco.
fn edge(degrees: f32) -> (f32, f32) {
    let (dy, dx) = degrees.to_radians().sin_cos();
    let (ox, oy) = (IMPACT.0 - 50.0, IMPACT.1 - 50.0);
    let b = ox * dx + oy * dy;
    let reach = -b + (b * b - (ox * ox + oy * oy - 2500.0)).sqrt();
    (IMPACT.0 + dx * reach, IMPACT.1 + dy * reach)
}

fn between(p: (f32, f32), part: f32) -> (f32, f32) {
    (
        IMPACT.0 + (p.0 - IMPACT.0) * part,
        IMPACT.1 + (p.1 - IMPACT.1) * part,
    )
}

fn shard(points: Vec<(f32, f32)>, push: f32, spin: f32) -> Shard {
    let count = points.len() as f32;
    let x = points.iter().map(|p| p.0).sum::<f32>() / count - IMPACT.0;
    let y = points.iter().map(|p| p.1).sum::<f32>() / count - IMPACT.1;
    let far = x.hypot(y).max(0.001);
    Shard {
        points,
        to: (x / far * push, y / far * push),
        spin,
    }
}

pub fn all() -> Vec<Shard> {
    let mut found = Vec::with_capacity(CUTS.len() * 2);
    for (i, from) in CUTS.into_iter().enumerate() {
        let next = (i + 1) % CUTS.len();
        let to = CUTS[next] + if next == 0 { 360.0 } else { 0.0 };
        let start = between(edge(from), BREAKS[i]);
        let end = between(edge(to), BREAKS[next]);
        // A borda é curva: alguns pontos no meio, e o disco redondo apara a sobra.
        let rim = (0..=4).map(|t| edge(from + (to - from) * t as f32 / 4.0));
        let turn = if i % 2 == 1 { 1.0 } else { -1.0 };
        let n = i as f32;
        found.push(shard(
            vec![IMPACT, start, end],
            0.55 + (i % 3) as f32 * 0.12,
            turn * (150.0 + n * 22.0),
        ));
        let outer = std::iter::once(start).chain(rim).chain([end]).collect();
        let push = 0.85 + (i % 4) as f32 * 0.13;
        found.push(shard(outer, push, -turn * (90.0 + n * 17.0)));
    }
    found
}
