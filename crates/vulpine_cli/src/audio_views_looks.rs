//! Library-shaped HDR GT7 tonemap and route-map look descriptors & math (no gateway types).
//!
//! The tonemap's two-pass blend (per channel and through ICtCp) and its blend and fade constants are adapted from
//! Polyphony Digital's sample,
//! <https://blog.selfshadow.com/publications/s2025-shading-course/pdi/supplemental/gt7_tone_mapping.cpp>
//! (Copyright (c) 2025 Polyphony Digital Inc., MIT), and changed: the curve, its knee and the chroma fade are our own.

use serde::{Deserialize, Serialize};

use super::{f64_to_u8_clamped, require_finite, require_finite_min, AudioViewError};

pub const WHITE_NITS: f64 = 203.0;
pub const PQ_PEAK_NITS: f64 = 10_000.0;
const PQ_M1: f64 = 2610.0 / 16384.0;
const PQ_M2: f64 = 2523.0 / 4096.0 * 128.0;
const PQ_C1: f64 = 3424.0 / 4096.0;
const PQ_C2: f64 = 2413.0 / 4096.0 * 32.0;
const PQ_C3: f64 = 2392.0 / 4096.0 * 32.0;

type Mat3 = [[f64; 3]; 3];

const REC709_TO_REC2020: Mat3 = [
    [0.627_404_0, 0.329_282_0, 0.043_313_6],
    [0.069_097_0, 0.919_540_0, 0.011_361_2],
    [0.016_391_6, 0.088_013_2, 0.895_595_0],
];

const REC2020_TO_LMS: Mat3 = [
    [1688.0 / 4096.0, 2146.0 / 4096.0, 262.0 / 4096.0],
    [683.0 / 4096.0, 2951.0 / 4096.0, 462.0 / 4096.0],
    [99.0 / 4096.0, 309.0 / 4096.0, 3688.0 / 4096.0],
];

const LMS_TO_ICTCP: Mat3 = [
    [0.5, 0.5, 0.0],
    [6610.0 / 4096.0, -13613.0 / 4096.0, 7003.0 / 4096.0],
    [17933.0 / 4096.0, -17390.0 / 4096.0, -543.0 / 4096.0],
];

const fn invert_3x3(m: Mat3) -> Mat3 {
    let [a, b, c] = m[0];
    let [d, e, f] = m[1];
    let [g, h, i] = m[2];
    let c00 = e * i - f * h;
    let c01 = -(d * i - f * g);
    let c02 = d * h - e * g;
    let c10 = -(b * i - c * h);
    let c11 = a * i - c * g;
    let c12 = -(a * h - b * g);
    let c20 = b * f - c * e;
    let c21 = -(a * f - c * d);
    let c22 = a * e - b * d;
    let inv_det = 1.0 / (a * c00 + b * c01 + c * c02);
    [
        [c00 * inv_det, c10 * inv_det, c20 * inv_det],
        [c01 * inv_det, c11 * inv_det, c21 * inv_det],
        [c02 * inv_det, c12 * inv_det, c22 * inv_det],
    ]
}

const REC2020_TO_REC709: Mat3 = invert_3x3(REC709_TO_REC2020);
const LMS_TO_REC2020: Mat3 = invert_3x3(REC2020_TO_LMS);
const ICTCP_TO_LMS: Mat3 = invert_3x3(LMS_TO_ICTCP);

