//! Direct3D 11: recebe o fundo capturado, desfoca, desenha o vidro e entrega à
//! tela pelo DirectComposition, com transparência por pixel.
use super::capture::Image;
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Interface, PCSTR, Result, s};

/// Igual ao `Look` do shader; tudo em pixels da janela.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Look {
    pub center: [f32; 2],
    pub size: [f32; 2],
    pub radius: f32,
    pub scale: f32,
    pub sigma: f32,
    pub opacity: f32,
    /// Estes três, preenchidos em `draw`.
    pub back_at: [f32; 2],
    pub back_size: [f32; 2],
    pub texture_size: [f32; 2],
    /// Centro da bolinha; raio 0 sem ela.
    pub bubble: [f32; 2],
    pub bubble_radius: f32,
    /// Até que distância a pílula e a bolinha se juntam.
    pub fuse: f32,
    /// Força do contorno, de 0 a 1.
    pub border: f32,
    pub unused: f32,
}

struct Texture {
    tex: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
}

pub struct Gpu {
    ctx: ID3D11DeviceContext,
    out_view: ID3D11RenderTargetView,
    swap: IDXGISwapChain1,
    /// Mantém o visual na janela.
    _composition: (
        IDCompositionDevice,
        IDCompositionTarget,
        IDCompositionVisual,
    ),
    vertex: ID3D11VertexShader,
    blur: [ID3D11PixelShader; 2],
    glass: ID3D11PixelShader,
    constants: ID3D11Buffer,
    back: Texture,
    soft: [(Texture, ID3D11RenderTargetView); 2],
    size: (u32, u32),
    /// Onde o fundo atual começa e quanto das texturas ele ocupa.
    at: (usize, usize),
    filled: (u32, u32),
    blurred: Option<f32>,
}

fn compile(entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    let source = include_str!("glass.hlsl");
    let (mut code, mut errors) = (None, None);
    // SAFETY: ponteiros válidos durante a chamada; o blob é copiado.
    unsafe {
        let done = D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            s!("glass.hlsl"),
            None,
            None,
            entry,
            target,
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut errors),
        );
        let bytes = |b: &ID3DBlob| {
            std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize())
                .to_vec()
        };
        if let (Err(_), Some(e)) = (&done, &errors) {
            tracing::error!("{}", String::from_utf8_lossy(&bytes(e)));
        }
        done?;
        Ok(bytes(&code.expect("código do shader")))
    }
}

fn describe(w: u32, h: u32, format: DXGI_FORMAT, bind: D3D11_BIND_FLAG) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        BindFlags: bind.0 as u32,
        ..Default::default()
    }
}

/// O que a API devolve por parâmetro de saída, já conferido.
fn made<T>(make: impl FnOnce(*mut Option<T>) -> Result<()>) -> Result<T> {
    let mut item = None;
    make(&mut item)?;
    Ok(item.expect("a API devolveu sucesso sem objeto"))
}

impl Gpu {
    /// `size`: o da janela, em pixels.
    pub fn new(window: HWND, size: (u32, u32)) -> Result<Self> {
        // SAFETY: chamadas COM com argumentos válidos, todas numa thread só.
        unsafe {
            let (mut device, mut ctx) = (None, None);
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut ctx),
            )?;
            let (device, ctx) = (device.expect("dispositivo"), ctx.expect("contexto"));
            let target =
                |tex: &ID3D11Texture2D| made(|o| device.CreateRenderTargetView(tex, None, Some(o)));
            let texture = |desc: &D3D11_TEXTURE2D_DESC| -> Result<Texture> {
                let tex: ID3D11Texture2D = made(|o| device.CreateTexture2D(desc, None, Some(o)))?;
                let view = made(|o| device.CreateShaderResourceView(&tex, None, Some(o)))?;
                Ok(Texture { tex, view })
            };

            let dxgi: IDXGIDevice1 = device.cast()?;
            // Um quadro na fila só: menos atraso atrás do mouse.
            dxgi.SetMaximumFrameLatency(1)?;
            let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: size.0,
                Height: size.1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let chain = factory.CreateSwapChainForComposition(&device, &desc, None)?;
            let comp: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let place = comp.CreateTargetForHwnd(window, true)?;
            let visual = comp.CreateVisual()?;
            visual.SetContent(&chain)?;
            place.SetRoot(&visual)?;
            comp.Commit()?;
            let out: ID3D11Texture2D = chain.GetBuffer(0)?;
            let out_view = target(&out)?;

