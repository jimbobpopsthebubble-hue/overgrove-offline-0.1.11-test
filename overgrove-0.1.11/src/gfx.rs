//! Draws the scene straight through Direct3D 11.
use crate::{life, life::{Fall, Herd}, math::*, scene::*, tex, tex::Image, world::*};
use std::{collections::HashMap, path::Path};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Direct3D::*, Direct3D11::*, Dxgi::Common::*, Dxgi::*},
    },
    core::*,
};

#[repr(C)]
struct Frame {
    vp: M4,
    sun_vp: M4,
    cam_rot: M4,
    cam: [f32; 4],
    sun_dir: [f32; 4],
    sun: [f32; 4],
    ambient: [f32; 4],
    shade: [f32; 4],
    lamp_at: [[f32; 4]; 3],
    lamp: [[f32; 4]; 3],
    high: [f32; 4],
    low: [f32; 4],
    warm: [f32; 4],
    lens: [f32; 4],
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Obj {
    world: M4,
    tint: [f32; 4],
    ring: [f32; 4],
    uv: [f32; 4],
}

struct Buf(ID3D11Buffer, u32);
struct Isle {
    land: Option<Buf>,
    water: Option<Buf>,
    falls: Option<Buf>,
    herd: Herd,
}
struct Targets {
    colour: ID3D11Texture2D,
    rtv: Option<ID3D11RenderTargetView>,
    dsv: Option<ID3D11DepthStencilView>,
    size: (u32, u32),
}
type Srv = Option<ID3D11ShaderResourceView>;

const LAYERS: u32 = 512;
const SHADOW: u32 = 1536;
const SHADERS: [&[u8]; 9] = [
    include_bytes!(concat!(env!("OUT_DIR"), "/psShadow.cso")),
    include_bytes!(concat!(env!("OUT_DIR"), "/psBlock.cso")),
    include_bytes!(concat!(env!("OUT_DIR"), "/psSkin.cso")),
    include_bytes!(concat!(env!("OUT_DIR"), "/psWater.cso")),
    include_bytes!(concat!(env!("OUT_DIR"), "/psPortal.cso")),
    include_bytes!(concat!(env!("OUT_DIR"), "/psCloud.cso")),
    include_bytes!(concat!(env!("OUT_DIR"), "/psCard.cso")),
    include_bytes!(concat!(env!("OUT_DIR"), "/psSky.cso")),
    &[],
];
#[derive(Clone, Copy)]
enum Ps {
    Shadow,
    Block,
    Skin,
    Water,
    Portal,
    Cloud,
    Card,
    Sky,
}

pub struct Gfx {
    pub dev: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
    pub swap: IDXGISwapChain1,
    vs: [Option<ID3D11VertexShader>; 3],
    ps: Vec<Option<ID3D11PixelShader>>,
    layout: Option<ID3D11InputLayout>,
    frame: Option<ID3D11Buffer>,
    obj: Option<ID3D11Buffer>,
    quads: Option<ID3D11Buffer>,
    solid: Option<ID3D11RasterizerState>,
    slanted: Option<ID3D11RasterizerState>,
    write: Option<ID3D11DepthStencilState>,
    read: Option<ID3D11DepthStencilState>,
    none: Option<ID3D11DepthStencilState>,
    blend: [Option<ID3D11BlendState>; 3], // cut-out, over, screen
    samplers: [Option<ID3D11SamplerState>; 3],
    shadow: (Option<ID3D11DepthStencilView>, Srv),
    tile_tex: ID3D11Texture2D,
    tile_srv: Srv,
    targets: Option<Targets>,
    tiles: Tiles,
    uploaded: usize,
    isles: HashMap<String, Isle>,
    textures: HashMap<String, Srv>,
    drawn: HashMap<String, Image>,
    limbs: Vec<Buf>, // six limbs, inner and outer, wide then slim
    cape: Buf,
    block: Buf,
    card: Buf,
    clouds: Option<Buf>,
    /// Each kind of animal's parts, and whether a part wears its second picture.
    beasts: HashMap<&'static str, Vec<Option<(Buf, bool)>>>,
    curtain: Option<Buf>,
    /// The dressing room, and one fold of its curtain.
    room: Option<[Buf; 2]>,
    /// For an install: the track, the cart's wall and floor, and the blocks it brings.
    freight: Option<([Buf; 3], Vec<Buf>)>,
    clock: f32,
    dir: std::path::PathBuf,
}

fn made<T>(o: Option<T>) -> Result<T> {
    o.ok_or_else(|| Error::from(E_FAIL))
}

impl Gfx {
    pub fn new(hwnd: HWND, dir: &Path, hardware_gpu: bool) -> Result<Gfx> {
        unsafe {
            let (mut dev, mut ctx) = (None, None);
            // The driver's helper threads keep about 18 MB of buffers, and a scene this small doesn't need them.
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
            let make = |kind, dev: &mut _, ctx: &mut _| D3D11CreateDevice(None, kind, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(dev), None, Some(ctx));
            // Without a usable graphics driver, Windows' own software renderer still shows the launcher.
            if !hardware_gpu || make(D3D_DRIVER_TYPE_HARDWARE, &mut dev, &mut ctx).is_err() {
                make(D3D_DRIVER_TYPE_WARP, &mut dev, &mut ctx)?;
            }
            let (dev, ctx): (ID3D11Device, ID3D11DeviceContext) = (made(dev)?, made(ctx)?);
            let dx: IDXGIDevice1 = dev.cast()?;
            dx.SetMaximumFrameLatency(1)?;
            let factory: IDXGIFactory2 = dx.GetAdapter()?.GetParent()?;
            let swap = factory.CreateSwapChainForHwnd(&dev, hwnd, &DXGI_SWAP_CHAIN_DESC1 { Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2, Scaling: DXGI_SCALING_NONE, SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD, ..Default::default() }, None, None)?;
            factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER)?;

            let mut vs = [None, None, None];
            let vsb: [&[u8]; 3] = [include_bytes!(concat!(env!("OUT_DIR"), "/vsMain.cso")), include_bytes!(concat!(env!("OUT_DIR"), "/vsShadow.cso")), include_bytes!(concat!(env!("OUT_DIR"), "/vsSky.cso"))];
            for (v, b) in vs.iter_mut().zip(vsb) {
                dev.CreateVertexShader(b, None, Some(v))?;
            }
            let mut ps = Vec::new();
            for b in &SHADERS[..8] {
                let mut p = None;
                dev.CreatePixelShader(b, None, Some(&mut p))?;
                ps.push(p);
            }
            let e = |n, f, o| D3D11_INPUT_ELEMENT_DESC { SemanticName: n, SemanticIndex: 0, Format: f, InputSlot: 0, AlignedByteOffset: o, InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA, InstanceDataStepRate: 0 };
            let mut layout = None;
            dev.CreateInputLayout(&[e(s!("P"), DXGI_FORMAT_R16G16B16A16_SINT, 0), e(s!("C"), DXGI_FORMAT_R8G8B8A8_SINT, 8), e(s!("T"), DXGI_FORMAT_R8G8B8A8_UINT, 12)], vsb[0], Some(&mut layout))?;

            let constants = |size: usize| -> Result<Option<ID3D11Buffer>> {
                let mut b = None;
                dev.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: size as u32, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() }, None, Some(&mut b))?;
                Ok(b)
            };
            let raster = |bias: i32, slope: f32| -> Result<Option<ID3D11RasterizerState>> {
                let mut r = None;
                dev.CreateRasterizerState(&D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, DepthBias: bias, SlopeScaledDepthBias: slope, DepthClipEnable: (bias == 0).into(), MultisampleEnable: true.into(), ..Default::default() }, Some(&mut r))?;
                Ok(r)
            };
            let depth = |on: bool, write: bool| -> Result<Option<ID3D11DepthStencilState>> {
                let mut d = None;
                dev.CreateDepthStencilState(&D3D11_DEPTH_STENCIL_DESC { DepthEnable: on.into(), DepthWriteMask: if write { D3D11_DEPTH_WRITE_MASK_ALL } else { D3D11_DEPTH_WRITE_MASK_ZERO }, DepthFunc: D3D11_COMPARISON_LESS_EQUAL, ..Default::default() }, Some(&mut d))?;
                Ok(d)
            };
            let blend = |cover: bool, src: D3D11_BLEND, dst: D3D11_BLEND| -> Result<Option<ID3D11BlendState>> {
                let mut d = D3D11_BLEND_DESC { AlphaToCoverageEnable: cover.into(), ..Default::default() };
                d.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC { BlendEnable: (!cover).into(), SrcBlend: src, DestBlend: dst, BlendOp: D3D11_BLEND_OP_ADD, SrcBlendAlpha: D3D11_BLEND_ONE, DestBlendAlpha: D3D11_BLEND_ONE, BlendOpAlpha: D3D11_BLEND_OP_ADD, RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8 };
                let mut b = None;
                dev.CreateBlendState(&d, Some(&mut b))?;
                Ok(b)
            };
            let sampler = |filter, compare, bias: f32| -> Result<Option<ID3D11SamplerState>> {
                let c = D3D11_TEXTURE_ADDRESS_CLAMP;
                let mut s = None;
                dev.CreateSamplerState(&D3D11_SAMPLER_DESC { Filter: filter, AddressU: c, AddressV: c, AddressW: c, MipLODBias: bias, ComparisonFunc: compare, MaxLOD: f32::MAX, ..Default::default() }, Some(&mut s))?;
                Ok(s)
            };
            let mut t = None;
            dev.CreateTexture2D(&D3D11_TEXTURE2D_DESC { Width: SHADOW, Height: SHADOW, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_R16_TYPELESS, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BindFlags: (D3D11_BIND_DEPTH_STENCIL.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32, ..Default::default() }, None, Some(&mut t))?;
            let t = made(t)?;
            let mut shadow = (None, None);
            dev.CreateDepthStencilView(&t, Some(&D3D11_DEPTH_STENCIL_VIEW_DESC { Format: DXGI_FORMAT_D16_UNORM, ViewDimension: D3D11_DSV_DIMENSION_TEXTURE2D, ..Default::default() }), Some(&mut shadow.0))?;
            dev.CreateShaderResourceView(&t, Some(&D3D11_SHADER_RESOURCE_VIEW_DESC { Format: DXGI_FORMAT_R16_UNORM, ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D, Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1 } } }), Some(&mut shadow.1))?;

            let mut tt = None;
            dev.CreateTexture2D(&D3D11_TEXTURE2D_DESC { Width: 16, Height: 16, MipLevels: 5, ArraySize: LAYERS, Format: DXGI_FORMAT_R8G8B8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, ..Default::default() }, None, Some(&mut tt))?;
            let tile_tex = made(tt)?;
            let mut tile_srv = None;
            dev.CreateShaderResourceView(&tile_tex, None, Some(&mut tile_srv))?;

            // Every mesh is quads, so they share one index buffer.
            let idx: Vec<u32> = (0..60_000u32).flat_map(|q| [0, 1, 2, 0, 2, 3].map(|k| q * 4 + k)).collect();
            let mut quads = None;
            dev.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: idx.len() as u32 * 4, Usage: D3D11_USAGE_IMMUTABLE, BindFlags: D3D11_BIND_INDEX_BUFFER.0 as u32, ..Default::default() }, Some(&D3D11_SUBRESOURCE_DATA { pSysMem: idx.as_ptr() as _, ..Default::default() }), Some(&mut quads))?;
            drop(idx);

            let mut tiles = Tiles::default();
            let obsidian = tiles.id("obsidian");
            let mut limbs = Vec::new();
            for slim in [false, true] {
                for outer in [false, true] {
                    for p in [Limb::Head, Limb::Body, Limb::ArmR, Limb::ArmL, Limb::LegR, Limb::LegL] {
                        limbs.push(made(upload(&dev, &Mesh::limb(p, slim, outer))?)?);
                    }
                }
            }
            Ok(Gfx {
                vs, ps, layout,
                frame: constants(size_of::<Frame>())?,
                obj: constants(size_of::<Obj>())?,
                quads,
                solid: raster(0, 0.0)?,
                slanted: raster(40, 1.6)?,
                write: depth(true, true)?,
                read: depth(true, false)?,
                none: depth(false, false)?,
                blend: [blend(true, D3D11_BLEND_ONE, D3D11_BLEND_ZERO)?, blend(false, D3D11_BLEND_SRC_ALPHA, D3D11_BLEND_INV_SRC_ALPHA)?, blend(false, D3D11_BLEND_ONE, D3D11_BLEND_INV_SRC_COLOR)?],
                samplers: [sampler(D3D11_FILTER_MIN_LINEAR_MAG_POINT_MIP_LINEAR, D3D11_COMPARISON_NEVER, -0.4)?, sampler(D3D11_FILTER_MIN_MAG_MIP_POINT, D3D11_COMPARISON_NEVER, 0.0)?, sampler(D3D11_FILTER_COMPARISON_MIN_MAG_LINEAR_MIP_POINT, D3D11_COMPARISON_LESS_EQUAL, 0.0)?],
                shadow, tile_tex, tile_srv, targets: None, tiles, uploaded: 0, isles: HashMap::new(), textures: HashMap::new(), drawn: HashMap::new(), limbs,
                cape: made(upload(&dev, &Mesh::cape())?)?,
                block: made(upload(&dev, &Mesh::block(obsidian))?)?,
                card: made(upload(&dev, &Mesh::card([0, 0, 1, 1]))?)?,
                clouds: None, beasts: HashMap::new(), curtain: None, room: None, freight: None, clock: 0.0, dir: dir.into(), dev, ctx, swap,
            })
        }
    }

    /// Everything that depends on the game's textures starts again.
    pub fn reload(&mut self) {
        self.uploaded = 0;
        self.isles.clear();
        self.textures.clear();
        self.beasts.clear();
        self.clouds = None;
    }
    pub fn forget(&mut self, texture: &str) {
        self.textures.remove(texture);
    }
    /// Gives the large buffers back, while the game needs the memory more.
    pub fn sleep(&mut self) {
        self.targets = None;
        self.isles.clear();
        unsafe {
            self.ctx.ClearState();
            self.ctx.Flush();
            if let Ok(d) = self.dev.cast::<IDXGIDevice3>() {
                d.Trim();
            }
        }
    }

    pub fn has_drawn(&self, name: &str) -> bool {
        self.drawn.contains_key(name)
    }
    /// A picture that lives only here, such as the skin being painted.
    pub fn put_image(&mut self, name: &str, i: &Image) {
        self.textures.remove(name);
        self.drawn.insert(name.into(), i.clone());
    }
    pub fn image(&self, name: &str) -> Option<Image> {
        if let Some(i) = self.drawn.get(name) {
            return Some(i.clone());
        }
        if name.contains("player") || Path::new(name).is_absolute() { tex::skin(&self.dir, name) } else { tex::load(&self.dir, name) }
    }
    /// Without the game's files the player stands there in plain clay.
    fn clay(name: &str) -> Image {
        if !name.contains("player") {
            return Image { w: 1, h: 1, px: vec![0; 4] };
        }
        let bare = |x: usize, y: usize| if y < 16 { x < 32 } else if y < 32 { true } else { y >= 48 && (16..48).contains(&x) };
        Image { w: 64, h: 64, px: (0..64 * 64).flat_map(|i| if bare(i % 64, i / 64) { [225, 228, 222, 255] } else { [0; 4] }).collect() }
    }
    fn texture(&mut self, name: &str) -> Srv {
        if let Some(t) = self.textures.get(name) {
            return t.clone();
        }
        let i = self.image(name).unwrap_or_else(|| Self::clay(name));
        let mut srv = None;
        unsafe {
            let mut t = None;
            let d = D3D11_TEXTURE2D_DESC { Width: i.w, Height: i.h, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_R8G8B8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_IMMUTABLE, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, ..Default::default() };
            if self.dev.CreateTexture2D(&d, Some(&D3D11_SUBRESOURCE_DATA { pSysMem: i.px.as_ptr() as _, SysMemPitch: i.w * 4, ..Default::default() }), Some(&mut t)).is_ok() {
                let _ = self.dev.CreateShaderResourceView(t.as_ref().unwrap(), None, Some(&mut srv));
            }
        }
        self.textures.insert(name.into(), srv.clone());
        srv
    }
    fn upload_tiles(&mut self) {
        for l in self.uploaded..self.tiles.names.len().min(LAYERS as usize) {
            for (m, px) in tex::mips(&tex::tile(&self.dir, &self.tiles.names[l])).iter().enumerate() {
                unsafe { self.ctx.UpdateSubresource(&self.tile_tex, m as u32 + l as u32 * 5, None, px.as_ptr() as _, 64 >> m, 0) };
            }
        }
        self.uploaded = self.tiles.names.len().min(LAYERS as usize);
    }
    fn isle(&mut self, biome: &str) -> Result<()> {
        if !self.isles.contains_key(biome) {
            let i = island(biome, &mut self.tiles);
            self.isles.insert(biome.into(), Isle { land: upload(&self.dev, &i.land)?, water: upload(&self.dev, &i.water)?, falls: upload(&self.dev, &i.falls)?, herd: Herd::new(biome, i.ground, None) });
        }
        self.upload_tiles();
        Ok(())
    }
    pub fn set_custom_island(&mut self, key: &str, biome: &str, edits: &[IslandEdit], replace: bool, spawn: Option<[i32; 3]>) -> Result<()> {
        // Its animals follow the biome it was built on, whatever the instance says now.
        self.stable(biome);
        let i = island_with_edits(biome, edits, replace, &mut self.tiles);
        self.isles.insert(key.into(), Isle { land: upload(&self.dev, &i.land)?, water: upload(&self.dev, &i.water)?, falls: upload(&self.dev, &i.falls)?, herd: Herd::new(biome, i.ground, spawn) });
        self.upload_tiles();
        Ok(())
    }
    fn fit(&mut self, size: (u32, u32)) -> Result<()> {
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return Ok(());
        }
        self.targets = None;
        // Four samples a pixel in a normal window. A very large one has finer pixels and gets two, which keeps memory level.
        let samples = if size.0 * size.1 > 1_600_000 { 2 } else { 4 };
        let make = |f, bind: D3D11_BIND_FLAG| -> Result<ID3D11Texture2D> {
            let mut t = None;
            unsafe { self.dev.CreateTexture2D(&D3D11_TEXTURE2D_DESC { Width: size.0, Height: size.1, MipLevels: 1, ArraySize: 1, Format: f, SampleDesc: DXGI_SAMPLE_DESC { Count: samples, Quality: 0 }, BindFlags: bind.0 as u32, ..Default::default() }, None, Some(&mut t))? };
            made(t)
        };
        let colour = make(DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET)?;
        let depth = make(DXGI_FORMAT_D16_UNORM, D3D11_BIND_DEPTH_STENCIL)?;
        let (mut rtv, mut dsv) = (None, None);
        unsafe {
            self.dev.CreateRenderTargetView(&colour, None, Some(&mut rtv))?;
            self.dev.CreateDepthStencilView(&depth, None, Some(&mut dsv))?;
        }
        self.targets = Some(Targets { colour, rtv, dsv, size });
        Ok(())
    }

    fn put<T>(&self, b: &Option<ID3D11Buffer>, v: &T) {
        unsafe { self.ctx.UpdateSubresource(b.as_ref().unwrap(), 0, None, v as *const T as _, 0, 0) }
    }
    fn draw(&self, b: &Buf, o: &Obj) {
        self.put(&self.obj, o);
        unsafe {
            self.ctx.IASetVertexBuffers(0, 1, Some(&Some(b.0.clone())), Some(&(size_of::<Vertex>() as u32)), Some(&0));
            self.ctx.DrawIndexed(b.1 / 4 * 6, 0, 0);
        }
    }
    fn with(&self, p: Ps) {
        unsafe { self.ctx.PSSetShader(self.ps[p as usize].as_ref(), None) }
    }
    fn bind(&self, slot: u32, t: Srv) {
        unsafe { self.ctx.PSSetShaderResources(slot, Some(&[t])) }
    }
    fn state(&self, depth: &Option<ID3D11DepthStencilState>, blend: Option<usize>) {
        unsafe {
            self.ctx.OMSetDepthStencilState(depth.as_ref(), 0);
            match blend {
                Some(i) => self.ctx.OMSetBlendState(self.blend[i].as_ref(), None, u32::MAX),
                None => self.ctx.OMSetBlendState(None::<&ID3D11BlendState>, None, u32::MAX),
            }
        }
    }

    fn draw_land(&self, s: &Scene, rings: &[(&str, [f32; 4])], plain: &Obj) {
        if let Some([room, cloth]) = self.room.as_ref().filter(|_| s.room() > 0.0) {
            // It is made around the block at the middle, like an island.
            self.draw(room, &Obj { world: shift([s.spawn[0] - 0.5, s.spawn[1], s.spawn[2] - 0.5]), ring: [s.room_ring(), -10.0, 1.0, 0.0], ..*plain });
            for world in s.folds() {
                self.draw(cloth, &Obj { world, ..*plain });
            }
        }
        for (b, ring) in rings.iter().filter(|r| r.1[0] > 0.0) {
            if let Some(l) = &self.isles[*b].land {
                self.draw(l, &Obj { ring: *ring, ..*plain });
            }
        }
    }
    fn draw_freight(&self, s: &Scene, plain: &Obj) {
        if let Some(([track, ..], goods)) = &self.freight {
            for world in s.rails() {
                self.draw(track, &Obj { world, ..*plain });
            }
            for (kind, world) in s.goods() {
                self.draw(&goods[kind], &Obj { world, ..*plain });
            }
        }
    }
    fn draw_cart(&self, s: &Scene, plain: &Obj) {
        if let Some((([_, wall, floor], _), parts)) = self.freight.as_ref().zip(s.cart()) {
            for (i, world) in parts.into_iter().enumerate() {
                self.draw(if i < 4 { wall } else { floor }, &Obj { world, ..*plain });
            }
        }
    }
    /// The meshes and pictures of this island's animals. Without the game's files there are none.
    fn stable(&mut self, biome: &str) {
        for a in life::animals(biome) {
            if !self.beasts.contains_key(a.skin) {
                let there = std::iter::once(a.skin).chain(a.wool).all(|t| self.image(t).is_some());
                let parts = a.meshes().iter().map(|(m, over)| upload(&self.dev, m).ok().flatten().filter(|_| there).map(|b| (b, *over))).collect();
                self.beasts.insert(a.skin, parts);
                std::iter::once(a.skin).chain(a.wool).for_each(|t| { self.texture(t); });
            }
        }
    }

    pub fn render(&mut self, s: &Scene, skin: &str, cape: Option<&str>, size: (u32, u32), to: &ID3D11Texture2D) -> Result<()> {
        self.fit(size)?;
        self.isle(&s.biome)?;
        if let Some(o) = &s.old {
            self.isle(o)?;
        }
        if s.wardrobe() && self.room.is_none() {
            let (room, wool) = (room(&mut self.tiles), self.tiles.id("red_wool"));
            self.room = upload(&self.dev, &room)?.zip(upload(&self.dev, &Mesh::cloth(wool))?).map(|(a, b)| [a, b]);
            self.upload_tiles();
        }
        if s.loading.is_some() && self.freight.is_none() {
            let [deck, rail] = ["spruce_planks", "rail"].map(|t| self.tiles.id(t));
            let [wall, floor] = Mesh::cart();
            let goods: Vec<Mesh> = GOODS.iter().map(|g| Mesh::block(self.tiles.id(g))).collect();
            let up = |m: &Mesh| upload(&self.dev, m).ok().flatten();
            self.freight = (|| Some(([up(&Mesh::track(deck, rail))?, up(&wall)?, up(&floor)?], goods.iter().map(up).collect::<Option<Vec<_>>>()?)))();
            self.upload_tiles();
        }
        let cart_skin = s.cart().map(|_| self.texture("entity/minecart/minecart"));
        if self.clouds.is_none() {
            let map = self.image("environment/clouds");
            self.clouds = upload(&self.dev, &Mesh::clouds(|x, z| map.as_ref().is_some_and(|m| m.px[((z as u32 % m.h * m.w + x as u32 % m.w) * 4 + 3) as usize] > 10)))?;
        }
        self.stable(&s.biome_style);
        if let Some(o) = &s.old {
            self.stable(o);
        }
        let wet = s.falling.1 > 0.0;
        if wet && self.curtain.is_none() {
            self.curtain = upload(&self.dev, &life::curtain())?;
        }
        let drops = if !wet { vec![] } else { match s.falling.0 { Fall::Rain => &["environment/rain"][..], Fall::Snow => &["environment/snow"], Fall::Petals => &life::PETALS }.iter().map(|t| self.texture(t)).collect() };
        let skin = self.texture(skin);
        let cape_srv = cape.filter(|c| self.drawn.contains_key(*c)).map(|c| self.texture(c));
        let [still, flow, portal, flint] = ["block/water_still", "block/water_flow", "block/nether_portal", "item/flint_and_steel"].map(|n| self.texture(n));
        let (day, dusk, night) = (s.day(), s.dusk(), s.day() < 0.5);
        let celestial = self.texture(if night { "environment/celestial/moon/full_moon" } else { "environment/celestial/sun" });

        let aspect = size.0 as f32 / size.1.max(1) as f32;
        let cam_rot = turn(s.eye_turn[0], s.eye_turn[1], 0.0);
        let view = shift(s.eye.map(|v| -v)) * transpose(cam_rot);
        // The dressing room has its own light, from the front, whatever the hour.
        let room = s.room();
        let sun_rot = turn(-46.0 + room * 8.0, -58.0 + room * 36.0, 0.0);
        let sun_dir = [sun_rot.0[2][0], sun_rot.0[2][1], sun_rot.0[2][2]]; // towards the light
        // In the wardrobe the shadow map covers just the room, so the shadows stay crisp.
        let (half, focus) = if room > 0.0 { (6.0, [s.spawn[0], s.spawn[1] + 1.5, s.spawn[2] - 0.5]) } else { (25.0, [0.0, 0.0, 0.0]) };
        let mut sun_view = shift([-focus[0], -focus[1], -focus[2]]) * transpose(sun_rot) * shift([0.0, 0.0, -60.0]);
        // Whole-texel steps, so shadows never crawl.
        for k in 0..2 {
            let step = half * 2.0 / SHADOW as f32;
            sun_view.0[3][k] = (sun_view.0[3][k] / step).round() * step;
        }
        let sun_vp = sun_view * ortho(half, 1.0, 120.0);
        let four = |c: V3, a: f32| [c[0], c[1], c[2], a];
        // Rain takes some of the sun and greys the sky.
        let gloom = if s.falling.0 == Fall::Rain { s.falling.1 * 0.5 } else { 0.0 };
        let dull = |c: V3| mix(c, [(c[0] + c[1] + c[2]) / 3.0 * 0.86; 3], gloom);
        let deep = s.biome_style == "deep";
        let (la, lb) = if deep { ([-6.5, 3.0, 2.5], [7.5, 3.0, 1.5]) } else { ([-4.5, 1.9, 1.5], [4.5, 2.1, -3.5]) };
        let glow = if deep { [0.12, 0.76, 0.80] } else { [1.0, 0.46, 0.13] };
        let (la, lb) = if room > 0.0 { let [x, y, z] = s.spawn; ([x - 2.0, y + 1.3, z - 2.6], [x + 2.0, y + 1.3, z - 2.6]) } else { (la, lb) };
        let glow = mix(glow, [1.0, 0.52, 0.2], if room > 0.0 { 1.0 } else { 0.0 });
        let dark = if room > 0.0 { room * 0.5 } else { 1.0 - day };
        let lamp = |x: f32| four(glow.map(|c| c * dark * (2.3 + 0.16 * (s.clock * 7.0 + x).sin())), 0.0);
        let f = Frame {
            vp: view * perspective(HALF_TAN, aspect, s.near(), 1200.0),
            sun_vp, cam_rot,
            cam: four(s.eye, s.clock),
            sun_dir: four(sun_dir, s.painted),
            sun: four(mix(mix([0.42, 0.52, 0.86], mix([1.0, 0.96, 0.88], [1.0, 0.68, 0.42], dusk), day).map(|c| c * (0.5 + day * 0.72) * (1.0 - gloom * 0.7)), [1.0, 0.95, 0.87], room), 0.0),
            ambient: four(mix(mix([0.21, 0.25, 0.42], [0.45, 0.49, 0.57], day), [0.46, 0.45, 0.47], room), 0.0),
            shade: four(mix(mix([0.16, 0.18, 0.34], [0.34, 0.33, 0.44], day), [0.4, 0.36, 0.36], room), 0.0),
            lamp_at: [four(la, 0.0), four(lb, 0.0), [1.0, 1.6, -2.6, 0.0]],
            lamp: [lamp(la[0]), lamp(lb[0]), four([0.42, 0.1, 1.0].map(|c| c * s.lit * 1.7), 0.0)],
            high: four(dull(mix([0.03, 0.045, 0.13], [0.46, 0.67, 0.98], day)), 1.0),
            low: four(dull(mix([0.11, 0.14, 0.30], [0.80, 0.89, 0.99], day)), 1.0),
            warm: [1.0, 0.66, 0.47, dusk * 0.85],
            lens: [HALF_TAN * aspect, HALF_TAN, (1.0 - day * 1.6).max(0.0), 1.0 / SHADOW as f32],
        };
        self.put(&self.frame, &f);
        const TILE: [f32; 4] = [1.0 / 16.0, 1.0 / 16.0, 0.0, 0.0];
        const SKIN: [f32; 4] = [1.0 / 64.0, 1.0 / 64.0, 0.0, 0.0];
        const CAPE: [f32; 4] = [1.0 / 64.0, 1.0 / 32.0, 0.0, 0.0];
        let one = shift([0.0; 3]);
        let plain = Obj { world: one, tint: [1.0; 4], ring: [0.0; 4], uv: TILE };
        // A black, empty shape cannot be told apart from a hole, so faded-out layers are skipped, not drawn.
        let rings: Vec<(&str, [f32; 4])> = std::iter::once((s.biome.as_str(), [s.now_ring[0], s.now_ring[1], 1.0, 0.0])).chain(s.old.as_deref().map(|o| (o, [s.old_ring[0], s.old_ring[1], 1.0, 0.0]))).collect();
        let limbs = if s.slim { 12 } else { 0 };
        let blocks: Vec<M4> = s.portal_blocks().collect();
        let mut beasts = vec![];
        if s.animals && !s.wardrobe() && !s.island_edit && s.act != Act::Inside {
            for (b, ring) in &rings {
                if let Some(i) = self.isles.get_mut(*b) {
                    i.herd.step(s.clock - self.clock);
                    beasts.extend(i.herd.parts(*ring));
                }
            }
        }
        self.clock = s.clock;

        unsafe {
            let c = &self.ctx;
            c.IASetInputLayout(self.layout.as_ref());
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.IASetIndexBuffer(self.quads.as_ref(), DXGI_FORMAT_R32_UINT, 0);
            let cb = [self.frame.clone(), self.obj.clone()];
            c.VSSetConstantBuffers(0, Some(&cb));
            c.PSSetConstantBuffers(0, Some(&cb));
            c.PSSetSamplers(0, Some(&self.samplers));
            let port = |w: u32, h: u32| c.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: w as f32, Height: h as f32, MaxDepth: 1.0, ..Default::default() }]));

            /* shadows */
            self.bind(2, None);
            self.bind(0, self.tile_srv.clone());
            c.OMSetRenderTargets(None, self.shadow.0.as_ref());
            c.ClearDepthStencilView(self.shadow.0.as_ref().unwrap(), D3D11_CLEAR_DEPTH.0, 1.0, 0);
            port(SHADOW, SHADOW);
            c.RSSetState(self.slanted.as_ref());
            c.VSSetShader(self.vs[1].as_ref(), None);
            self.state(&self.write, None);
            self.with(Ps::Shadow);
            self.draw_land(s, &rings, &plain);
            c.PSSetShader(None::<&ID3D11PixelShader>, None);
            for (kind, n, world) in &beasts {
                if let Some((b, _)) = &self.beasts[kind.skin][*n] {
                    self.draw(b, &Obj { world: *world, ..plain });
                }
            }
            for m in &blocks {
                self.draw(&self.block, &Obj { world: *m, ..plain });
            }
            self.draw_freight(s, &plain);
            self.draw_cart(s, &plain);
            if s.player_visible {
                for i in 0..6 {
                    self.draw(&self.limbs[limbs + i], &Obj { world: s.limbs[i], ..plain });
                }
                if cape_srv.is_some() {
                    self.draw(&self.cape, &Obj { world: s.cape, ..plain });
                }
            }

            /* sky */
            let t = self.targets.as_ref().unwrap();
            c.OMSetRenderTargets(Some(&[t.rtv.clone()]), t.dsv.as_ref());
            c.ClearDepthStencilView(t.dsv.as_ref().unwrap(), D3D11_CLEAR_DEPTH.0, 1.0, 0);
            port(size.0, size.1);
            c.RSSetState(self.solid.as_ref());
            self.bind(2, self.shadow.1.clone());
            c.VSSetShader(self.vs[2].as_ref(), None);
            self.with(Ps::Sky);
            self.state(&self.none, None);
            c.Draw(3, 0);
            c.VSSetShader(self.vs[0].as_ref(), None);
            self.state(&self.none, Some(2));
            self.with(Ps::Card);
            self.bind(1, celestial);
            let at = [s.eye[0] + if night { 215.0 } else { 150.0 }, s.eye[1] - if night { 83.0 } else { 70.0 }, s.eye[2] - 890.0];
            self.draw(&self.card, &Obj { world: scale(170.0, 170.0, 1.0) * cam_rot * shift(at), tint: four([1.0 - gloom * 1.8; 3], 1.0), uv: [1.0, 1.0, 0.0, 0.0], ..plain });

            /* land, player, portal frame */
            self.state(&self.write, Some(0));
            self.with(Ps::Block);
            self.draw_land(s, &rings, &plain);
            for m in &blocks {
                self.draw(&self.block, &Obj { world: *m, ..plain });
            }
            self.draw_freight(s, &plain);
            self.with(Ps::Skin);
            self.state(&self.write, None);
            if let Some(t) = cart_skin {
                self.bind(1, t);
                self.draw_cart(s, &Obj { uv: [1.0 / 64.0, 1.0 / 32.0, 0.0, 0.0], ..plain });
            }
            for (kind, n, world) in &beasts {
                if let Some((b, wool)) = &self.beasts[kind.skin][*n] {
                    self.bind(1, self.textures[if *wool { kind.wool.unwrap_or(kind.skin) } else { kind.skin }].clone());
                    self.draw(b, &Obj { world: *world, uv: [1.0 / kind.sheet[0], 1.0 / kind.sheet[1], 0.0, 0.0], ..plain });
                }
            }
            if s.player_visible {
                self.with(Ps::Skin);
                self.state(&self.write, None);
                self.bind(1, skin);
                for i in 0..12 {
                    self.draw(&self.limbs[limbs + i], &Obj { world: s.limbs[i % 6], uv: SKIN, ..plain });
                }
                if let Some(cape_srv) = cape_srv {
                    self.bind(1, cape_srv);
                    self.draw(&self.cape, &Obj { world: s.cape, uv: CAPE, ..plain });
                }
                if let Some(m) = s.tool {
                    self.bind(1, flint);
                    self.draw(&self.card, &Obj { world: m, uv: [1.0, 1.0, 0.0, 0.0], ..plain });
                }
            }

            /* see-through things, far to near */
            self.state(&self.read, Some(1));
            if let Some(cl) = &self.clouds {
                // Written to depth, so the back faces of a cloud never show through its front.
                self.state(&self.write, Some(1));
                self.with(Ps::Cloud);
                let tint = four(mix([0.045, 0.06, 0.13], mix([1.0, 1.0, 1.0], [1.0, 0.62, 0.5], dusk), day), 0.82);
                for (y, k) in [(-84.0, 0.9), (30.0, 0.8f32)] {
                    self.draw(cl, &Obj { world: scale(12.0 * k, 4.0, 12.0 * k) * shift([-40.0 + (s.clock * k) % 120.0, y, -330.0]), tint, ..plain });
                }
                self.state(&self.read, Some(1));
            }
            self.with(Ps::Water);
            if !s.wardrobe() {
                for (b, ring) in &rings {
                    let i = &self.isles[*b];
                    let tint = four(water_colour(if *b == s.biome.as_str() { &s.biome_style } else { b }), 0.8);
                    self.bind(1, still.clone());
                    if let Some(m) = &i.water {
                        self.draw(m, &Obj { ring: *ring, tint, uv: [1.0 / 16.0, 1.0 / 16.0, 10.0, 0.0], ..plain });
                    }
                    self.bind(1, flow.clone());
                    if let Some(m) = &i.falls {
                        self.draw(m, &Obj { ring: *ring, tint, uv: [0.5 / 16.0, 1.0 / 16.0, 20.0, 0.0], ..plain });
                    }
                }
            }
            if wet {
                self.with(Ps::Card);
                let (fall, much) = s.falling;
                let light = mix([0.42, 0.46, 0.62], [1.0, 1.0, 1.0], day);
                if fall == Fall::Petals {
                    for (n, world, a) in life::petals(s.clock) {
                        self.bind(1, drops[n].clone());
                        self.draw(&self.card, &Obj { world, tint: four(light, a * much), uv: [1.0, 1.0, 0.0, 0.0], ..plain });
                    }
                } else if let Some(m) = &self.curtain {
                    self.bind(1, drops[0].clone());
                    for world in life::curtains(fall, s.clock, s.eye_turn[1]) {
                        self.draw(m, &Obj { world, tint: four(light, much * if fall == Fall::Rain { 0.55 } else { 0.9 }), uv: [1.0, 1.0, 0.0, 0.0], ..plain });
                    }
                }
            }
            if s.lit > 0.01 {
                self.with(Ps::Portal);
                self.bind(1, portal);
                self.draw(&self.card, &Obj { world: scale(2.0, 3.0, 1.0) * shift([PORTAL[0], PORTAL[1] + 1.5, PORTAL[2]]), ring: [0.0, 0.0, 0.0, s.glow], uv: [1.0, 1.0, 20.0, s.lit], ..plain });
            }
            c.ResolveSubresource(to, 0, &t.colour, 0, DXGI_FORMAT_B8G8R8A8_UNORM);
            c.OMSetRenderTargets(None, None);
        }
        Ok(())
    }
}

fn upload(dev: &ID3D11Device, m: &Mesh) -> Result<Option<Buf>> {
    if m.v.is_empty() {
        return Ok(None);
    }
    let mut b = None;
    unsafe { dev.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: size_of_val(&m.v[..]) as u32, Usage: D3D11_USAGE_IMMUTABLE, BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32, ..Default::default() }, Some(&D3D11_SUBRESOURCE_DATA { pSysMem: m.v.as_ptr() as _, ..Default::default() }), Some(&mut b))? };
    Ok(b.map(|b| Buf(b, m.v.len() as u32)))
}