fn mul_mat3(m: &Mat3, v: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

pub fn pq_encode(nits: f64) -> Result<f64, AudioViewError> {
    let val = require_finite("nits", nits)?;
    let y = (val / PQ_PEAK_NITS).clamp(0.0, 1.0).powf(PQ_M1);
    Ok(((PQ_C1 + PQ_C2 * y) / (1.0 + PQ_C3 * y)).powf(PQ_M2))
}

pub fn pq_decode(signal: f64) -> Result<f64, AudioViewError> {
    let p = require_finite("signal", signal)?
        .clamp(0.0, 1.0)
        .powf(1.0 / PQ_M2);
    let denom = (PQ_C2 - PQ_C3 * p).max(1e-9);
    let y = (p - PQ_C1).max(0.0) / denom;
    Ok(y.powf(1.0 / PQ_M1) * PQ_PEAK_NITS)
}

fn require_finite_vec3(name: &str, v: [f64; 3]) -> Result<[f64; 3], AudioViewError> {
    Ok([
        require_finite(name, v[0])?,
        require_finite(name, v[1])?,
        require_finite(name, v[2])?,
    ])
}

pub fn linear_rec709_to_rec2020(rgb: [f64; 3]) -> Result<[f64; 3], AudioViewError> {
    let v = [
        require_finite("r", rgb[0])?,
        require_finite("g", rgb[1])?,
        require_finite("b", rgb[2])?,
    ];
    require_finite_vec3("rec2020", mul_mat3(&REC709_TO_REC2020, v))
}

pub fn linear_rec2020_to_rec709(rgb: [f64; 3]) -> Result<[f64; 3], AudioViewError> {
    let v = [
        require_finite("r", rgb[0])?,
        require_finite("g", rgb[1])?,
        require_finite("b", rgb[2])?,
    ];
    require_finite_vec3("rec709", mul_mat3(&REC2020_TO_REC709, v))
}

pub fn linear_rec2020_to_ictcp(rgb: [f64; 3], white_nits: f64) -> Result<[f64; 3], AudioViewError> {
    let wn = require_finite_min("white_nits", white_nits, 0.0, true)?;
    let v = [
        require_finite("r", rgb[0])?.max(0.0),
        require_finite("g", rgb[1])?.max(0.0),
        require_finite("b", rgb[2])?.max(0.0),
    ];
    let lms = require_finite_vec3("lms", mul_mat3(&REC2020_TO_LMS, v))?;
    let lms_pq = [
        pq_encode(lms[0].max(0.0) * wn)?,
        pq_encode(lms[1].max(0.0) * wn)?,
        pq_encode(lms[2].max(0.0) * wn)?,
    ];
    require_finite_vec3("ictcp", mul_mat3(&LMS_TO_ICTCP, lms_pq))
}

pub fn ictcp_to_linear_rec2020(
    ictcp: [f64; 3],
    white_nits: f64,
) -> Result<[f64; 3], AudioViewError> {
    let wn = require_finite_min("white_nits", white_nits, 0.0, true)?;
    let v = [
        require_finite("i", ictcp[0])?,
        require_finite("ct", ictcp[1])?,
        require_finite("cp", ictcp[2])?,
    ];
    let lms_pq = require_finite_vec3("lms_pq", mul_mat3(&ICTCP_TO_LMS, v))?;
    let lms = require_finite_vec3(
        "lms",
        [
            pq_decode(lms_pq[0])? / wn,
            pq_decode(lms_pq[1])? / wn,
            pq_decode(lms_pq[2])? / wn,
        ],
    )?;
    require_finite_vec3("rec2020", mul_mat3(&LMS_TO_REC2020, lms))
}

fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn gt7_pq_rolloff(signal_pq: f64, target_pq: f64, knee_ratio: f64) -> f64 {
    if signal_pq <= 0.0 {
        return 0.0;
    }
    let knee = knee_ratio * target_pq;
    if signal_pq <= knee {
        return signal_pq;
    }
    let span = (target_pq - knee).max(1e-6);
    let u = (signal_pq - knee) / span;
    (knee + span * (u / (1.0 + u))).min(target_pq)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Gt7TonemapParams {
    pub target_peak: f64,
    pub blend_ratio: f64,
    pub fade_start: f64,
    pub fade_end: f64,
    pub white_nits: f64,
    pub knee_ratio: f64,
}

impl Default for Gt7TonemapParams {
    fn default() -> Self {
        Self {
            target_peak: 1.0,
            blend_ratio: 0.6,
            fade_start: 0.98,
            fade_end: 1.16,
            white_nits: WHITE_NITS,
            knee_ratio: 0.72,
        }
    }
}

pub fn tonemap_gt7_rgb(
    rgb: [f64; 3],
    params: &Gt7TonemapParams,
) -> Result<[f64; 3], AudioViewError> {
    let peak = require_finite_min("target_peak", params.target_peak, 0.0, true)?;
    let blend = require_finite_min("blend_ratio", params.blend_ratio, 0.0, false)?;
    if blend > 1.0 {
        return Err(AudioViewError::invalid(format!(
            "blend_ratio must be in [0.0, 1.0], got {blend}"
        )));
    }
    let f0 = require_finite_min("fade_start", params.fade_start, 0.0, false)?;
    let f1 = require_finite_min("fade_end", params.fade_end, f0, true)?;
    let wn = require_finite_min("white_nits", params.white_nits, 0.0, true)?;
    let knee_ratio = require_finite_min("knee_ratio", params.knee_ratio, 0.0, true)?;
    if knee_ratio >= 1.0 {
        return Err(AudioViewError::invalid(format!(
            "knee_ratio must be in (0.0, 1.0), got {knee_ratio}"
        )));
    }

    let clamped_in = [
        require_finite("r", rgb[0])?.max(0.0),
        require_finite("g", rgb[1])?.max(0.0),
        require_finite("b", rgb[2])?.max(0.0),
    ];
    let target_pq = pq_encode(peak * wn)?;

    let per_channel = [
        (pq_decode(gt7_pq_rolloff(
            pq_encode(clamped_in[0] * wn)?,
            target_pq,
            knee_ratio,
        ))? / wn)
            .min(peak),
        (pq_decode(gt7_pq_rolloff(
            pq_encode(clamped_in[1] * wn)?,
            target_pq,
            knee_ratio,
        ))? / wn)
            .min(peak),
        (pq_decode(gt7_pq_rolloff(
            pq_encode(clamped_in[2] * wn)?,
            target_pq,
            knee_ratio,
        ))? / wn)
            .min(peak),
    ];

    let rec2020 = linear_rec709_to_rec2020(clamped_in)?;
    let [i_val, ct_val, cp_val] = linear_rec2020_to_ictcp(rec2020, wn)?;
    let i_mapped = gt7_pq_rolloff(i_val, target_pq, knee_ratio);
    let fade = 1.0 - 0.65 * smoothstep(f0, f1, i_val / target_pq.max(1e-6));
    let rec2020_mapped = ictcp_to_linear_rec2020([i_mapped, ct_val * fade, cp_val * fade], wn)?;
    let rgb_ictcp = linear_rec2020_to_rec709(rec2020_mapped)?;

    Ok([
        (blend * per_channel[0] + (1.0 - blend) * rgb_ictcp[0]).clamp(0.0, peak),
        (blend * per_channel[1] + (1.0 - blend) * rgb_ictcp[1]).clamp(0.0, peak),
        (blend * per_channel[2] + (1.0 - blend) * rgb_ictcp[2]).clamp(0.0, peak),
    ])
}

pub fn encode_srgb(linear: f64) -> Result<f64, AudioViewError> {
    let val = require_finite("linear", linear)?;
    let mag = val.abs();
    let enc = if mag <= 0.003_130_8 {
        mag * 12.92
    } else {
        1.055 * mag.powf(1.0 / 2.4) - 0.055
    };
    Ok(enc.copysign(val))
}

pub fn tonemap_gt7_srgb8(rgb: [f64; 3], target_peak: f64) -> Result<[u8; 3], AudioViewError> {
    let params = Gt7TonemapParams {
        target_peak,
        ..Gt7TonemapParams::default()
    };
    let mapped = tonemap_gt7_rgb(rgb, &params)?;
    let denom = target_peak.max(1e-6);
    Ok([
        f64_to_u8_clamped(encode_srgb(mapped[0] / denom)? * 255.0),
        f64_to_u8_clamped(encode_srgb(mapped[1] / denom)? * 255.0),
        f64_to_u8_clamped(encode_srgb(mapped[2] / denom)? * 255.0),
    ])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RollOffKind {
    Gt7,
    Reinhard,
    Clamp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HdrTonemapLookDescriptor {
    pub id: String,
    pub name: String,
    pub rolloff_kind: RollOffKind,
    pub wgsl_pass_code: u32,
    pub color_space: String,
    pub transfer: String,
    pub params: Gt7TonemapParams,
}

impl HdrTonemapLookDescriptor {
    pub fn gt7_default() -> Self {
        Self {
            id: "hdr-gt7-tonemap".to_owned(),
            name: "GT7 ICtCp HDR Tonemap".to_owned(),
            rolloff_kind: RollOffKind::Gt7,
            wgsl_pass_code: 3,
            color_space: "rec2020-ictcp".to_owned(),
            transfer: "smpte-st2084-pq".to_owned(),
            params: Gt7TonemapParams::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RoutePoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RouteEdge {
    pub id: String,
    pub source_id: String,
    pub target_id: String,
    pub from: RoutePoint,
    pub to: RoutePoint,
    pub weight: f64,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RouteMapLookDescriptor {
    pub id: String,
    pub name: String,
    pub curvature: f64,
    pub flight_speed: f64,
    pub dim_opacity: f64,
    pub active_opacity: f64,
    pub curve_samples: usize,
    pub hover_dim_enabled: bool,
}

impl Default for RouteMapLookDescriptor {
    fn default() -> Self {
        Self {
            id: "route-map".to_owned(),
            name: "Route Map Wire & Flight".to_owned(),
            curvature: 0.35,
            flight_speed: 1.0,
            dim_opacity: 0.22,
            active_opacity: 1.0,
            curve_samples: 16,
            hover_dim_enabled: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RouteWireGeometry {
    pub edge_id: String,
    pub control_points: [RoutePoint; 4],
    pub sampled_points: Vec<RoutePoint>,
    pub flight_point: RoutePoint,
    pub opacity: f64,
    pub highlighted: bool,
}

fn eval_cubic_bezier(p: &[RoutePoint; 4], t: f64) -> RoutePoint {
    let u = 1.0 - t;
    let u2 = u * u;
    let t2 = t * t;
    let w0 = u2 * u;
    let w1 = 3.0 * u2 * t;
    let w2 = 3.0 * u * t2;
    let w3 = t2 * t;
    RoutePoint {
        x: w0 * p[0].x + w1 * p[1].x + w2 * p[2].x + w3 * p[3].x,
        y: w0 * p[0].y + w1 * p[1].y + w2 * p[2].y + w3 * p[3].y,
    }
}

pub fn compute_route_map_wires(
    edges: &[RouteEdge],
    look: &RouteMapLookDescriptor,
    hovered_node_id: Option<&str>,
    phase_01: f64,
) -> Result<Vec<RouteWireGeometry>, AudioViewError> {
    let curvature = require_finite_min("curvature", look.curvature, 0.0, false)?;
    let flight_speed = require_finite_min("flight_speed", look.flight_speed, 0.0, false)?;
    let dim_opacity = require_finite_min("dim_opacity", look.dim_opacity, 0.0, false)?;
    let active_opacity = require_finite_min("active_opacity", look.active_opacity, 0.0, false)?;
    if dim_opacity > 1.0 || active_opacity > 1.0 {
        return Err(AudioViewError::invalid(
            "dim_opacity and active_opacity must be in [0.0, 1.0]",
        ));
    }
    if look.curve_samples < 2 {
        return Err(AudioViewError::invalid("curve_samples must be >= 2"));
    }
    let phase = require_finite("phase_01", phase_01)?;
    let flight_t = require_finite("phase_01 * flight_speed", phase * flight_speed)?.rem_euclid(1.0);

    let mut out = Vec::with_capacity(edges.len());
    for edge in edges {
        require_finite("from.x", edge.from.x)?;
        require_finite("from.y", edge.from.y)?;
        require_finite("to.x", edge.to.x)?;
        require_finite("to.y", edge.to.y)?;
        require_finite_min("weight", edge.weight, 0.0, false)?;

        let dx = require_finite("edge.dx", edge.to.x - edge.from.x)?;
        let dy = require_finite("edge.dy", edge.to.y - edge.from.y)?;
        let span = require_finite("edge.span", dx.hypot(dy).max(1.0))?;
        let handle = require_finite("edge.handle", span * curvature)?;
        let control_points = [
            edge.from,
            RoutePoint {
                x: require_finite("cp1.x", edge.from.x + handle * dx.signum().max(0.25))?,
                y: require_finite("cp1.y", edge.from.y + dy * 0.15)?,
            },
            RoutePoint {
                x: require_finite("cp2.x", edge.to.x - handle * dx.signum().max(0.25))?,
                y: require_finite("cp2.y", edge.to.y - dy * 0.15)?,
            },
            edge.to,
        ];

        let mut sampled_points = Vec::with_capacity(look.curve_samples);
        let denom = look.curve_samples - 1;
        for step in 0..look.curve_samples {
            #[expect(
                clippy::cast_precision_loss,
                reason = "curve sample count is a small UI polyline count"
            )]
            let t = (step as f64) / (denom as f64);
            let pt = eval_cubic_bezier(&control_points, t);
            require_finite("sampled.x", pt.x)?;
            require_finite("sampled.y", pt.y)?;
            sampled_points.push(pt);
        }
        let flight_point = eval_cubic_bezier(&control_points, flight_t);
        require_finite("flight.x", flight_point.x)?;
        require_finite("flight.y", flight_point.y)?;

        let connected_to_hover =
            hovered_node_id.is_some_and(|node| edge.source_id == node || edge.target_id == node);
        let highlighted = match hovered_node_id {
            Some(_) => connected_to_hover,
            None => edge.active,
        };
        let opacity = if hovered_node_id.is_some() && look.hover_dim_enabled {
            if connected_to_hover {
                active_opacity
            } else {
                dim_opacity
            }
        } else if edge.active {
            active_opacity
        } else {
            (dim_opacity + active_opacity) * 0.5
        };

        out.push(RouteWireGeometry {
            edge_id: edge.id.clone(),
            control_points,
            sampled_points,
            flight_point,
            opacity,
            highlighted,
        });
    }
    Ok(out)
}