            let pixel = |entry| -> Result<ID3D11PixelShader> {
                let code = compile(entry, s!("ps_5_0"))?;
                made(|o| device.CreatePixelShader(&code, None, Some(o)))
            };
            let code = compile(s!("whole"), s!("vs_5_0"))?;
            let vertex = made(|o| device.CreateVertexShader(&code, None, Some(o)))?;
            let desc = D3D11_BUFFER_DESC {
                ByteWidth: size_of::<Look>() as u32,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            let constants = made(|o| device.CreateBuffer(&desc, None, Some(o)))?;
            let desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxLOD: D3D11_FLOAT32_MAX,
                ..Default::default()
            };
            let sampler = made(|o| device.CreateSamplerState(&desc, Some(o)))?;
            ctx.PSSetSamplers(0, Some(&[Some(sampler)]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(constants.clone())]));
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);

            let back = texture(&describe(
                size.0,
                size.1,
                DXGI_FORMAT_B8G8R8X8_UNORM,
                D3D11_BIND_SHADER_RESOURCE,
            ))?;
            let both = D3D11_BIND_FLAG(D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0);
            let soft = || -> Result<_> {
                let t = texture(&describe(
                    size.0,
                    size.1,
                    DXGI_FORMAT_R16G16B16A16_FLOAT,
                    both,
                ))?;
                let view = target(&t.tex)?;
                Ok((t, view))
            };
            Ok(Self {
                blur: [pixel(s!("blur_x"))?, pixel(s!("blur_y"))?],
                glass: pixel(s!("glass"))?,
                soft: [soft()?, soft()?],
                ctx,
                out_view,
                swap: chain,
                _composition: (comp, place, visual),
                vertex,
                constants,
                back,
                size,
                at: (0, 0),
                filled: size,
                blurred: None,
            })
        }
    }

    /// Fundo novo, no máximo do tamanho da janela.
    pub fn set_back(&mut self, image: &Image) {
        self.filled = (image.w as u32, image.h as u32);
        assert!(self.filled.0 <= self.size.0 && self.filled.1 <= self.size.1);
        self.at = (image.x, image.y);
        assert_eq!(image.px.len(), image.w * image.h);
        let area = D3D11_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: self.filled.0,
            bottom: self.filled.1,
            back: 1,
        };
        // SAFETY: `px` tem o tamanho da área, que cabe na textura.
        unsafe {
            self.ctx.UpdateSubresource(
                &self.back.tex,
                0,
                Some(&area),
                image.px.as_ptr().cast(),
                image.w as u32 * 4,
                0,
            )
        };
        self.blurred = None;
    }

    pub fn draw(&mut self, look: &Look) -> Result<()> {
        let look = &Look {
            back_at: [self.at.0 as f32, self.at.1 as f32],
            back_size: [self.filled.0 as f32, self.filled.1 as f32],
            texture_size: [self.size.0 as f32, self.size.1 as f32],
            ..*look
        };
        // SAFETY: recursos deste dispositivo, usados numa thread só.
        unsafe {
            let ctx = &self.ctx;
            ctx.UpdateSubresource(
                &self.constants,
                0,
                None,
                std::ptr::from_ref(look).cast(),
                0,
                0,
            );
            ctx.VSSetShader(&self.vertex, None);
            let pass = |to: &ID3D11RenderTargetView,
                        size: (u32, u32),
                        shader: &ID3D11PixelShader,
                        from: &[Option<ID3D11ShaderResourceView>]| {
                ctx.PSSetShaderResources(0, Some(&[None, None]));
                ctx.OMSetRenderTargets(Some(&[Some(to.clone())]), None);
                ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                    Width: size.0 as f32,
                    Height: size.1 as f32,
                    MaxDepth: 1.0,
                    ..Default::default()
                }]));
                ctx.PSSetShader(shader, None);
                ctx.PSSetShaderResources(0, Some(from));
                ctx.Draw(3, 0);
            };
            // O desfoque só é refeito se o fundo ou a força dele mudou.
            if self.blurred != Some(look.sigma) {
                pass(
                    &self.soft[0].1,
                    self.filled,
                    &self.blur[0],
                    &[Some(self.back.view.clone())],
                );
                pass(
                    &self.soft[1].1,
                    self.filled,
                    &self.blur[1],
                    &[Some(self.soft[0].0.view.clone())],
                );
                self.blurred = Some(look.sigma);
            }
            pass(
                &self.out_view,
                self.size,
                &self.glass,
                &[
                    Some(self.soft[1].0.view.clone()),
                    Some(self.back.view.clone()),
                ],
            );
            // Sem esperar a tela: quem dá o ritmo é a ilha.
            self.swap.Present(0, DXGI_PRESENT(0)).ok()
        }
    }
}
