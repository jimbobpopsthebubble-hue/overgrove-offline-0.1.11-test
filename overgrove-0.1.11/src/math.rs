//! Row vectors: a point times a matrix, and a child's matrix times its parent's.
pub type V3 = [f32; 3];
#[repr(C)]
#[derive(Clone, Copy)]
pub struct M4(pub [[f32; 4]; 4]);

impl std::ops::Mul for M4 {
    type Output = M4;
    fn mul(self, b: M4) -> M4 {
        let mut m = [[0.0; 4]; 4];
        for (r, row) in m.iter_mut().enumerate() {
            for (c, v) in row.iter_mut().enumerate() {
                *v = (0..4).map(|k| self.0[r][k] * b.0[k][c]).sum();
            }
        }
        M4(m)
    }
}
pub fn scale(x: f32, y: f32, z: f32) -> M4 {
    M4([[x, 0., 0., 0.], [0., y, 0., 0.], [0., 0., z, 0.], [0., 0., 0., 1.]])
}
pub fn shift(p: V3) -> M4 {
    M4([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [p[0], p[1], p[2], 1.]])
}
/// Degrees, turned about z, then x, then y.
pub fn turn(x: f32, y: f32, z: f32) -> M4 {
    let [(sx, cx), (sy, cy), (sz, cz)] = [x, y, z].map(|a| a.to_radians().sin_cos());
    M4([[cz, sz, 0., 0.], [-sz, cz, 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.]])
        * M4([[1., 0., 0., 0.], [0., cx, sx, 0.], [0., -sx, cx, 0.], [0., 0., 0., 1.]])
        * M4([[cy, 0., -sy, 0.], [0., 1., 0., 0.], [sy, 0., cy, 0.], [0., 0., 0., 1.]])
}
pub fn transpose(m: M4) -> M4 {
    let mut o = m;
    for r in 0..4 {
        for c in 0..4 {
            o.0[r][c] = m.0[c][r];
        }
    }
    o
}
pub fn perspective(half_tan: f32, aspect: f32, n: f32, f: f32) -> M4 {
    M4([[1. / (half_tan * aspect), 0., 0., 0.], [0., 1. / half_tan, 0., 0.], [0., 0., f / (n - f), -1.], [0., 0., n * f / (n - f), 0.]])
}
pub fn ortho(half: f32, n: f32, f: f32) -> M4 {
    M4([[1. / half, 0., 0., 0.], [0., 1. / half, 0., 0.], [0., 0., 1. / (n - f), 0.], [0., 0., n / (n - f), 1.]])
}
pub fn mix(a: V3, b: V3, t: f32) -> V3 {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}
