pub const PLAYER_SLOT: usize = 0x74d_b168;
const PLAYER_TYPE: usize = 0x62f_7170;
const POSITION: usize = 0x70;
const SOURCE: usize = 0x38;
const SOURCE_PACKED: usize = 0x80;
const SOURCE_WORLD: usize = 0x90;
/// Physics body `[[figure + BODY_HOLDER] + BODY]`: frame counter and last-on-ground frame.
const BODY_HOLDER: usize = 0xd8;
const BODY: usize = 0xb0;
const BODY_FRAME: usize = 0x6b8;
const BODY_GROUND_FRAME: usize = 0x6d0;
/// Camera matrix: three rows of four floats, then packed position.
pub const CAMERA: usize = 0xa02_cf40;

pub const FRAME_NUMBER: usize = 0xa94_37ac;
pub const PLAYER_PED: usize = 0x0ab5_6e38;
pub const POOL_STRIDE: usize = 0x0abb_eecc;
pub const POOL_MAP: usize = 0x0abb_eed8;
pub const POOL_SLABS: usize = 0x0abb_eee8;

pub trait Mem {
    fn bytes(&self, address: usize, out: &mut [u8]) -> bool;
    fn u8(&self, a: usize) -> Option<u8> {
        let mut b = [0; 1];
        self.bytes(a, &mut b).then(|| b[0])
    }
    fn u16(&self, a: usize) -> Option<u16> {
        let mut b = [0; 2];
        self.bytes(a, &mut b).then(|| u16::from_le_bytes(b))
    }
    fn u32(&self, a: usize) -> Option<u32> {
        let mut b = [0; 4];
        self.bytes(a, &mut b).then(|| u32::from_le_bytes(b))
    }
    fn u64(&self, a: usize) -> Option<u64> {
        let mut b = [0; 8];
        self.bytes(a, &mut b).then(|| u64::from_le_bytes(b))
    }
}

/// A plausible user-mode pointer (the 0x10000 floor is Menyoo's and mem.rs's).
pub fn plausible(v: u64) -> Option<usize> {
    (0x1_0000..0x7FFF_FFFF_0000)
        .contains(&v)
        .then_some(v as usize)
}

pub enum Access {
    Checked,
    Probe,
}

/// The component of entity `ent` in column `col`, read the way 0xFE83B0 / 0x4DD490 compute it. `Ok(None)` = the title
/// would return null (not a ped-class handle, or no component); `Err` = a read failed or a pointer is implausible.
pub fn component(
    m: &dyn Mem,
    base: usize,
    ent: u32,
    col: u32,
    access: Access,
) -> Result<Option<usize>, &'static str> {
    let checked = matches!(access, Access::Checked);
    if ent & 0x3e_0000 != 0x6_0000 || checked && ent & 0x1_ffff == 0x1_ffff {
        return Ok(None);
    }
    let stride = m.u32(base + POOL_STRIDE).ok_or("pool_stride_unreadable")?;
    let map = plausible(m.u64(base + POOL_MAP).ok_or("pool_map_unreadable")?)
        .ok_or("pool_map_implausible")?;
    if checked && (!(1..=512).contains(&stride) || col >= stride || map & 1 != 0) {
        return Err("pool_map_implausible");
    }
    // 32-bit arithmetic, as the title's imul/add on ecx
    let index = (ent & 0x1_ffff).wrapping_mul(stride).wrapping_add(col) as usize;
    let w = m.u16(map + index * 2).ok_or("pool_index_unreadable")?;
    if w == 0xffff {
        return Ok(None);
    }
    let slabs = plausible(m.u64(base + POOL_SLABS).ok_or("pool_slabs_unreadable")?)
        .ok_or("pool_slabs_implausible")?;
    if checked && slabs & 3 != 0 {
        return Err("pool_slabs_implausible");
    }
    let start = m
        .u64(slabs + col as usize * 16)
        .ok_or("slab_start_unreadable")?;
    let size = m
        .u64(slabs + col as usize * 16 + 8)
        .ok_or("slab_size_unreadable")?;
    if checked && (plausible(start).is_none() || start & 3 != 0 || !(1..=0x4_0000).contains(&size))
    {
        return Err("component_implausible");
    }
    let elem = u64::from(w).wrapping_mul(size).wrapping_add(start);
    if checked && elem & 3 != 0 {
        return Err("component_implausible");
    }
    plausible(elem).map(Some).ok_or("component_implausible")
}

pub fn split(w: [f32; 3]) -> ([f32; 3], [i16; 2]) {
    let cell = [(w[0] / 32.0).trunc() as i16, (w[1] / 32.0).trunc() as i16];
    (
        [
            w[0] - f32::from(cell[0]) * 32.0,
            w[1] - f32::from(cell[1]) * 32.0,
            w[2],
        ],
        cell,
    )
}

pub fn cell(b: &[u8; 16]) -> [i16; 2] {
    let h = |i: usize| i16::from_le_bytes(b[i..i + 2].try_into().unwrap());
    [h(12), h(14)]
}

pub fn unpack(b: &[u8; 16]) -> [f32; 3] {
    let f = |i: usize| f32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let c = cell(b).map(f32::from);
    [f(0) + c[0] * 32.0, f(4) + c[1] * 32.0, f(8)]
}

pub fn pack(local: [f32; 3], cell: [i16; 2]) -> [u8; 16] {
    let mut b = [0u8; 16];
    for (i, l) in local.iter().enumerate() {
        b[4 * i..4 * i + 4].copy_from_slice(&l.to_le_bytes());
    }
    b[12..14].copy_from_slice(&cell[0].to_le_bytes());
    b[14..16].copy_from_slice(&cell[1].to_le_bytes());
    b
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Figure(usize);

pub struct Pose {
    pub rows: [[f32; 3]; 3],
    pub position: [f32; 3],
}

pub struct Scene<'a> {
    pub base: usize,
    pub read: &'a dyn Fn(usize, &mut [u8]) -> bool,
    pub write: &'a dyn Fn(usize, &[u8]) -> bool,
}

impl Scene<'_> {
    fn bytes<const N: usize>(&self, at: usize) -> Option<[u8; N]> {
        let mut bytes = [0; N];
        (self.read)(at, &mut bytes).then_some(bytes)
    }

    fn pointer(&self, at: usize) -> Option<usize> {
        let p = usize::from_le_bytes(self.bytes(at)?);
        (0x10000 < p && p < 1 << 47).then_some(p)
    }

    pub fn player(&self) -> Option<Figure> {
        let fig = self.pointer(self.base.checked_add(PLAYER_SLOT)?)?;
        (self.pointer(fig)? == self.base.checked_add(PLAYER_TYPE)?).then_some(Figure(fig))
    }

    pub fn source(&self) -> Option<usize> {
        self.pointer(self.player()?.0 + SOURCE)
    }

    fn pose(&self, at: usize) -> Option<Pose> {
        let bytes = self.bytes::<64>(at)?;
        let f = |i: usize| f32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        Some(Pose {
            rows: [0, 16, 32].map(|r| [f(r), f(r + 4), f(r + 8)]),
            position: unpack(bytes[48..].try_into().unwrap()),
        })
    }

    pub fn camera(&self) -> Option<Pose> {
        self.pose(self.base.checked_add(CAMERA)?)
    }

    pub fn player_pose(&self) -> Option<Pose> {
        self.pose(self.player()?.0 + POSITION - 48)
    }

    pub fn position(&self, figure: Figure) -> Option<[u8; 16]> {
        if self.player()? != figure {
            return None;
        }
        self.bytes(figure.0 + POSITION)
    }

    fn words(&self, at: usize, bytes: &[u8]) -> bool {
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .all(|(i, word)| (self.write)(at + 4 * i, word))
    }

    pub fn hold_on_ground(&self, figure: Figure) -> bool {
        let Some(holder) = self.pointer(figure.0 + BODY_HOLDER) else {
            return false;
        };
        let Some(body) = self.pointer(holder + BODY) else {
            return false;
        };
        let int = |at| self.bytes(at).map(i32::from_le_bytes);
        let (Some(frame), Some(ground)) = (int(body + BODY_FRAME), int(body + BODY_GROUND_FRAME))
        else {
            return false;
        };
        (0..frame).contains(&ground)
            && frame - ground < 1_000_000
            && self.player() == Some(figure)
            && self.pointer(figure.0 + BODY_HOLDER) == Some(holder)
            && self.pointer(holder + BODY) == Some(body)
            && self.words(body + BODY_GROUND_FRAME, &frame.to_le_bytes())
    }

    pub fn place(&self, figure: Figure, world: [f32; 3]) -> Option<bool> {
        self.position(figure)?;
        let (local, cell) = split(world);
        let packed = pack(local, cell);
        if !self.words(figure.0 + POSITION, &packed) {
            return None;
        }
        let held = self.hold_on_ground(figure);
        if let Some(source) = self.pointer(figure.0 + SOURCE)
            && self.bytes::<16>(source + SOURCE_PACKED).is_some()
            && self.player() == Some(figure)
            && self.pointer(figure.0 + SOURCE) == Some(source)
            && self.words(source + SOURCE_PACKED, &packed)
        {
            self.words(
                source + SOURCE_WORLD,
                world.map(f32::to_le_bytes).as_flattened(),
            );
        }
        Some(held)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_cell_coordinates_round_trip_across_quadrants_and_boundaries() {
        let cases = [
            ("origin", [0.0_f32, 0.0, 0.0], [0_i16, 0]),
            ("positive cells", [723.04, 2385.31, 6.41], [22, 74]),
            ("negative cells", [-2860.3, -273.3, 5.0], [-89, -8]),
            ("exact 32m boundary", [64.0, -96.0, 12.5], [2, -3]),
        ];
        for (name, world, want_cell) in cases {
            let (local, got_cell) = split(world);
            assert_eq!(got_cell, want_cell, "case {name}: cell");
            assert!(
                local[0].abs() < 32.0 && local[1].abs() < 32.0,
                "case {name}: local in cell: {local:?}"
            );
            let packed = pack(local, got_cell);
            let unpacked = unpack(&packed);
            assert!(
                unpacked
                    .iter()
                    .zip(&world)
                    .all(|(a, b)| (a - b).abs() < 1e-4),
                "case {name}: unpacked {unpacked:?} != {world:?}"
            );
        }
    }
}
